//! Extractions de téléphone livrées en archive : Cellebrite UFED Full File System (.zip,
//! racine sous `Dump/`), GrayKey (`-fs-full.zip`, racine sous `/`) et rapport UFDR
//! (fichiers rangés par type sous `files/`, chemin d'origine donné par `report.xml`).
//! L'archive est lue comme un système de fichiers en lecture seule, sans décompression
//! préalable (ces extractions dépassent souvent 100 Go).

use crate::deepscan::{FsEntry, VolumeFs};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

type R<T> = Result<T, String>;

/// Entrée du répertoire central : début de l'en-tête local, tailles, méthode, date (ms Unix).
#[derive(Clone, Copy)]
struct Entry {
    local: u64,
    csize: u64,
    size: u64,
    method: u16,
    modified: Option<i64>,
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}
fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], i: usize) -> u64 {
    u64::from_le_bytes(b[i..i + 8].try_into().unwrap())
}

/// Date DOS d'une entrée zip, en heure locale de la machine d'extraction (la norme n'indique
/// pas le fuseau : supposé identique à celui de ce poste). 1er janvier 1980 = non renseignée.
fn dos_local(date: u16, time: u16) -> Option<i64> {
    use chrono::TimeZone;
    let ms = crate::fat::dos_ms(date as u64, time as u64, 0).filter(|_| (date, time) != (0x21, 0))?;
    let naive = chrono::DateTime::from_timestamp_millis(ms)?.naive_utc();
    Some(chrono::Local.from_local_datetime(&naive).earliest()?.timestamp_millis())
}

/// Répertoire central d'une archive zip (zip64 compris). Lecteur volontairement minimal :
/// la bibliothèque `zip` se rabat en silence sur un faux marqueur de fin quand une entrée
/// lui déplaît (constaté sur une extraction GrayKey de 666 856 entrées).
fn central_directory(f: &mut File) -> R<Vec<(String, Entry)>> {
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let tail_len = len.min(65_557 + 20 + 56);
    let mut tail = vec![0u8; tail_len as usize];
    f.seek(SeekFrom::Start(len - tail_len)).and_then(|_| f.read_exact(&mut tail)).map_err(|e| e.to_string())?;
    // Fin du répertoire : le dernier marqueur dont le commentaire s'achève en fin de fichier.
    let eocd = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&i| tail[i..i + 4] == *b"PK\x05\x06" && i + 22 + u16_at(&tail, i + 20) as usize == tail.len())
        .ok_or("Archive zip illisible : fin du répertoire central introuvable")?;
    let (mut count, mut cd_size, mut cd_off) = (u16_at(&tail, eocd + 10) as u64, u32_at(&tail, eocd + 12) as u64, u32_at(&tail, eocd + 16) as u64);
    if (count == 0xFFFF || cd_size == 0xFFFF_FFFF || cd_off == 0xFFFF_FFFF) && eocd >= 20 && tail[eocd - 20..eocd - 16] == *b"PK\x06\x07" {
        let z64 = u64_at(&tail, eocd - 12);
        let mut r = [0u8; 56];
        f.seek(SeekFrom::Start(z64)).and_then(|_| f.read_exact(&mut r)).map_err(|e| e.to_string())?;
        if r[..4] != *b"PK\x06\x06" {
            return Err("Archive zip64 illisible : fin de répertoire 64 bits absente".into());
        }
        (count, cd_size, cd_off) = (u64_at(&r, 32), u64_at(&r, 40), u64_at(&r, 48));
    }
    if cd_off.checked_add(cd_size).map_or(true, |e| e > len) {
        return Err("Archive zip illisible : répertoire central hors du fichier".into());
    }
    let mut cd = vec![0u8; cd_size as usize];
    f.seek(SeekFrom::Start(cd_off)).and_then(|_| f.read_exact(&mut cd)).map_err(|e| e.to_string())?;
    let mut out = Vec::with_capacity(count.min(10_000_000) as usize);
    let mut i = 0usize;
    while i + 46 <= cd.len() && cd[i..i + 4] == *b"PK\x01\x02" {
        let (nlen, xlen, clen) = (u16_at(&cd, i + 28) as usize, u16_at(&cd, i + 30) as usize, u16_at(&cd, i + 32) as usize);
        if i + 46 + nlen + xlen > cd.len() {
            break;
        }
        let name = String::from_utf8_lossy(&cd[i + 46..i + 46 + nlen]).into_owned();
        let mut e = Entry { local: u32_at(&cd, i + 42) as u64, csize: u32_at(&cd, i + 20) as u64, size: u32_at(&cd, i + 24) as u64, method: u16_at(&cd, i + 10), modified: dos_local(u16_at(&cd, i + 14), u16_at(&cd, i + 12)) };
        // Champ zip64 : les seules valeurs saturées, dans l'ordre taille, taille compressée, en-tête.
        let x = &cd[i + 46 + nlen..i + 46 + nlen + xlen];
        let mut j = 0;
        while j + 4 <= x.len() {
            let (id, l) = (u16_at(x, j), u16_at(x, j + 2) as usize);
            let d = &x[j + 4..(j + 4 + l).min(x.len())];
            if id == 1 {
                let mut k = 0;
                for v in [&mut e.size, &mut e.csize, &mut e.local] {
                    if *v == 0xFFFF_FFFF && k + 8 <= d.len() {
                        *v = u64_at(d, k);
                        k += 8;
                    }
                }
            } else if id == 0x5455 && d.len() >= 5 && d[0] & 1 != 0 {
                // « UT » : date de modification Unix, en UTC, plus sûre que la date DOS.
                e.modified = Some(u32_at(d, 1) as i32 as i64 * 1000);
            }
            j += 4 + l;
        }
        out.push((name, e));
        i += 46 + nlen + xlen + clen;
    }
    if (out.len() as u64) < count {
        return Err(format!("Archive zip incomplète : {} entrées lues sur {count} annoncées", out.len()));
    }
    Ok(out)
}

