//! Analyse approfondie d'un volume entier : dossiers Tor dissimulés (signatures
//! de chemin et de contenu) et liens .onion dans tous les documents.
//! Un seul parcours, plafonné, sur NTFS, ext4, FAT ou un dossier local.

use crate::model::{Artifact, Category, Cell, Row};
use crate::onion::{find_onions, OnionHit};
use regex::Regex;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DEEP_MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
/// Fichier de profil copié lors de l'extraction (places.sqlite peut être gros).
const EXTRACT_MAX: u64 = 512 * 1024 * 1024;

pub struct FsEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Système de fichiers parcouru. `rel` : "" = racine, séparateur "/".
pub trait VolumeFs {
    fn list(&mut self, rel: &str) -> Vec<FsEntry>;
    /// None si absent ou plus grand que `cap` (rien n'est lu dans ce cas).
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>>;
    /// Date de modification d'origine (ms Unix) d'un fichier, si la source la donne.
    fn modified(&mut self, rel: &str) -> Option<i64>;
    /// `len` octets au plus à partir de `off` (gros fichiers lus par blocs) ; None si non géré.
    fn read_range(&mut self, _rel: &str, _off: u64, _len: usize) -> Option<Vec<u8>> {
        None
    }
}

/// Dossier local (sources « dossier » et tests).
pub struct LocalDir(pub PathBuf);

impl VolumeFs for LocalDir {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let Ok(rd) = std::fs::read_dir(self.0.join(rel)) else { return vec![] };
        rd.flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some(FsEntry { name: e.file_name().to_string_lossy().into_owned(), is_dir: m.is_dir(), size: m.len() })
            })
            .collect()
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let p = self.0.join(rel);
        if std::fs::metadata(&p).ok()?.len() > cap {
            return None;
        }
        std::fs::read(p).ok()
    }
    fn modified(&mut self, rel: &str) -> Option<i64> {
        crate::p2p::mtime_ms(&self.0.join(rel))
    }
    fn read_range(&mut self, rel: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut f = std::fs::File::open(self.0.join(rel)).ok()?;
        f.seek(SeekFrom::Start(off)).ok()?;
        let mut buf = Vec::with_capacity(len);
        f.take(len as u64).read_to_end(&mut buf).ok()?;
        Some(buf)
    }
}

const EXCLUDED_ROOTS: &[&str] = &[
    "windows", "program files", "program files (x86)", "system volume information", "proc", "sys", "system",
];
const EXCLUDED_FILES: &[&str] = &["pagefile.sys", "hiberfil.sys", "swapfile.sys"];
pub(crate) const EXCLUDED_EXT: &[&str] = &[
    "exe", "dll", "sys", "mui", "cat", "msi", "cab", "jpg", "jpeg", "png", "gif", "bmp", "ico", "webp", "heic",
    "tif", "tiff", "mp3", "mp4", "m4a", "avi", "mkv", "mov", "wmv", "wav", "flac", "ogg", "iso", "vmdk", "vhd",
    "vhdx", "pf", "etl", "evtx",
];

/// Chemin exclu du parcours (dossiers système, fichiers de pagination).
pub fn is_excluded(rel: &str) -> bool {
    let low = rel.to_lowercase();
    let first = low.split('/').next().unwrap_or("");
    EXCLUDED_ROOTS.contains(&first)
        || low == "programdata/microsoft"
        || low.starts_with("programdata/microsoft/")
        || EXCLUDED_FILES.contains(&low.rsplit('/').next().unwrap_or(""))
}

fn ext_excluded(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| EXCLUDED_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

/// Garde-fou contre un volume corrompu : au-delà, le parcours s'arrête.
const MAX_ENTRIES: u64 = 20_000_000;

/// Visiteur : (volume, chemin relatif, entrée, zone système). En zone système
/// (Windows, Program Files…), seuls les noms et fichiers de configuration Tor comptent.
pub type Visit<'a> = dyn FnMut(&mut dyn VolumeFs, &str, &FsEntry, bool) + 'a;

/// Parcours en profondeur ; `visit` reçoit chaque fichier (y compris ceux dont
/// l'extension est exclue, pour les signatures de nom), sauf fichiers d'échange.
/// Renvoie la raison d'un arrêt avant la fin (annulation, garde-fou), sinon None.
pub fn walk(fs: &mut dyn VolumeFs, visit: &mut Visit, progress: &dyn Fn(&str)) -> Option<&'static str> {
    let mut stack = vec![(String::new(), 0usize, false)];
    let (mut n, mut entries): (u64, u64) = (0, 0);
    while let Some((dir, depth, excl_dir)) = stack.pop() {
        if crate::cancel::requested() {
            return Some("Annulation par l'utilisateur");
        }
        for e in fs.list(&dir) {
            if e.name == "." || e.name == ".." {
                continue;
            }
            entries += 1;
            if entries > MAX_ENTRIES {
                progress(&format!("{MAX_ENTRIES} entrées atteintes — parcours interrompu (volume anormal ?)"));
                return Some("20 millions d'entrées atteintes (volume anormal ?)");
            }
            let rel = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
            if !e.is_dir && EXCLUDED_FILES.contains(&e.name.to_lowercase().as_str()) {
                continue;
            }
            let excl = excl_dir || is_excluded(&rel);
            if e.is_dir {
                if depth < MAX_DEPTH {
                    stack.push((rel, depth + 1, excl));
                }
            } else {
                visit(fs, &rel, &e, excl);
                n += 1;
                if n % 500 == 0 {
                    progress(&format!("{n} fichiers parcourus — {dir}"));
                }
            }
        }
    }
    None
}

pub struct TorHit {
    pub dir: String,
    pub signature: &'static str,
    pub hidden: bool,
}

#[derive(Default)]
pub struct DeepScan {
    pub tor: Vec<TorHit>,
    /// (fichier[!sous-partie], adresse trouvée)
    pub onions: Vec<(String, OnionHit)>,
    pub extracted: Vec<PathBuf>,
    pub files_seen: u64,
    /// Contenu lu en entier pour la recherche .onion.
    pub read_full: u64,
    /// Zone système : seuls les noms et la configuration Tor sont examinés.
    pub system_zone: u64,
    /// Extension exclue (exe, images, vidéos…) : nom seul examiné.
    pub ext_skipped: u64,
    /// Fichiers non lus car plus grands que DEEP_MAX_BYTES : (chemin, taille).
    pub large: Vec<(String, u64)>,
    pub interrupted: Option<&'static str>,
}

fn rx(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(p).unwrap())
}