/// Lecteur des données d'une entrée (stockée ou compressée « deflate »).
fn open_entry(f: &mut File, e: Entry) -> Option<Box<dyn Read + '_>> {
    let mut h = [0u8; 30];
    f.seek(SeekFrom::Start(e.local)).ok()?;
    f.read_exact(&mut h).ok()?;
    if h[..4] != *b"PK\x03\x04" {
        return None;
    }
    let skip = u16_at(&h, 26) as i64 + u16_at(&h, 28) as i64;
    f.seek(SeekFrom::Current(skip)).ok()?;
    let raw = BufReader::new(f).take(e.csize);
    match e.method {
        0 => Some(Box::new(raw)),
        8 => Some(Box::new(flate2::read::DeflateDecoder::new(raw))),
        _ => None,
    }
}

/// Archive vue comme l'arborescence du téléphone (chemins relatifs, séparateur `/`).
pub struct ZipVol {
    file: File,
    /// chemin d'origine → entrée de l'archive
    files: HashMap<String, Entry>,
    /// dossier → enfants (nom → (est_dossier, taille))
    dirs: HashMap<String, BTreeMap<String, (bool, u64)>>,
}

impl ZipVol {
    fn add(&mut self, path: &str, e: Entry) {
        let parts: Vec<&str> = path.split('/').filter(|c| !c.is_empty()).collect();
        if parts.is_empty() {
            return;
        }
        let mut parent = String::new();
        for (i, c) in parts.iter().enumerate() {
            let last = i + 1 == parts.len();
            self.dirs.entry(parent.clone()).or_default().insert(c.to_string(), (!last, if last { e.size } else { 0 }));
            parent = if parent.is_empty() { c.to_string() } else { format!("{parent}/{c}") };
        }
        self.files.insert(parts.join("/"), e);
    }
}

impl VolumeFs for ZipVol {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let Some(d) = self.dirs.get(rel.trim_matches('/')) else { return vec![] };
        d.iter().map(|(n, (is_dir, size))| FsEntry { name: n.clone(), is_dir: *is_dir, size: *size }).collect()
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let e = *self.files.get(rel.trim_matches('/'))?;
        if e.size > cap {
            return None;
        }
        let mut buf = Vec::with_capacity(e.size as usize);
        open_entry(&mut self.file, e)?.read_to_end(&mut buf).ok()?;
        (buf.len() as u64 == e.size).then_some(buf)
    }
    fn read_range(&mut self, rel: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        let e = *self.files.get(rel.trim_matches('/'))?;
        let mut r = open_entry(&mut self.file, e)?;
        // shortcut: les octets précédant `off` sont lus puis jetés ; suffisant pour des lectures ponctuelles.
        std::io::copy(&mut (&mut r).take(off), &mut std::io::sink()).ok()?;
        let mut buf = Vec::with_capacity(len);
        r.take(len as u64).read_to_end(&mut buf).ok()?;
        Some(buf)
    }
    fn modified(&mut self, rel: &str) -> Option<i64> {
        self.files.get(rel.trim_matches('/'))?.modified
    }
}