/// Le chemin ne trahit pas Tor : dossier renommé ou déplacé.
fn is_hidden(dir: &str) -> bool {
    !(dir.split('/').any(crate::e01::is_tor_dir) || dir.to_lowercase().contains("torbrowser"))
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Copie le contenu Tor/Firefox d'un dossier signalé vers `out/deep/<chemin sûr>`.
fn extract_dir(fs: &mut dyn VolumeFs, dir: &str, out: &Path, extracted: &mut Vec<PathBuf>) {
    let mut dest = out.join("deep");
    for c in dir.split('/') {
        dest.push(crate::e01::safe_name(c).unwrap_or_else(|| "_".into()));
    }
    let wanted: Vec<&str> = crate::e01::FIREFOX_FILES.iter().chain(crate::e01::TOR_FILES).copied().collect();
    for e in fs.list(dir) {
        let base = e.name.trim_end_matches("-wal").trim_end_matches("-shm");
        if e.is_dir || !wanted.iter().any(|w| w.eq_ignore_ascii_case(base)) {
            continue;
        }
        let rel = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
        let Some(data) = fs.read(&rel, EXTRACT_MAX) else { continue };
        let p = dest.join(crate::e01::safe_name(&e.name).unwrap_or_else(|| "_".into()));
        let _ = std::fs::create_dir_all(&dest);
        if std::fs::write(&p, data).is_ok() {
            crate::p2p::set_mtime(&p, fs.modified(&rel));
            if base == e.name {
                extracted.push(p);
            }
        }
    }
    let sub = |s: &str| if dir.is_empty() { s.to_string() } else { format!("{dir}/{s}") };
    // Comme e01::grab_firefox_profile : cache2, sauvegardes de session et de favoris, IndexedDB.
    // shortcut: 20 000 entrées cache2 au plus, comme pour l'E01.
    let entries: Vec<FsEntry> = fs.list(&sub("cache2/entries")).into_iter().filter(|e| !e.is_dir).take(20_000).collect();
    if !entries.is_empty() && copy_file(fs, &sub("cache2/index"), &dest.join("cache2/index")) {
        for e in &entries {
            if let Some(n) = crate::e01::safe_name(&e.name) {
                copy_file(fs, &sub(&format!("cache2/entries/{}", e.name)), &dest.join("cache2/entries").join(n));
            }
        }
        extracted.push(dest.join("cache2/index"));
    }
    for dir_name in ["sessionstore-backups", "bookmarkbackups"] {
        for e in fs.list(&sub(dir_name)).into_iter().filter(|e| !e.is_dir) {
            let Some(n) = crate::e01::safe_name(&e.name) else { continue };
            let d = dest.join(dir_name).join(n);
            if copy_file(fs, &sub(&format!("{dir_name}/{}", e.name)), &d) {
                extracted.push(d);
            }
        }
    }
    for o in fs.list(&sub("storage/default")).into_iter().filter(|e| e.is_dir) {
        let Some(on) = crate::e01::safe_name(&o.name) else { continue };
        let idb = sub(&format!("storage/default/{}/idb", o.name));
        for f in fs.list(&idb).into_iter().filter(|f| !f.is_dir) {
            let Some(n) = crate::e01::safe_name(&f.name) else { continue };
            let d = dest.join("storage").join(&on).join(&n);
            if copy_file(fs, &format!("{idb}/{}", f.name), &d) && n.ends_with(".sqlite") {
                extracted.push(d);
            }
        }
    }
}

/// Copie `rel` vers `dest` (dossiers créés) ; false si absent, vide ou trop gros.
fn copy_file(fs: &mut dyn VolumeFs, rel: &str, dest: &Path) -> bool {
    let Some(data) = fs.read(rel, EXTRACT_MAX).filter(|d| !d.is_empty()) else { return false };
    let _ = std::fs::create_dir_all(dest.parent().unwrap());
    let ok = std::fs::write(dest, data).is_ok();
    if ok {
        crate::p2p::set_mtime(dest, fs.modified(rel));
    }
    ok
}

/// Un seul parcours : signatures Tor, et liens .onion si `onions`.
fn scan(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str), onions: bool) -> DeepScan {
    static TREE: OnceLock<Regex> = OnceLock::new();
    static EXE: OnceLock<Regex> = OnceLock::new();
    let mut r = DeepScan::default();
    let mut seen_hit: HashSet<(String, &'static str)> = HashSet::new();
    let mut to_extract: Vec<String> = Vec::new();
    {
        let mut visit = |fs: &mut dyn VolumeFs, rel: &str, e: &FsEntry, excluded: bool| {
            r.files_seen += 1;
            let dir = parent(rel).to_string();
            let low = e.name.to_ascii_lowercase();
            let no_ext = !e.name.contains('.');
            let mut hit = |sig: &'static str, r: &mut DeepScan| {
                if seen_hit.insert((dir.clone(), sig)) {
                    r.tor.push(TorHit { dir: dir.clone(), signature: sig, hidden: is_hidden(&dir) });
                    if sig != "Arborescence Tor Browser" && sig != "Executable Tor / transport" && !to_extract.contains(&dir) {
                        to_extract.push(dir.clone());
                    }
                }
            };
            if rx(&TREE, r"(?i)(?:^|/)(?:browser/torbrowser/data/(?:browser|tor)|torbrowser-data)(?:/|$)").is_match(&dir) {
                hit("Arborescence Tor Browser", &mut r);
            }
            if rx(&EXE, r"(?i)^(?:tor|lyrebird|obfs4proxy|snowflake-client|conjure-client)(?:\.exe)?$").is_match(&e.name) {
                hit("Executable Tor / transport", &mut r);
            }
            let ext_skip = ext_excluded(&e.name);
            if excluded {
                r.system_zone += 1;
            } else if ext_skip {
                r.ext_skipped += 1;
            }
            let read_for_onion = onions && !excluded && !ext_skip;
            // En zone système, les fichiers sans extension volumineux ne peuvent pas être un state Tor.
            let tor_candidate = low == "prefs.js" || low.starts_with("torrc") || (no_ext && !(excluded && e.size > 1 << 20));
            if !(read_for_onion || tor_candidate) {
                return;
            }
            if e.size > DEEP_MAX_BYTES {
                r.large.push((rel.to_string(), e.size));
                return;
            }
            let Some(data) = fs.read(rel, DEEP_MAX_BYTES) else { return };
            if read_for_onion {
                r.read_full += 1;
            }
            if low == "prefs.js" && data.len() <= 4 << 20 && crate::is_tor_prefs(&String::from_utf8_lossy(&data)) {
                hit("Profil Tor Browser (prefs.js)", &mut r);
            }
            if data.len() <= 1 << 20 && crate::tor::is_tor_state(&data) {
                hit("Fichier state Tor", &mut r);
            }
            if (low.starts_with("torrc") || no_ext) && data.len() <= 64 << 10 && crate::tor::is_torrc_text(&String::from_utf8_lossy(&data)) {
                hit("Configuration torrc", &mut r);
            }
            if read_for_onion {
                for (part, text) in crate::doctext::texts(&e.name, &data) {
                    let file = if part.is_empty() { rel.to_string() } else { format!("{rel}!{part}") };
                    for h in find_onions(&text) {
                        if !r.onions.iter().any(|(f, o)| *f == file && o.address == h.address) {
                            r.onions.push((file.clone(), h));
                        }
                    }
                }
            }
        };
        let stop = walk(fs, &mut visit, progress);
        r.interrupted = stop;
    }
    for dir in to_extract {
        extract_dir(fs, &dir, out, &mut r.extracted);
    }
    r
}