/// Racines d'un téléphone. Un dossier de premier niveau qui n'en fait pas partie mais en
/// contient une (`Dump` d'UFED…) est le conteneur de l'outil d'extraction : seul son contenu
/// est retenu (UFED place aussi à côté `extra/Secrets`, sans intérêt ici).
const PHONE_ROOTS: &[&str] = &["data", "system", "vendor", "private", "System", "Applications", "Library", "var", "mnt", "storage", "sdcard"];

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

/// Correspondances (chemin d'origine, entrée de l'archive, date `ModifyTime`) d'un `report.xml` UFDR, lu ligne
/// à ligne : `<file … path="…">` puis, dans le même élément, l'item `Local Path`.
pub fn ufdr_paths<B: BufRead>(mut r: B, progress: &dyn Fn(&str)) -> Vec<(String, String, Option<i64>)> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    let mut modified = None;
    let mut line = Vec::new();
    let mut n = 0u64;
    loop {
        line.clear();
        match r.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        n += 1;
        if n % 5_000_000 == 0 {
            progress(&format!("report.xml : {} millions de lignes lues, {} fichiers", n / 1_000_000, out.len()));
            if crate::cancel::requested() {
                break;
            }
        }
        let l = String::from_utf8_lossy(&line);
        let t = l.trim_start();
        if t.starts_with("<file ") {
            cur = t.split(" path=\"").nth(1).and_then(|s| s.split('"').next()).map(xml_unescape);
            modified = None;
        } else if t.starts_with("</file>") {
            cur = None;
        } else if cur.is_some() && t.starts_with("<timestamp ") && t.contains("name=\"ModifyTime\"") {
            modified = t.split('>').nth(1).and_then(|s| s.split('<').next()).and_then(|s| chrono::DateTime::parse_from_rfc3339(s.trim()).ok()).map(|d| d.timestamp_millis());
        } else if let Some(p) = cur.as_ref().filter(|_| t.contains("name=\"Local Path\"")) {
            if let Some(local) = t.split("<![CDATA[").nth(1).and_then(|s| s.split("]]>").next()) {
                out.push((p.clone(), local.replace('\\', "/"), modified));
            }
            cur = None;
        }
    }
    out
}

/// Ouvre une extraction de téléphone (.zip UFED ou GrayKey, .ufdr).
pub fn open_zip(path: &str, progress: &dyn Fn(&str)) -> R<Box<dyn VolumeFs>> {
    let mut file = File::open(path).map_err(|e| format!("{path} : {e}"))?;
    let entries = central_directory(&mut file)?;
    progress(&format!("Index de l'archive : {} entrées", entries.len()));
    let index: HashMap<&str, Entry> = entries.iter().map(|(n, e)| (n.as_str(), *e)).collect();
    let ufdr = index.contains_key("report.xml") && entries.iter().any(|e| e.0.starts_with("files/"));
    let mut pairs: Vec<(String, Entry)> = Vec::new();
    if ufdr {
        progress("Lecture de report.xml (correspondance des chemins d'origine, plusieurs minutes)…");
        let rep = open_entry(&mut file, index["report.xml"]).ok_or("report.xml illisible")?;
        for (orig, local, modified) in ufdr_paths(BufReader::with_capacity(1 << 20, rep), progress) {
            if let Some(&e) = index.get(local.as_str()) {
                // La date de l'entrée zip est celle du rapport, pas celle du fichier d'origine.
                pairs.push((orig, Entry { modified, ..e }));
            }
        }
    } else {
        let files: Vec<(&str, Entry)> = entries.iter().filter(|(n, _)| !n.ends_with('/')).map(|(n, e)| (n.trim_start_matches('/'), *e)).collect();
        let first = |p: &str| p.split('/').next().unwrap_or("").to_string();
        let direct = files.iter().any(|(p, _)| PHONE_ROOTS.contains(&first(p).as_str()));
        let container = (!direct)
            .then(|| files.iter().find_map(|(p, _)| p.split_once('/').filter(|(_, rest)| PHONE_ROOTS.contains(&first(rest).as_str())).map(|(t, _)| format!("{t}/"))))
            .flatten();
        for (p, e) in files {
            match &container {
                Some(c) => {
                    if let Some(rest) = p.strip_prefix(c.as_str()) {
                        pairs.push((rest.to_string(), e));
                    }
                }
                None => pairs.push((p.to_string(), e)),
            }
        }
    }
    drop(index);
    let mut vol = ZipVol { file, files: HashMap::new(), dirs: HashMap::new() };
    for (p, e) in pairs {
        vol.add(&p, e);
    }
    let root: Vec<String> = vol.dirs.get("").map(|d| d.keys().cloned().collect()).unwrap_or_default();
    if !root.iter().any(|n| PHONE_ROOTS.contains(&n.as_str())) {
        return Err("Archive non reconnue comme extraction de téléphone (UFED, UFDR ou GrayKey) : aucune racine Android ou iOS.".into());
    }
    Ok(Box::new(vol))
}

// --- Navigateurs du téléphone -------------------------------------------------------------

use crate::e01::{safe_name, ANDROID_CHROMIUM, CHROMIUM_FILES, FIREFOX_FILES, NETWORK_FILES, PROFILE_DIRS, PROFILE_LEGACY};
use std::path::{Path, PathBuf};

/// Plafond d'un fichier copié (bases d'historique volumineuses comprises).
const MAX: u64 = 2 << 30;

/// Copie `src` vers `dest` (dossiers créés) ; false si absent ou vide.
fn copy(fs: &mut dyn VolumeFs, src: &str, dest: &Path) -> bool {
    let Some(d) = fs.read(src, MAX).filter(|d| !d.is_empty()) else { return false };
    let _ = std::fs::create_dir_all(dest.parent().unwrap_or(Path::new(".")));
    let ok = std::fs::write(dest, d).is_ok();
    if ok {
        crate::p2p::set_mtime(dest, fs.modified(src));
    }
    ok
}

/// Base SQLite et ses journaux (-wal, -shm, -journal, copiés à côté) ; seule la base est
/// ajoutée à `extracted`.
fn grab_db(fs: &mut dyn VolumeFs, src: &str, dest: &Path, extracted: &mut Vec<PathBuf>) -> bool {
    if !copy(fs, src, dest) {
        return false;
    }
    for sfx in ["-wal", "-shm", "-journal"] {
        let mut d = dest.as_os_str().to_owned();
        d.push(sfx);
        copy(fs, &format!("{src}{sfx}"), Path::new(&d));
    }
    // prefs.js, extensions.json… restent sur disque (lus à côté de la base) sans être chargés seuls.
    let side = dest.extension().is_some_and(|e| e == "js" || e == "json");
    if !side || crate::detect(dest).is_some() {
        extracted.push(dest.to_path_buf());
    }
    true
}

/// Fichiers d'un dossier (non récursif) copiés tels quels.
fn grab_dir(fs: &mut dyn VolumeFs, src: &str, dest: &Path) {
    for e in fs.list(src).into_iter().filter(|e| !e.is_dir) {
        if let Some(n) = safe_name(&e.name) {
            copy(fs, &format!("{src}/{}", e.name), &dest.join(n));
        }
    }
}

/// Profil Chromium complet (bases, Network/, Local Storage, Sync Data…). true si trouvé.
fn grab_chromium(fs: &mut dyn VolumeFs, base: &str, dest: &Path, extracted: &mut Vec<PathBuf>) -> bool {
    let before = extracted.len();
    for f in CHROMIUM_FILES {
        grab_db(fs, &format!("{base}/{f}"), &dest.join(f), extracted);
    }
    for (f, to) in NETWORK_FILES {
        let d = dest.join(to);
        if !extracted.contains(&d) {
            grab_db(fs, &format!("{base}/Network/{f}"), &d, extracted);
        }
    }
    if extracted.len() == before {
        return false;
    }
    for sub in PROFILE_DIRS {
        grab_dir(fs, &format!("{base}/{sub}"), &dest.join(sub));
    }
    for f in PROFILE_LEGACY {
        copy(fs, &format!("{base}/{f}"), &dest.join(f));
    }
    true
}

/// Paquets Firefox (et dérivés) sous Android : profils `files/mozilla/<profil>/` (anciennes
/// versions) ou bases directement sous `files/` (Firefox « Fenix »).
const ANDROID_FIREFOX: &[&str] = &["org.mozilla.firefox", "org.mozilla.firefox_beta", "org.torproject.torbrowser"];