/// Dossiers Tor (signatures) et fichiers extraits à charger.
pub fn scan_tor(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> (Vec<TorHit>, Vec<PathBuf>) {
    let r = scan(fs, out, progress, false);
    (r.tor, r.extracted)
}

pub fn deep_scan_fs(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> DeepScan {
    scan(fs, out, progress, true)
}

/// Analyse de tous les volumes d'une image ; chemins préfixés par « NTFS 1/2: ».
pub fn deep_scan_image(image_path: &str, out: &Path, progress: &dyn Fn(&str)) -> Result<DeepScan, String> {
    let mut all = DeepScan::default();
    for (label, mut fs) in crate::e01::volumes(image_path)? {
        let sub = out.join(label.replace(['/', ' '], "_"));
        let r = deep_scan_fs(fs.as_mut(), &sub, &|m| progress(&format!("{label} — {m}")));
        all.tor.extend(r.tor.into_iter().map(|mut h| {
            h.dir = format!("{label}:{}", h.dir);
            h
        }));
        all.onions.extend(r.onions.into_iter().map(|(f, h)| (format!("{label}:{f}"), h)));
        all.extracted.extend(r.extracted);
        all.files_seen += r.files_seen;
        all.read_full += r.read_full;
        all.system_zone += r.system_zone;
        all.ext_skipped += r.ext_skipped;
        all.large.extend(r.large.into_iter().map(|(f, n)| (format!("{label}:{f}"), n)));
        all.interrupted = all.interrupted.or(r.interrupted);
    }
    Ok(all)
}

// --- Fichiers d'échange (pagefile.sys, swapfile.sys) --------------------------------------

const SWAP_FILES: &[&str] = &["pagefile.sys", "swapfile.sys"];
const SWAP_CHUNK: usize = 32 << 20;
/// Recouvrement entre blocs : plus long qu'une adresse .onion encodée en UTF-16.
const SWAP_OVERLAP: usize = 512;

#[derive(Default)]
pub struct SwapScan {
    /// (fichier, taille) lus.
    pub files: Vec<(String, u64)>,
    /// (« fichier @ position », adresse), une ligne par adresse.
    pub onions: Vec<(String, OnionHit)>,
    /// Fichiers présents mais illisibles par blocs (système de fichiers non géré).
    pub unreadable: Vec<String>,
    pub interrupted: bool,
}

fn find_bytes(h: &[u8], n: &[u8]) -> Option<usize> {
    (!n.is_empty()).then(|| h.windows(n.len()).position(|w| w == n)).flatten()
}

/// Adresses .onion dans les fichiers d'échange à la racine du volume, lus par blocs
/// (texte UTF-8 et UTF-16), avec la position de la première occurrence de chaque adresse.
pub fn swap_scan_with(fs: &mut dyn VolumeFs, chunk: usize, progress: &dyn Fn(&str)) -> SwapScan {
    let mut r = SwapScan::default();
    let mut seen: HashSet<String> = HashSet::new();
    let root = fs.list("");
    for e in root.iter().filter(|e| !e.is_dir && SWAP_FILES.contains(&e.name.to_lowercase().as_str())) {
        let mut off = 0u64;
        let mut read_any = false;
        while off < e.size {
            if crate::cancel::requested() {
                r.interrupted = true;
                break;
            }
            let Some(buf) = fs.read_range(&e.name, off, chunk + SWAP_OVERLAP) else { break };
            if buf.is_empty() {
                break;
            }
            read_any = true;
            let u16: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            for text in [String::from_utf8_lossy(&buf).into_owned(), String::from_utf16_lossy(&u16)] {
                for h in find_onions(&text) {
                    if !seen.insert(h.address.clone()) {
                        continue;
                    }
                    let host = h.address.as_bytes();
                    let wide: Vec<u8> = h.address.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
                    let pos = find_bytes(&buf, host).or_else(|| find_bytes(&buf, &wide)).map_or(off, |p| off + p as u64);
                    r.onions.push((format!("{} @ {pos:#x}", e.name), h));
                }
            }
            off += chunk as u64;
            if off % (1 << 30) < chunk as u64 {
                progress(&format!("{} : {} Mio lus sur {}", e.name, off >> 20, e.size >> 20));
            }
        }
        if read_any {
            r.files.push((e.name.clone(), e.size));
        } else {
            r.unreadable.push(e.name.clone());
        }
    }
    r
}

/// Fichiers d'échange de tous les volumes d'une image ; positions préfixées par le volume.
pub fn swap_scan_image(image_path: &str, progress: &dyn Fn(&str)) -> Result<SwapScan, String> {
    let mut all = SwapScan::default();
    for (label, mut fs) in crate::e01::volumes(image_path)? {
        let r = swap_scan_with(fs.as_mut(), SWAP_CHUNK, &|m| progress(&format!("{label} — {m}")));
        all.files.extend(r.files.into_iter().map(|(f, n)| (format!("{label}:{f}"), n)));
        all.onions.extend(r.onions.into_iter().map(|(f, h)| (format!("{label}:{f}"), h)));
        all.unreadable.extend(r.unreadable.into_iter().map(|f| format!("{label}:{f}")));
        all.interrupted |= r.interrupted;
    }
    Ok(all)
}

pub fn swap_artifact(s: &SwapScan, evidence: &str, source_path: &str) -> Artifact {
    let onions = s
        .onions
        .iter()
        .map(|(f, h)| {
            let mut r = Row::new();
            r.set("Adresse", Cell::text(h.address.clone()));
            r.set("Forme", Cell::text(h.form));
            r.set("v3 valide", Cell::text(match h.v3_valid { Some(true) => "Oui", Some(false) => "Non", None => "—" }));
            r.set("Position", Cell::text(f.clone()));
            r.set("Contexte", Cell::text(h.context.clone()));
            r
        })
        .collect();
    let mut cov: Vec<Row> = s
        .files
        .iter()
        .map(|(f, n)| {
            let mut r = Row::new();
            r.set("Fichier", Cell::text(f.clone()));
            r.set("Taille (octets)", Cell::text(n.to_string()));
            r.set("Etat", Cell::text(if s.interrupted { "Lecture interrompue" } else { "Lu en entier" }));
            r
        })
        .collect();
    cov.extend(s.unreadable.iter().map(|f| {
        let mut r = Row::new();
        r.set("Fichier", Cell::text(f.clone()));
        r.set("Etat", Cell::text("Non lu (systeme de fichiers non gere)"));
        r
    }));
    Artifact {
        evidence: evidence.to_string(),
        path: source_path.to_string(),
        sha256: "—".into(),
        browser: "Fichier d'echange".into(),
        kind: "pagefile.sys / swapfile.sys".into(),
        categories: vec![
            Category::new("Liens .onion (fichier d'echange)", &["Adresse", "Forme", "v3 valide", "Position", "Contexte"], onions),
            Category::new("Couverture (fichier d'echange)", &["Fichier", "Taille (octets)", "Etat"], cov),
        ],
        notes: s.unreadable.iter().map(|f| format!("{f} non lu : système de fichiers non géré.")).collect(),
    }
}

fn oui(b: bool) -> Cell {
    Cell::text(if b { "Oui" } else { "Non" })
}

/// Ce qui a été lu, et ce qui ne l'a pas été avec la raison (à citer dans un PV).
fn coverage(scan: &DeepScan) -> Vec<Row> {
    let lines: [(&str, u64, String); 5] = [
        ("Lus en entier (recherche .onion)", scan.read_full, "—".into()),
        ("Ignorés : plus de 32 Mio", scan.large.len() as u64, "Liste dans « Fichiers non examinés (taille) »".into()),
        ("Zone système", scan.system_zone, "Windows, Program Files… : noms et configuration Tor seulement".into()),
        ("Extension exclue", scan.ext_skipped, format!("Nom seul examiné ({})", EXCLUDED_EXT.join(", "))),
        ("Parcours interrompu", scan.interrupted.is_some() as u64, scan.interrupted.unwrap_or("Non").into()),
    ];
    lines
        .into_iter()
        .map(|(m, n, d)| {
            let mut r = Row::new();
            r.set("Motif", Cell::text(m));
            r.set("Fichiers", Cell::text(n.to_string()));
            r.set("Detail", Cell::text(d));
            r
        })
        .collect()
}

pub fn deep_scan_artifact(scan: &DeepScan, evidence: &str, source_path: &str) -> Artifact {
    let tor = scan
        .tor
        .iter()
        .map(|h| {
            let mut r = Row::new();
            r.set("Chemin", Cell::text(h.dir.clone()));
            r.set("Signature", Cell::text(h.signature));
            r.set("Dissimule", oui(h.hidden));
            r
        })
        .collect();
    let onions = scan
        .onions
        .iter()
        .map(|(f, h)| {
            let mut r = Row::new();
            r.set("Adresse", Cell::text(h.address.clone()));
            r.set("Forme", Cell::text(h.form));
            r.set("v3 valide", Cell::text(match h.v3_valid { Some(true) => "Oui", Some(false) => "Non", None => "—" }));
            r.set("Fichier", Cell::text(f.clone()));
            r.set("Contexte", Cell::text(h.context.clone()));
            r
        })
        .collect();
    let large = scan
        .large
        .iter()
        .map(|(f, n)| {
            let mut r = Row::new();
            r.set("Chemin", Cell::text(f.clone()));
            r.set("Taille (octets)", Cell::text(n.to_string()));
            r
        })
        .collect();
    Artifact {
        evidence: evidence.to_string(),
        path: source_path.to_string(),
        sha256: "—".into(),
        browser: "Analyse approfondie".into(),
        kind: "Volume complet".into(),
        categories: vec![
            Category::new("Emplacements Tor", &["Chemin", "Signature", "Dissimule"], tor),
            Category::new("Liens .onion (documents)", &["Adresse", "Forme", "v3 valide", "Fichier", "Contexte"], onions),
            Category::new("Couverture de l'analyse", &["Motif", "Fichiers", "Detail"], coverage(scan)),
            Category::new("Fichiers non examinés (taille)", &["Chemin", "Taille (octets)"], large),
        ],
        notes: (!scan.large.is_empty())
            .then(|| format!("{} fichier(s) de plus de 32 Mio non examinés, sur {} parcourus.", scan.large.len(), scan.files_seen))
            .into_iter()
            .chain(scan.interrupted.map(|why| format!("Parcours interrompu, le reste du volume n'est pas examiné : {why}")))
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parcours_interrompu_signale() {
        let scan = DeepScan { interrupted: Some("trop d'entrées"), ..Default::default() };
        assert!(deep_scan_artifact(&scan, "S1", "x").notes.iter().any(|n| n.contains("trop d'entrées")));
        assert!(deep_scan_artifact(&DeepScan::default(), "S1", "x").notes.is_empty());
    }

    #[test]
    fn walk_visite_tout_sauf_exclus() {
        let t = tempfile::tempdir().unwrap();
        for p in ["a/b/c.txt", "Windows/x.txt", "Users/u/Desktop/d.docx"] {
            let f = t.path().join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, b"x").unwrap();
        }
        let mut seen = vec![];
        walk(&mut LocalDir(t.path().into()), &mut |_, rel, _, excl| seen.push((rel.to_string(), excl)), &|_| {});
        seen.sort();
        assert_eq!(
            seen,
            [("Users/u/Desktop/d.docx".into(), false), ("Windows/x.txt".into(), true), ("a/b/c.txt".into(), false)]
        );
    }

    #[test]
    fn read_refuse_au_dela_du_plafond() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("f"), b"0123456789").unwrap();
        assert!(LocalDir(t.path().into()).read("f", 5).is_none());
    }

    #[test]
    fn exclusions() {
        assert!(is_excluded("windows/system32"));
        assert!(is_excluded("Program Files (x86)/x"));
        assert!(is_excluded("pagefile.sys"));
        assert!(!is_excluded("$Recycle.Bin/S-1/x"));
        assert!(!is_excluded("Users/u/Documents"));
    }
}