fn extract_android(fs: &mut dyn VolumeFs, out: &Path, extracted: &mut Vec<PathBuf>, progress: &dyn Fn(&str)) {
    // Utilisateur 0 : data/data puis data/user/0 (souvent le même dossier) ; autres utilisateurs
    // (profil professionnel, Dossier sécurisé Samsung…) : data/user/<n>.
    let mut users: Vec<(String, Vec<String>)> = vec![("0".into(), vec!["data/data".into(), "data/user/0".into()])];
    for e in fs.list("data/user").into_iter().filter(|e| e.is_dir && e.name != "0") {
        users.push((e.name.clone(), vec![format!("data/user/{}", e.name)]));
    }
    for (user, roots) in users {
        let udir = if user == "0" { out.join("android") } else { out.join("android").join(format!("user{}", safe_name(&user).unwrap_or_default())) };
        progress(&format!("Android, utilisateur {user}…"));
        for (pkg, rel) in ANDROID_CHROMIUM {
            for root in &roots {
                if grab_chromium(fs, &format!("{root}/{pkg}/{rel}"), &udir.join(pkg), extracted) {
                    break;
                }
            }
        }
        for pkg in ["com.mi.globalbrowser", "com.android.browser", "com.miui.browser", "com.xiaomi.browser"] {
            for root in &roots {
                if grab_db(fs, &format!("{root}/{pkg}/databases/browser2.db"), &udir.join(pkg).join("browser2.db"), extracted) {
                    break;
                }
            }
        }
        for pkg in ANDROID_FIREFOX {
            for root in &roots {
                let before = extracted.len();
                let files_dir = format!("{root}/{pkg}/files");
                for f in FIREFOX_FILES {
                    grab_db(fs, &format!("{files_dir}/{f}"), &udir.join(pkg).join(f), extracted);
                }
                for p in fs.list(&format!("{files_dir}/mozilla")).into_iter().filter(|e| e.is_dir) {
                    let Some(pn) = safe_name(&p.name) else { continue };
                    for f in FIREFOX_FILES {
                        grab_db(fs, &format!("{files_dir}/mozilla/{}/{f}", p.name), &udir.join(pkg).join(&pn).join(f), extracted);
                    }
                }
                if extracted.len() > before {
                    break;
                }
            }
        }
    }
}

/// Bases de Safari (iOS) : historique, onglets, favoris, onglets iCloud.
const SAFARI_FILES: &[&str] = &["History.db", "BrowserState.db", "SafariTabs.db", "Bookmarks.db", "CloudTabs.db"];
/// Applications iOS : (identifiant, profil Chromium dans le conteneur).
const IOS_CHROMIUM: &[(&str, &str)] = &[
    ("com.google.chrome.ios", "Library/Application Support/Google/Chrome/Default"),
    // shortcut: chemin Edge iOS non vérifié sur extraction réelle.
    ("com.microsoft.msedge", "Library/Application Support/Microsoft Edge/Default"),
];
const IOS_MOBILE: &str = "private/var/mobile";

/// Identifiant d'application d'un conteneur iOS (plist de métadonnées du conteneur).
fn container_id(fs: &mut dyn VolumeFs, dir: &str) -> Option<String> {
    let d = fs.read(&format!("{dir}/.com.apple.mobile_container_manager.metadata.plist"), 1 << 20)?;
    let v = plist::Value::from_reader(std::io::Cursor::new(d)).ok()?;
    v.as_dictionary()?.get("MCMMetadataIdentifier")?.as_string().map(str::to_string)
}

fn extract_ios(fs: &mut dyn VolumeFs, out: &Path, extracted: &mut Vec<PathBuf>, progress: &dyn Fn(&str)) {
    progress("iOS : Safari et applications de navigation…");
    for f in SAFARI_FILES {
        grab_db(fs, &format!("{IOS_MOBILE}/Library/Safari/{f}"), &out.join("ios/Safari").join(f), extracted);
    }
    let apps = format!("{IOS_MOBILE}/Containers/Data/Application");
    for c in fs.list(&apps).into_iter().filter(|e| e.is_dir) {
        let dir = format!("{apps}/{}", c.name);
        let Some(id) = container_id(fs, &dir) else { continue };
        let Some(idn) = safe_name(&id) else { continue };
        if id == "com.apple.mobilesafari" {
            for f in SAFARI_FILES {
                grab_db(fs, &format!("{dir}/Library/Safari/{f}"), &out.join("ios").join(&idn).join(f), extracted);
            }
        } else if let Some((_, rel)) = IOS_CHROMIUM.iter().find(|(b, _)| *b == id) {
            grab_chromium(fs, &format!("{dir}/{rel}"), &out.join("ios").join(&idn), extracted);
        }
    }
}

/// Profils de navigateurs d'un téléphone (Android ou iOS) vus à travers `fs`.
pub fn extract_mobile(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> Vec<PathBuf> {
    let mut extracted = Vec::new();
    if !fs.list("data").is_empty() {
        extract_android(fs, out, &mut extracted, progress);
    }
    if !fs.list(IOS_MOBILE).is_empty() {
        extract_ios(fs, out, &mut extracted, progress);
    }
    extracted
}
