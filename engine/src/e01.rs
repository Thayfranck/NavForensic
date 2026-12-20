//! Extraction des artefacts de navigateurs depuis une image forensique E01.
//!
//! Chaîne : image EWF/E01 (`ewf`) → table de partitions (MBR/GPT) → volume
//! NTFS (`ntfs-core`), ext4 (`ext4-view`) ou FAT12/16/32/exFAT (`fat.rs`), en lecture seule →
//! copie des fichiers de profil des navigateurs vers un répertoire temporaire,
//! qui sont ensuite chargés comme des sources ordinaires. Prend aussi en charge
//! une image brute (`.dd`, `.001`, `.raw`) ou un disque virtuel VHD / VHDX
//! (`vhd.rs`, chaîne de différenciation comprise). Les images logiques AD1 passent
//! par `ad1.rs`. APFS et F2FS sont détectés mais
//! non lus.
//!
//! Note : le lecteur EWF et le lecteur NTFS sont des bibliothèques dédiées ;
//! l'arborescence des profils (Users/AppData/…) est parcourue de façon
//! défensive — un fichier absent est ignoré sans erreur.

use crate::model::Artifact;
use ewf::EwfReader;
use ntfs_core::fs::NtfsFs;
use ntfs_core::source::OffsetReader;
use ext4_view::{Ext4, Ext4Read};
use crate::fat::{Entry as FatEntry, FatFs};
use crate::vhd::VDisk;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const SECTOR: u64 = 512;
const FILE_ATTR_DIR: u32 = 0x1000_0000;
/// Plafond par fichier extrait.
pub(crate) const MAX_FILE: usize = 2 * 1024 * 1024 * 1024;

type R<T> = Result<T, String>;

/// Source de données brute : une image E01 (EWF), une image disque brute ou un VHD / VHDX.
enum Image {
    /// Le lecteur est ouvert une seule fois : `EwfReader::open` analyse toute
    /// la table des chunks, trop coûteux à refaire pour chaque secteur lu.
    Ewf(PathBuf, Box<EwfReader>),
    Raw(PathBuf),
    /// VHD / VHDX : clonable à bas coût (tables partagées).
    Vhd(VDisk),
}

impl Image {
    fn open(path: &Path) -> R<Image> {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        Ok(if ext.starts_with('e') || ext.starts_with('l') {
            let r = EwfReader::open(path).map_err(|e| format!("Image E01 illisible : {e}"))?;
            Image::Ewf(path.to_path_buf(), Box::new(r))
        } else if crate::vhd::is_virtual_disk(path) {
            Image::Vhd(VDisk::open(path)?)
        } else {
            Image::Raw(path.to_path_buf())
        })
    }

    /// Lit `buf.len()` octets à l'offset absolu `off` (pour le balayage des
    /// partitions).
    fn read_at(&self, off: u64, buf: &mut [u8]) -> R<()> {
        match self {
            Image::Ewf(_, r) => {
                // `read_at` renvoie une lecture courte en fin d'image : la refuser.
                let n = r.read_at(buf, off).map_err(|e| e.to_string())?;
                if n < buf.len() {
                    return Err("lecture au-delà de la fin de l'image".into());
                }
                Ok(())
            }
            Image::Raw(p) => {
                let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
                f.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
                f.read_exact(buf).map_err(|e| e.to_string())?;
                Ok(())
            }
            Image::Vhd(d) => d.read_at(off, buf).map_err(|e| e.to_string()),
        }
    }
}

/// Lecteur Read+Seek sur une partition donnée (fenêtre dans l'image).
fn open_window(img: &Image, base: u64, len: u64) -> R<OffsetReaderAny> {
    Ok(match img {
        Image::Ewf(p, _) => {
            let r = EwfReader::open(p).map_err(|e| e.to_string())?;
            OffsetReaderAny::Ewf(Box::new(OffsetReader::new(r, base, len).map_err(|e| e.to_string())?))
        }
        Image::Raw(p) => {
            let f = std::fs::File::open(p).map_err(|e| e.to_string())?;
            OffsetReaderAny::Raw(OffsetReader::new(f, base, len).map_err(|e| e.to_string())?)
        }
        Image::Vhd(d) => OffsetReaderAny::Vhd(OffsetReader::new(d.clone(), base, len).map_err(|e| e.to_string())?),
    })
}

/// Volume NTFS, plus un second lecteur pour ce que `ntfs-core` lit sans l'exposer
/// (liste d'attributs non résidente d'un dossier).
struct Ntfs {
    fs: NtfsFs<OffsetReaderAny>,
    side: std::sync::Mutex<OffsetReaderAny>,
}

impl std::ops::Deref for Ntfs {
    type Target = NtfsFs<OffsetReaderAny>;
    fn deref(&self) -> &Self::Target {
        &self.fs
    }
}

fn open_ntfs(img: &Image, base: u64, len: u64) -> R<Ntfs> {
    let fs = NtfsFs::open(open_window(img, base, len)?).map_err(|e| e.to_string())?;
    Ok(Ntfs { fs, side: std::sync::Mutex::new(open_window(img, base, len)?) })
}

/// Clichés instantanés (VSS) d'un volume NTFS, du plus ancien au plus récent :
/// (nom de dossier, libellé, système de fichiers du volume à la date du cliché).
fn ntfs_snapshots(img: &Image, base: u64, len: u64) -> Vec<(String, String, Ntfs)> {
    let Ok(mut r) = open_window(img, base, len) else { return vec![] };
    let snaps = crate::vss::list(&mut r);
    let mut out = Vec::new();
    for (i, s) in snaps.iter().enumerate() {
        let when = s.created.and_then(chrono::DateTime::from_timestamp_millis);
        let dir = format!("VSS{}_{}", i + 1, when.map_or("date-inconnue".into(), |d| d.format("%Y-%m-%d_%Hh%M").to_string()));
        let label = format!("cliché VSS {} du {}", i + 1, when.map_or("?".into(), |d| d.format("%d/%m/%Y %H:%M UTC").to_string()));
        let snap = || open_window(img, base, len).ok().and_then(|w| crate::vss::SnapshotReader::open(w, i));
        let (Some(a), Some(b)) = (snap(), snap()) else { continue };
        if let Ok(fs) = NtfsFs::open(OffsetReaderAny::Vss(Box::new(a))) {
            out.push((dir, label, Ntfs { fs, side: std::sync::Mutex::new(OffsetReaderAny::Vss(Box::new(b))) }));
        }
    }
    out
}

/// Adaptateur : `ext4-view` lit par offset absolu dans la partition.
struct ExtReader(OffsetReaderAny);

impl Ext4Read for ExtReader {
    fn read(
        &mut self,
        start_byte: u64,
        dst: &mut [u8],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync + 'static>> {
        self.0.seek(SeekFrom::Start(start_byte))?;
        self.0.read_exact(dst)?;
        Ok(())
    }
}

/// Ouvre un volume ext2/3/4 en lecture seule.
fn open_ext4(img: &Image, base: u64, len: u64) -> R<Ext4> {
    let reader = open_window(img, base, len)?;
    Ext4::load(Box::new(ExtReader(reader))).map_err(|e| e.to_string())
}

/// Enveloppe les deux types de fenêtres de partition derrière Read+Seek.
enum OffsetReaderAny {
    Ewf(Box<OffsetReader<EwfReader>>),
    Raw(OffsetReader<std::fs::File>),
    Vhd(OffsetReader<VDisk>),
    /// Volume NTFS tel qu'il était à un cliché instantané (VSS).
    Vss(Box<crate::vss::SnapshotReader<OffsetReaderAny>>),
}

impl Read for OffsetReaderAny {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self {
            OffsetReaderAny::Ewf(r) => r.read(buf),
            OffsetReaderAny::Raw(r) => r.read(buf),
            OffsetReaderAny::Vhd(r) => r.read(buf),
            OffsetReaderAny::Vss(r) => r.read(buf),
        }
    }
}
impl Seek for OffsetReaderAny {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        match self {
            OffsetReaderAny::Ewf(r) => r.seek(pos),
            OffsetReaderAny::Raw(r) => r.seek(pos),
            OffsetReaderAny::Vhd(r) => r.seek(pos),
            OffsetReaderAny::Vss(r) => r.seek(pos),
        }
    }
}

fn le32(b: &[u8], o: usize) -> u64 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as u64
}
fn le64(b: &[u8], o: usize) -> u64 {
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[o..o + 8]);
    u64::from_le_bytes(a)
}

/// Partitions (base, longueur) dont la signature satisfait `want`, en MBR ou GPT.
/// Longueur 0 = inconnue (image de partition unique, à l'offset 0).
fn partitions_where(img: &Image, want: fn(&Image, u64) -> bool) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut mbr = [0u8; 512];
    if img.read_at(0, &mut mbr).is_err() || mbr[510] != 0x55 || mbr[511] != 0xAA {
        // Pas de MBR : tenter un volume à l'offset 0 (image de partition).
        if want(img, 0) {
            out.push((0, 0));
        }
        return out;
    }
    let mut gpt = false;
    for i in 0..4 {
        let e = 446 + i * 16;
        let ptype = mbr[e + 4];
        let start = le32(&mbr, e + 8);
        let size = le32(&mbr, e + 12);
        if ptype == 0xEE {
            gpt = true;
            break;
        }
        if size > 0 && want(img, start * SECTOR) {
            out.push((start * SECTOR, size * SECTOR));
        }
    }
    if gpt {
        out.extend(gpt_where(img, want));
    }
    // À défaut, tenter l'offset 0 (image de partition unique).
    if out.is_empty() && want(img, 0) {
        out.push((0, 0));
    }
    out
}

/// Partitions GPT dont la signature satisfait `want`.
fn gpt_where(img: &Image, want: fn(&Image, u64) -> bool) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut hdr = [0u8; 512];
    if img.read_at(SECTOR, &mut hdr).is_err() || &hdr[0..8] != b"EFI PART" {
        return out;
    }
    let entry_lba = le64(&hdr, 72);
    let num = le32(&hdr, 80).min(256) as usize;
    // Spec : 128 × 2^n ; plafonnée pour qu'un en-tête corrompu ne demande pas des Go de mémoire.
    let esize = le32(&hdr, 84).clamp(128, 4096) as usize;
    let mut buf = vec![0u8; num * esize];
    if img.read_at(entry_lba * SECTOR, &mut buf).is_err() {
        return out;
    }
    for i in 0..num {
        let e = i * esize;
        if e + 48 > buf.len() {
            break;
        }
        let first = le64(&buf, e + 32);
        let last = le64(&buf, e + 40);
        if (first == 0 && last == 0) || last < first {
            continue; // entrée vide ou corrompue (évite un débordement)
        }
        let base = first * SECTOR;
        if want(img, base) {
            out.push((base, (last - first + 1) * SECTOR));
        }
    }
    out
}

/// FAT12/16/32 ou exFAT (clés USB, cartes SD).
fn is_fat(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 512];
    img.read_at(base, &mut b).is_ok() && crate::fat::is_fat_boot(&b)
}

fn is_ntfs(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 16];
    img.read_at(base, &mut b).is_ok() && &b[3..11] == b"NTFS    "
}

/// ext2/3/4 : magic 0xEF53 dans le superbloc (offset 1024), champ à +56.
fn is_ext4(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 2];
    img.read_at(base + 1080, &mut b).is_ok() && b == [0x53, 0xEF]
}

/// APFS (iOS, macOS) : magic « NXSB » du superbloc de conteneur à l'offset 32.
fn is_apfs(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 4];
    img.read_at(base + 32, &mut b).is_ok() && &b == b"NXSB"
}

/// F2FS (Android récent) : magic 0xF2F52010 au superbloc (offset 1024).
fn is_f2fs(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 4];
    img.read_at(base + 1024, &mut b).is_ok() && b == [0x10, 0x20, 0xF5, 0xF2]
}

// --- Parcours des profils --------------------------------------------------

/// Nom lu dans l'image (donnée non fiable) → composant de chemin de sortie sûr :
/// séparateurs et caractères interdits sous Windows remplacés, `.`/`..` refusés
/// (sinon un nom forgé comme `..\\..\\x` écrirait hors du dossier d'extraction).
pub(crate) fn safe_name(name: &str) -> Option<String> {
    let s: String = name
        .chars()
        .map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c })
        .collect();
    let s = s.trim_end_matches(['.', ' ']);
    (!s.is_empty()).then(|| s.to_string())
}

/// Enfants d'un répertoire : (nom, est_répertoire). Noms Win32 dédoublonnés.
fn list_dir(fs: &Ntfs, path: &str) -> Vec<(String, bool)> {
    list_dir_sized(fs, path, |_, n| !n.starts_with('$')).into_iter().map(|(n, d, _)| (n, d)).collect()
}

/// Les métafichiers `$MFT`, `$Extend`… n'existent qu'à la racine ; `$Recycle.Bin` y reste visible.
fn keep_ntfs_name(dir: &str, name: &str) -> bool {
    !(dir.is_empty() && name.starts_with('$')) || name.eq_ignore_ascii_case("$Recycle.Bin")
}

/// Comme `list_dir`, avec la taille (attribut $FILE_NAME, indicative) ; `keep(dossier, nom)` filtre.
fn list_dir_sized(fs: &Ntfs, path: &str, keep: fn(&str, &str) -> bool) -> Vec<(String, bool, u64)> {
    let Some(entries) = ntfs_resolve(fs, path).and_then(|r| dir_entries(fs, r)) else { return vec![] };
    let mut map: std::collections::BTreeMap<String, (String, bool, u64)> =
        std::collections::BTreeMap::new();
    for e in entries {
        if let Some(fnm) = e.file_name {
            // Nom court 8.3 seul (« JIMMYW~1 ») : doublon du nom Win32 du même fichier.
            if fnm.is_dos_namespace() {
                continue;
            }
            let name = fnm.name;
            if name == "." || !keep(path, &name) {
                continue;
            }
            let is_dir = fnm.flags & FILE_ATTR_DIR != 0;
            let key = name.to_ascii_lowercase();
            // Garde le nom le plus long (Win32 plutôt que 8.3).
            let size = fnm.real_size;
            map.entry(key)
                .and_modify(|v| {
                    if name.len() > v.0.len() {
                        *v = (name.clone(), is_dir, size.max(v.2));
                    }
                })
                .or_insert((name.clone(), is_dir, size));
        }
    }
    map.into_values().collect()
}

/// Entrées d'un dossier NTFS, y compris quand son index est rangé dans un
/// enregistrement d'extension ($ATTRIBUTE_LIST : gros dossiers comme Windows,
/// Program Files), cas que `directory_entries` ne suit pas.
fn dir_entries(fs: &Ntfs, rec: u64) -> Option<Vec<ntfs_core::IndexEntry>> {
    let data = fs.read_record(rec).ok()?;
    if let Ok(e) = fs.directory_entries(&data) {
        return Some(e);
    }
    let h = ntfs_core::MftRecordHeader::parse(&data).ok()?;
    let attrs = ntfs_core::parse_attributes(&data, h.first_attribute_offset as usize).ok()?;
    // Liste d'attributs résidente, ou non résidente quand le dossier porte beaucoup
    // d'attributs ($EA, $TXF_DATA… : cas d'un profil Tor Browser observé).
    // shortcut: $INDEX_ROOT et $INDEX_ALLOCATION dans le même enregistrement d'extension
    // (cas observé) ; sinon dossier partiel.
    let al = attrs.iter().find(|a| a.type_code == 0x20)?;
    let list = match al.resident_content(&data) {
        Some(c) => c.to_vec(),
        None => ntfs_core::read_attribute_value(&mut *fs.side.lock().ok()?, &data, al, fs.boot().cluster_size()).ok()?,
    };
    let ext = ntfs_core::parse_attribute_list(&list).ok()?.into_iter().find(|e| e.type_code == 0x90)?;
    fs.directory_entries(&fs.read_record(ext.base_reference.record_number).ok()?).ok()
}

/// Numéro d'enregistrement MFT d'un chemin (casse ignorée), via `dir_entries`.
fn ntfs_resolve(fs: &Ntfs, path: &str) -> Option<u64> {
    let mut cur = 5u64; // dossier racine
    for c in path.split(['/', '\\']).filter(|c| !c.is_empty()) {
        cur = dir_entries(fs, cur)?.iter().find_map(|e| {
            e.file_name.as_ref().filter(|f| f.name.eq_ignore_ascii_case(c)).map(|_| e.file_reference.record_number)
        })?;
    }
    Some(cur)
}

fn ntfs_read(fs: &Ntfs, path: &str, stream: Option<&str>, cap: usize) -> Option<Vec<u8>> {
    fs.read_data_by_record(ntfs_resolve(fs, path)?, stream, cap as u64).ok()
}

/// Date de modification d'un chemin NTFS, celle que montre l'Explorateur.
fn ntfs_mtime(fs: &Ntfs, path: &str) -> Option<i64> {
    si_modified(&fs.read_record(ntfs_resolve(fs, path)?).ok()?)
}

/// $STANDARD_INFORMATION de l'enregistrement MFT : la copie $FILE_NAME de l'index du dossier
/// n'est pas toujours tenue à jour par Windows.
fn si_modified(rec: &[u8]) -> Option<i64> {
    let h = ntfs_core::MftRecordHeader::parse(rec).ok()?;
    let attrs = ntfs_core::parse_attributes(rec, h.first_attribute_offset as usize).ok()?;
    let si = attrs.iter().find(|a| a.type_code == 0x10)?.resident_content(rec)?;
    let m = ntfs_core::StandardInformation::parse(si).ok()?.modified;
    (!m.is_zero()).then(|| (m.to_unix_nanos() / 1_000_000) as i64)
}

/// Copie un fichier NTFS vers `dest` s'il existe, avec sa date de modification d'origine.
/// Renvoie true si copié.
fn grab(fs: &Ntfs, path: &str, dest: &Path) -> bool {
    let data = match ntfs_read(fs, path, None, MAX_FILE) {
        Some(d) if !d.is_empty() => d,
        _ => return false,
    };
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ok = std::fs::write(dest, data).is_ok();
    if ok {
        crate::p2p::set_mtime(dest, ntfs_mtime(fs, path));
    }
    ok
}

/// Fichiers SQLite d'un profil (avec leurs sidecars -wal/-shm).
pub(crate) const CHROMIUM_FILES: &[&str] = &[
    "History", "Cookies", "Web Data", "Login Data", "Login Data For Account", "Bookmarks", "Favicons", "Top Sites", "Visited Links",
    "Shortcuts", "Preferences", "Secure Preferences", "Network Action Predictor",
    "DIPS", "Media History", "WebAssistDatabase", "Extension Cookies", "Collections/collectionsSQLite", "TransportSecurity", "Network Persistent State",
];
/// Fichiers rangés sous `Network/` dans les Chromium récents (copie : `Cookies-Network`, sinon même nom,
/// qui remplace l'ancienne copie de la racine du profil : la version récente prime).
pub(crate) const NETWORK_FILES: &[(&str, &str)] = &[
    ("Cookies", "Cookies-Network"),
    ("TransportSecurity", "TransportSecurity"),
    ("Network Persistent State", "Network Persistent State"),
];
pub(crate) const FIREFOX_FILES: &[&str] = &[
    "places.sqlite",
    "cookies.sqlite",
    "formhistory.sqlite",
    "favicons.sqlite",
    "logins.json",
    "prefs.js",
    "signedInUser.json",
    "extensions.json",
    "sessionstore.jsonlz4",
    "permissions.sqlite",
    "content-prefs.sqlite",
    "SiteSecurityServiceState.txt",
    "SiteSecurityServiceState.bin",
];

/// Copie les fichiers d'un sous-dossier de session (Chromium `Sessions`, Firefox
/// `sessionstore-backups`) : ce sont les derniers onglets ouverts.
fn grab_session_dir(fs: &Ntfs, src: &str, dest: &Path, extracted: &mut Vec<PathBuf>) {
    for (name, is_dir) in list_dir(fs, src) {
        let Some(n) = safe_name(&name).filter(|_| !is_dir) else { continue };
        let d = dest.join(n);
        if grab(fs, &format!("{src}/{name}"), &d) {
            extracted.push(d);
        }
    }
}
/// (dossier éditeur, produit) sous AppData/Local pour les navigateurs Chromium
/// qui suivent le schéma `.../User Data/<profil>/`.
const CHROMIUM_VENDORS: &[(&str, &str)] = &[
    ("Google", "Chrome"),
    ("Microsoft", "Edge"),
    ("BraveSoftware", "Brave-Browser"),
    ("Chromium", "Chromium"),
    ("Vivaldi", "Vivaldi"),
    ("Yandex", "YandexBrowser"),
];
/// Variantes d'Opera : profil directement sous Roaming/Opera Software/<variante>
/// (pas de niveau « User Data/<profil> »).
const OPERA_VARIANTS: &[&str] = &["Opera Stable", "Opera GX Stable", "Opera Next", "Opera Developer"];

fn grab_with_sidecars(fs: &Ntfs, src: &str, dest: &Path) -> bool {
    let ok = grab(fs, src, dest);
    if ok {
        for sfx in ["-wal", "-shm"] {
            let s = format!("{src}{sfx}");
            let d = dest.with_file_name(format!(
                "{}{}",
                dest.file_name().unwrap().to_string_lossy(),
                sfx
            ));
            grab(fs, &s, &d);
        }
    }
    ok
}

/// Dossiers LevelDB d'un profil Chromium : appareils synchronisés et
/// stockage de l'extension Media Router (appareils Cast). Non listés comme
/// artefacts : lus depuis le dossier de profil reconstitué.
fn grab_leveldb(fs: &Ntfs, profile: &str, dest: &Path) {
    for sub in PROFILE_DIRS {
        for (name, is_dir) in list_dir(fs, &format!("{profile}/{sub}")) {
            if let Some(n) = safe_name(&name).filter(|_| !is_dir) {
                grab(fs, &format!("{profile}/{sub}/{name}"), &dest.join(sub).join(n));
            }
        }
    }
    for f in PROFILE_LEGACY {
        grab(fs, &format!("{profile}/{f}"), &dest.join(f));
    }
}

/// IndexedDB Chromium : un dossier LevelDB par origine, désigné par son `CURRENT`.
fn grab_indexeddb(fs: &Ntfs, idb: &str, dest: &Path, extracted: &mut Vec<PathBuf>) {
    for (origin, is_dir) in list_dir(fs, idb) {
        let Some(o) = safe_name(&origin).filter(|o| is_dir && o.ends_with(".indexeddb.leveldb")) else { continue };
        for (name, d) in list_dir(fs, &format!("{idb}/{origin}")) {
            if let Some(n) = safe_name(&name).filter(|_| !d) {
                if grab(fs, &format!("{idb}/{origin}/{name}"), &dest.join(&o).join(&n)) && n == "CURRENT" {
                    extracted.push(dest.join(&o).join(n));
                }
            }
        }
    }
}

/// Dossiers LevelDB d'un profil Chromium : appareils synchronisés (Sync Data)
/// et stockage de l'extension Media Router (appareils Cast).
pub(crate) const PROFILE_DIRS: &[&str] = &[
    "Sync Data/LevelDB",
    "Platform Notifications",
    "Local Storage/leveldb",
    "Local Extension Settings/pkedcjkdefgpdelpbcmbmeomcjbeemfm",
    "Local Extension Settings/enhhojjnijigcajfphajepfemndkmdlo",
];
/// Équivalents SQLite des anciens Chrome.
pub(crate) const PROFILE_LEGACY: &[&str] = &[
    "Sync Data/SyncData.sqlite3",
    "Local Storage/chrome-extension_pkedcjkdefgpdelpbcmbmeomcjbeemfm_0.localstorage",
    "Local Storage/chrome-extension_enhhojjnijigcajfphajepfemndkmdlo_0.localstorage",
];

/// Relève les flux `Zone.Identifier` des fichiers des profils utilisateur (hors AppData)
/// dans `<label>.nfzone.tsv` : origine des fichiers téléchargés.
fn zone_ntfs(fs: &Ntfs, out: &Path, extracted: &mut Vec<PathBuf>, progress: &dyn Fn(&str), label: &str) {
    progress(&format!("{label} — origine des téléchargements (Zone.Identifier)…"));
    let mut found = Vec::new();
    let mut stack: Vec<(String, usize)> = vec![("Users".into(), 0)];
    let mut seen = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        for (name, is_dir, size) in list_dir_sized(fs, &dir, |_, n| !n.starts_with('$')) {
            let rel = format!("{dir}/{name}");
            if is_dir {
                if depth < 16 && !name.eq_ignore_ascii_case("AppData") {
                    stack.push((rel, depth + 1));
                }
                continue;
            }
            seen += 1;
            if seen % 2000 == 0 {
                progress(&format!("{label} — Zone.Identifier : {seen} fichiers examinés"));
            }
            if seen > 500_000 {
                break;
            }
            if let Some(ads) = ntfs_read(fs, &rel, Some("Zone.Identifier"), usize::MAX) {
                found.push((rel, size, String::from_utf8_lossy(&ads).into_owned()));
            }
        }
    }
    if found.is_empty() {
        return;
    }
    let stem: String = label.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let p = out.join(format!("{stem}{}", crate::zone::ZONE_SUFFIX));
    if std::fs::create_dir_all(out).is_ok() && crate::zone::write_tsv(&p, &found).is_ok() {
        extracted.push(p);
    }
}

/// Extrait tous les fichiers de profil de navigateur d'un volume NTFS.
fn extract_volume(
    fs: &Ntfs,
    out: &Path,
    extracted: &mut Vec<PathBuf>,
    progress: &dyn Fn(&str),
    label: &str,
) {
    extract_tor_ntfs(fs, out, extracted);
    zone_ntfs(fs, out, extracted, progress, label);
    let users = list_dir(fs, "Users");
    for (user, is_dir) in users {
        if crate::cancel::requested() {
            return;
        }
        let Some(user_out) = safe_name(&user).filter(|_| is_dir) else { continue };
        progress(&format!("{label} — utilisateur « {user} »…"));
        let la = format!("Users/{user}/AppData/Local");
        let ra = format!("Users/{user}/AppData/Roaming");

        // Navigateurs Chromium.
        for (vendor, product) in CHROMIUM_VENDORS {
            let udata = format!("{la}/{vendor}/{product}/User Data");
            for (profile, pdir) in list_dir(fs, &udata) {
                if !pdir {
                    continue;
                }
                let low = profile.to_ascii_lowercase();
                if !(low == "default" || low.starts_with("profile") || low == "guest profile") {
                    continue;
                }
                let Some(prof_out) = safe_name(&profile) else { continue };
                for f in CHROMIUM_FILES {
                    let src = format!("{udata}/{profile}/{f}");
                    let dest = out.join(&user_out).join(product).join(&prof_out).join(f);
                    if grab_with_sidecars(fs, &src, &dest) {
                        extracted.push(dest);
                    }
                }
                grab_leveldb(fs, &format!("{udata}/{profile}"), &out.join(&user_out).join(product).join(&prof_out));
                grab_indexeddb(fs, &format!("{udata}/{profile}/IndexedDB"), &out.join(&user_out).join(product).join(&prof_out).join("IndexedDB"), extracted);
                grab_session_dir(fs, &format!("{udata}/{profile}/Sessions"), &out.join(&user_out).join(product).join(&prof_out).join("Sessions"), extracted);
                // Fichiers récents (sous Network/).
                for (f, to) in NETWORK_FILES {
                    let dest = out.join(&user_out).join(product).join(&prof_out).join(to);
                    if grab(fs, &format!("{udata}/{profile}/Network/{f}"), &dest) && !extracted.contains(&dest) {
                        extracted.push(dest);
                    }
                }
            }
        }

        // Internet Explorer / Edge Legacy.
        let src = format!("{la}/Microsoft/Windows/WebCache/WebCacheV01.dat");
        let dest = out.join(&user_out).join("IE_Edge").join("WebCacheV01.dat");
        if grab(fs, &src, &dest) {
            extracted.push(dest);
        }

        // Opera (Chromium) : profil directement sous Roaming/Opera Software/<variante>.
        for variant in OPERA_VARIANTS {
            let base = format!("{ra}/Opera Software/{variant}");
            let vdir = variant.replace(' ', "_");
            for f in CHROMIUM_FILES {
                let src = format!("{base}/{f}");
                let dest = out.join(&user_out).join(&vdir).join(f);
                if grab_with_sidecars(fs, &src, &dest) {
                    extracted.push(dest);
                }
            }
            grab_leveldb(fs, &base, &out.join(&user_out).join(&vdir));
            for (f, to) in NETWORK_FILES {
                let dest = out.join(&user_out).join(&vdir).join(to);
                if grab(fs, &format!("{base}/Network/{f}"), &dest) && !extracted.contains(&dest) {
                    extracted.push(dest);
                }
            }
        }

        // Firefox et ses dérivés.
        for (root, product) in FIREFOX_ROOTS {
            let ff = format!("{ra}/{root}");
            for (profile, pdir) in list_dir(fs, &ff) {
                let Some(prof_out) = safe_name(&profile).filter(|_| pdir) else { continue };
                let dest = out.join(&user_out).join(product).join(&prof_out);
                grab_firefox_profile(fs, &format!("{ff}/{profile}"), &format!("{la}/{root}/{profile}/cache2"), &dest, extracted);
            }
        }
    }
}

/// Profil Firefox (ou Tor Browser) : fichiers connus, cache disque `cache2`,
/// `sessionstore-backups`, `bookmarkbackups` et IndexedDB (storage/default/<origine>/idb).
fn grab_firefox_profile(fs: &Ntfs, prof: &str, c2: &str, dest: &Path, extracted: &mut Vec<PathBuf>) {
    for f in FIREFOX_FILES {
        let d = dest.join(f);
        if grab_with_sidecars(fs, &format!("{prof}/{f}"), &d) {
            extracted.push(d);
        }
    }
    let c2_out = dest.join("cache2");
    // shortcut: 20 000 entrées au plus par profil, chacune copiée entière (MAX_FILE) ; à revoir si des caches plus gros comptent.
    let entries: Vec<String> = list_dir(fs, &format!("{c2}/entries")).into_iter().filter(|(_, d)| !d).map(|(n, _)| n).take(20_000).collect();
    if !entries.is_empty() && grab(fs, &format!("{c2}/index"), &c2_out.join("index")) {
        for n in entries.iter().filter_map(|n| safe_name(n)) {
            grab(fs, &format!("{c2}/entries/{n}"), &c2_out.join("entries").join(&n));
        }
        extracted.push(c2_out.join("index"));
    }
    // Sauvegardes de session et de favoris (jsonlz4 : derniers onglets, marque-pages).
    for sub in ["sessionstore-backups", "bookmarkbackups"] {
        grab_session_dir(fs, &format!("{prof}/{sub}"), &dest.join(sub), extracted);
    }
    let st = format!("{prof}/storage/default");
    for (origin, odir) in list_dir(fs, &st) {
        let Some(o) = safe_name(&origin).filter(|_| odir) else { continue };
        for (f, fdir) in list_dir(fs, &format!("{st}/{origin}/idb")) {
            let Some(n) = safe_name(&f).filter(|n| !fdir && n.ends_with(".sqlite")) else { continue };
            let d = dest.join("storage").join(&o).join(n);
            if grab_with_sidecars(fs, &format!("{st}/{origin}/idb/{f}"), &d) {
                extracted.push(d);
            }
        }
    }
}

/// Dossiers de profils (sous AppData/Roaming) de Firefox et de ses dérivés.
pub const FIREFOX_ROOTS: &[(&str, &str)] = &[
    ("Mozilla/Firefox/Profiles", "Firefox"),
    ("librewolf/Profiles", "LibreWolf"),
    ("Waterfox/Profiles", "Waterfox"),
    ("Floorp/Profiles", "Floorp"),
    ("zen/Profiles", "Zen Browser"),
];

/// Dossier d'installation de Tor Browser (portable : pas de chemin fixe).
pub fn is_tor_dir(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.starts_with("tor browser") || n.starts_with("tor-browser") || n == "torbrowser"
}

pub const TOR_PROFILE: &str = "Browser/TorBrowser/Data/Browser/profile.default";
pub const TOR_DATA: &str = "Browser/TorBrowser/Data/Tor";
pub const TOR_FILES: &[&str] = &["state", "torrc", "torrc-defaults"];

/// Tor Browser aux emplacements habituels : Bureau, Téléchargements, Documents,
/// OneDrive et AppData/Local de chaque utilisateur ; racine et Program Files.
/// shortcut: un dossier Tor rangé ailleurs n'est pas trouvé, cf. analyse approfondie (Task 8 du plan).
fn extract_tor_ntfs(fs: &Ntfs, out: &Path, extracted: &mut Vec<PathBuf>) {
    let mut parents: Vec<(String, String)> = Vec::new(); // (chemin parent, dossier de sortie)
    for (user, is_dir) in list_dir(fs, "Users") {
        let Some(user_out) = safe_name(&user).filter(|_| is_dir) else { continue };
        for sub in ["Desktop", "Downloads", "Documents", "OneDrive/Desktop", "OneDrive/Bureau", "AppData/Local"] {
            parents.push((format!("Users/{user}/{sub}"), user_out.clone()));
        }
    }
    for p in ["", "Program Files", "Program Files (x86)"] {
        parents.push((p.to_string(), "_racine".to_string()));
    }
    for (parent, who) in parents {
        for (name, is_dir) in list_dir(fs, &parent) {
            let Some(name_out) = safe_name(&name).filter(|_| is_dir && is_tor_dir(&name)) else { continue };
            let base = if parent.is_empty() { name.clone() } else { format!("{parent}/{name}") };
            let root = out.join(&who).join(&name_out);
            // Tor Browser portable : cache2 dans le profil même (pas de AppData/Local).
            let prof = format!("{base}/{TOR_PROFILE}");
            grab_firefox_profile(fs, &prof, &format!("{prof}/cache2"), &root.join(TOR_PROFILE), extracted);
            for f in TOR_FILES {
                let dest = root.join(TOR_DATA).join(f);
                if grab(fs, &format!("{base}/{TOR_DATA}/{f}"), &dest) {
                    extracted.push(dest);
                }
            }
            // Version de Tor Browser (lue par browser_version_install), pas un artefact.
            grab(fs, &format!("{base}/Browser/tbb_version.json"), &root.join("Browser/tbb_version.json"));
        }
    }
}

// --- Volumes FAT / exFAT (supports amovibles) -----------------------------

/// Parcours récursif : tout dossier contenant un fichier de profil connu
/// (History, places.sqlite, WebCacheV01.dat) est extrait. Couvre l'arborescence
/// Windows comme les navigateurs portables sur clé USB.
fn extract_fat<T: Read + Seek>(
    fs: &mut FatFs<T>,
    entries: Vec<FatEntry>,
    rel: &Path,
    out: &Path,
    extracted: &mut Vec<PathBuf>,
    depth: u32,
    seen: &mut std::collections::HashSet<u32>,
) {
    let find = |name: &str| entries.iter().find(|e| e.name.eq_ignore_ascii_case(name)).cloned();
    let dest_dir = out.join("fat").join(rel);
    let copy = |fs: &mut FatFs<T>, e: &FatEntry, dest: PathBuf| -> bool {
        match fs.read(e, MAX_FILE as u64) {
            Ok(d) if !d.is_empty() => {
                let _ = std::fs::create_dir_all(dest.parent().unwrap());
                let ok = std::fs::write(&dest, d).is_ok();
                if ok {
                    crate::p2p::set_mtime(&dest, e.modified);
                }
                ok
            }
            _ => false,
        }
    };
    if ["History", "places.sqlite", "WebCacheV01.dat"].iter().any(|m| find(m).is_some()) {
        for f in CHROMIUM_FILES.iter().chain(FIREFOX_FILES).chain(&["WebCacheV01.dat"]) {
            let Some(e) = find(f).filter(|e| !e.is_dir) else { continue };
            let dest = dest_dir.join(f);
            if copy(fs, &e, dest.clone()) {
                extracted.push(dest);
                for sfx in ["-wal", "-shm"] {
                    if let Some(s) = find(&format!("{f}{sfx}")) {
                        copy(fs, &s, dest_dir.join(format!("{f}{sfx}")));
                    }
                }
            }
        }
        // Sync Data / Local Storage / Local Extension Settings (+ formats anciens).
        for sub in PROFILE_DIRS.iter().chain(PROFILE_LEGACY) {
            let parts: Vec<&str> = sub.split('/').collect();
            let mut cur = entries.clone();
            let mut target: Option<FatEntry> = None;
            for (i, part) in parts.iter().enumerate() {
                let Some(e) = cur.iter().find(|e| e.name.eq_ignore_ascii_case(part)).cloned() else { break };
                if i + 1 == parts.len() {
                    target = Some(e);
                } else if e.is_dir {
                    cur = fs.list(&e).unwrap_or_default();
                } else {
                    break;
                }
            }
            let Some(t) = target else { continue };
            if t.is_dir {
                for f in fs.list(&t).unwrap_or_default().iter().filter(|e| !e.is_dir) {
                    if let Some(n) = safe_name(&f.name) {
                        copy(fs, f, dest_dir.join(sub).join(n));
                    }
                }
            } else {
                copy(fs, &t, dest_dir.join(sub));
            }
        }
        if let Some(net) = find("Network").filter(|e| e.is_dir) {
            let sub = fs.list(&net).unwrap_or_default();
            for (f, to) in NETWORK_FILES {
                if let Some(c) = sub.iter().find(|e| e.name.eq_ignore_ascii_case(f)) {
                    let dest = dest_dir.join(to);
                    if copy(fs, c, dest.clone()) && !extracted.contains(&dest) {
                        extracted.push(dest);
                    }
                }
            }
        }
    }
    let tor_state = find("state").filter(|e| !e.is_dir).is_some_and(|e| {
        fs.read(&e, 64).is_ok_and(|d| crate::tor::is_tor_state(&d))
    });
    if tor_state || entries.iter().any(|e| !e.is_dir && e.name.to_ascii_lowercase().starts_with("torrc")) {
        for f in TOR_FILES {
            let Some(e) = find(f).filter(|e| !e.is_dir && (*f != "state" || tor_state)) else { continue };
            let dest = dest_dir.join(f);
            if copy(fs, &e, dest.clone()) {
                extracted.push(dest);
            }
        }
    }
    if depth >= 24 {
        return; // garde-fou : arborescence trop profonde
    }
    for d in entries.iter().filter(|e| e.is_dir) {
        // Dossier déjà visité (même 1er cluster) : boucle dans un volume corrompu.
        let Some(name) = safe_name(&d.name).filter(|_| seen.insert(d.first)) else { continue };
        let sub = fs.list(d).unwrap_or_default();
        extract_fat(fs, sub, &rel.join(name), out, extracted, depth + 1, seen);
    }
}

// --- Volumes ext4 (Android) ------------------------------------------------

/// Copie un fichier ext4 vers `dest` s'il existe et tient dans le plafond.
fn grab_ext4(ext: &Ext4, path: &str, dest: &Path) -> bool {
    let mtime = match ext.metadata(path) {
        Ok(m) if m.len() > 0 && m.len() as usize <= MAX_FILE => m.modified().seconds().saturating_mul(1000),
        _ => return false,
    };
    let data = match ext.read(path) {
        Ok(d) if !d.is_empty() => d,
        _ => return false,
    };
    if let Some(parent) = dest.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let ok = std::fs::write(dest, data).is_ok();
    if ok {
        crate::p2p::set_mtime(dest, Some(mtime));
    }
    ok
}

/// Fichier ext4 et ses sidecars -wal/-shm.
fn grab_ext4_with_sidecars(ext: &Ext4, src: &str, dest: &Path) -> bool {
    let ok = grab_ext4(ext, src, dest);
    if ok {
        for sfx in ["-wal", "-shm"] {
            let d = dest.with_file_name(format!(
                "{}{}",
                dest.file_name().unwrap().to_string_lossy(),
                sfx
            ));
            grab_ext4(ext, &format!("{src}{sfx}"), &d);
        }
    }
    ok
}

/// Paquets Android : (paquet, sous-dossier du profil sous le dossier de données).
/// Les chemins Opera et Samsung sont à vérifier sur image réelle.
pub(crate) const ANDROID_CHROMIUM: &[(&str, &str)] = &[
    ("com.android.chrome", "app_chrome/Default"),
    ("com.microsoft.emmx", "app_chrome/Default"),
    ("com.sec.android.app.sbrowser", "app_sbrowser/Default"),
    ("com.opera.browser", "app_opera/Default"),
    ("com.opera.gx", "app_opera/Default"),
];
/// Racines de données applicatives : `/data/data` puis `/data/user/0`.
const ANDROID_ROOTS: &[&str] = &["/data/data", "/data/user/0"];

/// Extrait les profils de navigateurs Android d'un volume ext4.
fn extract_android(ext: &Ext4, out: &Path, extracted: &mut Vec<PathBuf>) {
    for (pkg, rel) in ANDROID_CHROMIUM {
        for root in ANDROID_ROOTS {
            let before = extracted.len();
            let base = format!("{root}/{pkg}/{rel}");
            let dir = out.join("android").join(pkg);
            for f in CHROMIUM_FILES {
                let dest = dir.join(f);
                if grab_ext4_with_sidecars(ext, &format!("{base}/{f}"), &dest) {
                    extracted.push(dest);
                }
            }
            for (f, to) in NETWORK_FILES {
                let dest = dir.join(to);
                if grab_ext4(ext, &format!("{base}/Network/{f}"), &dest) && !extracted.contains(&dest) {
                    extracted.push(dest);
                }
            }
            if extracted.len() > before {
                for sub in PROFILE_DIRS {
                    let Ok(entries) = ext.read_dir(format!("{base}/{sub}").as_str()) else { continue };
                    for entry in entries.flatten() {
                        let Ok(name) = entry.file_name().as_str().map(str::to_string) else { continue };
                        if let Some(n) = safe_name(&name).filter(|n| n != "." && n != "..") {
                            grab_ext4(ext, &format!("{base}/{sub}/{name}"), &dir.join(sub).join(n));
                        }
                    }
                }
                for f in PROFILE_LEGACY {
                    grab_ext4(ext, &format!("{base}/{f}"), &dir.join(f));
                }
            }
            if extracted.len() > before {
                break;
            }
        }
    }

    // Mi Browser (Xiaomi) : databases/browser2.db, selon la variante du paquet.
    for pkg in ["com.mi.globalbrowser", "com.android.browser", "com.miui.browser", "com.xiaomi.browser"] {
        for root in ANDROID_ROOTS {
            let dest = out.join("android").join(pkg).join("browser2.db");
            if grab_ext4_with_sidecars(ext, &format!("{root}/{pkg}/databases/browser2.db"), &dest) {
                extracted.push(dest);
                break;
            }
        }
    }

    // Firefox Android : files/mozilla/<profil>/.
    for root in ANDROID_ROOTS {
        let before = extracted.len();
        let pkg = "org.mozilla.firefox";
        let ff = format!("{root}/{pkg}/files/mozilla");
        if let Ok(entries) = ext.read_dir(ff.as_str()) {
            for entry in entries.flatten() {
                let name = match entry.file_name().as_str() {
                    Ok(n) if n != "." && n != ".." => n.to_string(),
                    _ => continue,
                };
                let Some(name_out) = safe_name(&name) else { continue };
                for f in FIREFOX_FILES {
                    let dest = out.join("android").join(pkg).join(&name_out).join(f);
                    if grab_ext4_with_sidecars(ext, &format!("{ff}/{name}/{f}"), &dest) {
                        extracted.push(dest);
                    }
                }
            }
        }
        if extracted.len() > before {
            break;
        }
    }
}

// --- Parcours complet des volumes (analyse approfondie) -----------------------

use crate::deepscan::{FsEntry, VolumeFs};

struct NtfsVol(Ntfs);

impl VolumeFs for NtfsVol {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        list_dir_sized(&self.0, rel, keep_ntfs_name).into_iter().map(|(name, is_dir, size)| FsEntry { name, is_dir, size }).collect()
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        // La taille de l'index peut être périmée : on lit au plus cap+1 octets.
        let d = ntfs_read(&self.0, rel, None, cap.saturating_add(1) as usize)?;
        (d.len() as u64 <= cap).then_some(d)
    }
    fn modified(&mut self, rel: &str) -> Option<i64> {
        ntfs_mtime(&self.0, rel)
    }
    /// Lecture par plage via la runlist ($DATA non nommé) : fichiers trop gros pour `read`.
    fn read_range(&mut self, rel: &str, off: u64, len: usize) -> Option<Vec<u8>> {
        let runs = self.0.runs_by_record(ntfs_resolve(&self.0, rel)?, None).ok()?;
        let cs = self.0.boot().cluster_size();
        let end = off.saturating_add(len as u64);
        let mut out = Vec::with_capacity(len);
        let mut reader = self.0.side.lock().ok()?;
        let mut pos = 0u64;
        for run in &runs {
            let (rs, re) = (pos, pos + run.length * cs);
            pos = re;
            if rs >= end {
                break;
            }
            let a = rs.max(off + out.len() as u64);
            let b = re.min(end);
            if a >= b {
                continue;
            }
            let n = (b - a) as usize;
            match run.lcn {
                Some(lcn) => {
                    reader.seek(SeekFrom::Start(lcn * cs + (a - rs))).ok()?;
                    let mut buf = vec![0u8; n];
                    reader.read_exact(&mut buf).ok()?;
                    out.extend_from_slice(&buf);
                }
                None => out.resize(out.len() + n, 0), // fragment creux
            }
        }
        Some(out)
    }
}

struct Ext4Vol(Ext4);

impl VolumeFs for Ext4Vol {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let Ok(rd) = self.0.read_dir(format!("/{rel}").as_str()) else { return vec![] };
        rd.flatten()
            .filter_map(|e| {
                let name = e.file_name().as_str().ok()?.to_string();
                let is_dir = e.file_type().ok()?.is_dir();
                let size = if is_dir { 0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
                Some(FsEntry { name, is_dir, size })
            })
            .collect()
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let p = format!("/{rel}");
        if self.0.metadata(p.as_str()).ok()?.len() > cap {
            return None;
        }
        self.0.read(p.as_str()).ok()
    }
    fn modified(&mut self, rel: &str) -> Option<i64> {
        Some(self.0.metadata(format!("/{rel}").as_str()).ok()?.modified().seconds().saturating_mul(1000))
    }
}

struct FatVol {
    fs: FatFs<OffsetReaderAny>,
    known: std::collections::HashMap<String, FatEntry>,
    /// Premiers clusters des dossiers déjà listés : une entrée corrompue pointant vers un ancêtre ne boucle pas.
    listed: std::collections::HashSet<u32>,
}

impl VolumeFs for FatVol {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let entries = if rel.is_empty() {
            self.fs.root().unwrap_or_default()
        } else {
            match self.known.get(rel).cloned() {
                Some(d) if self.listed.insert(d.first) => self.fs.list(&d).unwrap_or_default(),
                _ => return vec![],
            }
        };
        let mut out = Vec::new();
        for e in entries {
            let child = if rel.is_empty() { e.name.clone() } else { format!("{rel}/{}", e.name) };
            out.push(FsEntry { name: e.name.clone(), is_dir: e.is_dir, size: e.size });
            self.known.insert(child, e);
        }
        out
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let e = self.known.get(rel)?.clone();
        if e.size > cap {
            return None;
        }
        self.fs.read(&e, cap).ok()
    }
    fn modified(&mut self, rel: &str) -> Option<i64> {
        self.known.get(rel)?.modified
    }
}

/// Tous les volumes lisibles d'une image : (« NTFS 1/2 », système de fichiers).
pub fn volumes(image_path: &str) -> R<Vec<(String, Box<dyn VolumeFs>)>> {
    if crate::ad1::is_ad1(Path::new(image_path)) {
        return Ok(vec![("AD1".into(), Box::new(crate::ad1::Ad1Vol::open(Path::new(image_path))?))]);
    }
    let img = Image::open(Path::new(image_path))?;
    let mut out: Vec<(String, Box<dyn VolumeFs>)> = Vec::new();
    let wide = |len: u64| if len == 0 { u64::MAX / 2 } else { len };
    let ntfs = partitions_where(&img, is_ntfs);
    for (i, (base, len)) in ntfs.iter().copied().enumerate() {
        if let Ok(fs) = open_ntfs(&img, base, wide(len)) {
            out.push((format!("NTFS {}/{}", i + 1, ntfs.len()), Box::new(NtfsVol(fs))));
        }
        for (_, label, fs) in ntfs_snapshots(&img, base, wide(len)) {
            out.push((format!("NTFS {}/{} — {label}", i + 1, ntfs.len()), Box::new(NtfsVol(fs))));
        }
    }
    let ext = partitions_where(&img, is_ext4);
    for (i, (base, len)) in ext.iter().copied().enumerate() {
        if let Ok(fs) = open_ext4(&img, base, wide(len)) {
            out.push((format!("ext4 {}/{}", i + 1, ext.len()), Box::new(Ext4Vol(fs))));
        }
    }
    let fat = partitions_where(&img, is_fat);
    for (i, (base, len)) in fat.iter().copied().enumerate() {
        let Ok(reader) = open_window(&img, base, wide(len)) else { continue };
        if let Ok(fs) = FatFs::open(reader) {
            out.push((format!("FAT {}/{}", i + 1, fat.len()), Box::new(FatVol { fs, known: Default::default(), listed: Default::default() })));
        }
    }
    if out.is_empty() {
        return Err("Aucun volume NTFS, ext4, FAT ou exFAT lisible dans l'image.".into());
    }
    Ok(out)
}

/// Extrait les fichiers de profil de navigateur d'une image E01 (ou brute)
/// vers `out_dir`. Renvoie les chemins extraits.
///
/// Volumes lus : NTFS (Windows), ext4 (Android) et FAT/exFAT (supports amovibles). APFS (iOS, macOS) et F2FS
/// (Android récent) sont détectés mais non lus : un message explicite est
/// renvoyé lorsque rien n'a pu être extrait.
pub fn extract_browser_files(image_path: &str, out_dir: &Path) -> R<Vec<PathBuf>> {
    extract_browser_files_with(image_path, out_dir, &|_| {})
}

/// Comme `extract_browser_files`, en signalant l'avancement par `progress`.
pub fn extract_browser_files_with(image_path: &str, out_dir: &Path, progress: &dyn Fn(&str)) -> R<Vec<PathBuf>> {
    // Image logique (fichiers, pas de partitions) : chemin à part.
    if crate::ad1::is_ad1(Path::new(image_path)) {
        return crate::ad1::extract(image_path, out_dir, progress);
    }
    progress("Ouverture de l'image…");
    let img = Image::open(Path::new(image_path))?;
    progress("Recherche des partitions…");
    let ntfs = partitions_where(&img, is_ntfs);
    let ext = partitions_where(&img, is_ext4);
    let apfs = partitions_where(&img, is_apfs);
    let f2fs = partitions_where(&img, is_f2fs);
    let fat = partitions_where(&img, is_fat);
    let mut extracted = Vec::new();
    for (i, (base, len)) in ntfs.iter().copied().enumerate() {
        // Longueur inconnue (image de partition) -> fenêtre très large.
        let len = if len == 0 { u64::MAX / 2 } else { len };
        let label = format!("Volume NTFS {}/{}", i + 1, ntfs.len());
        progress(&format!("{label}…"));
        if let Ok(fs) = open_ntfs(&img, base, len) {
            extract_volume(&fs, out_dir, &mut extracted, progress, &label);
        }
        // Clichés instantanés : profils tels qu'ils étaient (historiques d'avant un effacement…).
        for (dir, snap, fs) in ntfs_snapshots(&img, base, len) {
            if crate::cancel::requested() {
                break;
            }
            extract_volume(&fs, &out_dir.join(dir), &mut extracted, progress, &format!("{label} — {snap}"));
        }
    }
    for (i, (base, len)) in ext.iter().copied().enumerate() {
        progress(&format!("Volume ext4 {}/{} (Android)…", i + 1, ext.len()));
        let len = if len == 0 { u64::MAX / 2 } else { len };
        if let Ok(fs) = open_ext4(&img, base, len) {
            extract_android(&fs, out_dir, &mut extracted);
        }
    }
    for (i, (base, len)) in fat.iter().copied().enumerate() {
        progress(&format!("Volume FAT {}/{}…", i + 1, fat.len()));
        let len = if len == 0 { u64::MAX / 2 } else { len };
        let Ok(reader) = open_window(&img, base, len) else { continue };
        let Ok(mut fs) = FatFs::open(reader) else { continue };
        let root = fs.root().unwrap_or_default();
        let mut seen = std::collections::HashSet::new();
        extract_fat(&mut fs, root, Path::new(&format!("vol{i}")), out_dir, &mut extracted, 0, &mut seen);
    }
    if !(ntfs.is_empty() && ext.is_empty() && fat.is_empty()) {
        crate::p2p::collect_image(image_path, out_dir, &mut extracted, progress);
        crate::winact::collect_image(image_path, out_dir, &mut extracted, progress);
    }
    if extracted.is_empty() && ntfs.is_empty() && fat.is_empty() {
        if !apfs.is_empty() {
            return Err(
                "Volume APFS détecté (iOS ou macOS) : sa lecture n'est pas prise en charge, \
                 aucun profil extrait."
                    .into(),
            );
        }
        if !f2fs.is_empty() {
            return Err(
                "Volume F2FS détecté (Android récent) : sa lecture n'est pas prise en charge, \
                 aucun profil extrait."
                    .into(),
            );
        }
        if ext.is_empty() {
            return Err(with_limits("Aucun volume NTFS, ext4, FAT ou exFAT reconnu dans l'image.".into(), &img));
        }
    }
    if crate::cancel::requested() {
        return Err(crate::cancel::MSG.into());
    }
    if extracted.is_empty() {
        let vols: Vec<String> = [("NTFS", ntfs.len()), ("ext4", ext.len()), ("FAT/exFAT", fat.len())]
            .iter()
            .filter(|(_, n)| *n > 0)
            .map(|(k, n)| format!("{n} volume(s) {k}"))
            .collect();
        return Err(with_limits(format!(
            "Image lue ({}) : aucun profil de navigateur, logiciel P2P, messagerie ni trace Windows trouvé. Disque de données sans dossier Users ? Une image de disque contenue dans celui-ci (.vhd, .vhdx, .E01…) doit être extraite puis ouverte à part.",
            vols.join(", ")
        ), &img));
    }
    progress(&format!("{} fichier(s) de navigateur ou P2P extrait(s).", extracted.len()));
    Ok(extracted)
}

/// Message d'échec complété par les volumes non lus : « aucun profil » ne vaut que pour le reste.
fn with_limits(msg: String, img: &Image) -> String {
    let l = volume_limits(img);
    if l.is_empty() { msg } else { format!("{msg} Attention : {}.", l.join(" ; ")) }
}

/// Volume chiffré par BitLocker : signature à la place de « NTFS ».
fn is_bitlocker(img: &Image, base: u64) -> bool {
    let mut b = [0u8; 8];
    img.read_at(base + 3, &mut b).is_ok() && &b == b"-FVE-FS-"
}

/// Partition occupée dont aucun système de fichiers n'est reconnu. Une partition dont le début est
/// vide (réservée Microsoft) n'en fait pas partie ; 68 Kio couvrent le superbloc btrfs (64 Kio).
fn is_unknown(img: &Image, base: u64) -> bool {
    // Offset 0 : table de partitions, ou volume unique déjà examiné par les autres signatures.
    if base == 0 || [is_ntfs, is_ext4, is_fat, is_apfs, is_f2fs, is_bitlocker].iter().any(|is| is(img, base)) {
        return false;
    }
    let mut b = vec![0u8; 68 * 1024];
    img.read_at(base, &mut b).is_err() || b.iter().any(|x| *x != 0)
}

/// Volumes présents mais non lus : chiffrés, non gérés, non reconnus ou endommagés.
fn volume_limits(img: &Image) -> Vec<String> {
    let mut out = Vec::new();
    let mut add = |want: fn(&Image, u64) -> bool, text: &dyn Fn(u64, u64) -> Option<String>| {
        for (base, len) in partitions_where(img, want) {
            if let Some(t) = text(base, if len == 0 { u64::MAX / 2 } else { len }) {
                out.push(format!("volume à l'octet {base} non lu, {t}"));
            }
        }
    };
    add(is_bitlocker, &|_, _| Some("chiffré par BitLocker".into()));
    add(is_apfs, &|_, _| Some("système de fichiers APFS non pris en charge".into()));
    add(is_f2fs, &|_, _| Some("système de fichiers F2FS non pris en charge".into()));
    add(is_ntfs, &|b, l| open_ntfs(img, b, l).err().map(|e| format!("NTFS : {e}")));
    add(is_ext4, &|b, l| open_ext4(img, b, l).err().map(|e| format!("ext4 : {e}")));
    add(is_fat, &|b, l| open_window(img, b, l).and_then(FatFs::open).err().map(|e| format!("FAT/exFAT : {e}")));
    // Un volume seul, sans table de partitions, a lui aussi 0x55AA en fin de secteur :
    // son code d'amorçage serait pris pour des partitions.
    if ![is_ntfs, is_ext4, is_fat, is_apfs, is_f2fs, is_bitlocker].iter().any(|is| is(img, 0)) {
        add(is_unknown, &|_, _| Some("système de fichiers non reconnu".into()));
    }
    out
}

/// Ce qui n'est pas lu dans une image par ailleurs exploitable : volumes non lus, segments AD1 absents.
pub fn image_limits(image_path: &str) -> Vec<String> {
    let path = Path::new(image_path);
    if crate::ad1::is_ad1(path) {
        let missing = crate::ad1::Ad1Vol::open(path).map(|v| v.missing_segments()).unwrap_or_default();
        return if missing.is_empty() { vec![] } else { vec![format!("segments AD1 absents {missing:?}, fichiers concernés illisibles")] };
    }
    let Ok(img) = Image::open(path) else { return vec![] };
    volume_limits(&img)
}

/// Charge une image E01 : extrait les fichiers de profil puis les parse comme
/// des sources ordinaires.
pub fn load_e01(image_path: &str) -> R<Vec<Artifact>> {
    let tmp = std::env::temp_dir().join(format!(
        "navforensics_e01_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let files = extract_browser_files(image_path, &tmp)?;

    let mut arts = Vec::new();
    for f in &files {
        // Chaque base est chargée ; les sidecars (-wal/-shm) sont des annexes,
        // pas des sources à charger seules.
        let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if name.ends_with("-wal") || name.ends_with("-shm") {
            continue;
        }
        let evidence = f
            .strip_prefix(&tmp)
            .ok()
            .map(|p| format!("E01: {}", p.display()));
        if let Ok(a) = crate::load_artifacts(&f.to_string_lossy(), evidence) {
            arts.extend(a);
        }
    }
    Ok(arts)
}

#[cfg(test)]
mod tests {
    use super::{extract_browser_files_with, is_tor_dir, safe_name, si_modified};

    #[test]
    fn date_ntfs_lue_dans_standard_information() {
        let mut rec = vec![0u8; 1024];
        rec[..4].copy_from_slice(b"FILE");
        rec[0x14] = 0x38; // premier attribut
        let a = &mut rec[0x38..];
        a[0] = 0x10; // $STANDARD_INFORMATION, résident
        a[4] = 0x60; // longueur
        a[0x10] = 0x48; // longueur du contenu
        a[0x14] = 0x18; // début du contenu
        let ft = |s: u64| ((s + 11_644_473_600) * 10_000_000 + 5_000_000).to_le_bytes();
        a[0x18..0x20].copy_from_slice(&ft(1_500_000_000)); // création
        a[0x20..0x28].copy_from_slice(&ft(1_600_000_000)); // modification
        a[0x60..0x64].copy_from_slice(&[0xFF; 4]); // fin des attributs
        assert_eq!(si_modified(&rec), Some(1_600_000_000_500));
    }

    #[test]
    fn progression_signale_ouverture_meme_en_erreur() {
        let tmp = tempfile::tempdir().unwrap();
        let img = tmp.path().join("x.E01");
        std::fs::write(&img, b"pas une image").unwrap();
        let msgs = std::cell::RefCell::new(Vec::<String>::new());
        let r = extract_browser_files_with(img.to_str().unwrap(), tmp.path(), &|m| msgs.borrow_mut().push(m.to_string()));
        assert!(r.is_err());
        assert_eq!(msgs.borrow().first().map(String::as_str), Some("Ouverture de l'image…"));
    }

    /// Volume lisible mais sans aucun profil (disque de données) : l'utilisateur doit
    /// le savoir, pas voir un chargement qui ne produit rien sans un mot.
    #[test]
    fn image_sans_profil_le_dit() {
        let tmp = tempfile::tempdir().unwrap();
        // FAT12 vide : 512 o/secteur, 1 secteur/cluster, 1 FAT, 16 entrées racine, 40 secteurs.
        let mut img = vec![0u8; 512 * 40];
        let b = &mut img[..512];
        b[0] = 0xEB;
        b[3..11].copy_from_slice(b"MSDOS5.0");
        b[11..13].copy_from_slice(&512u16.to_le_bytes());
        b[13] = 1;
        b[14..16].copy_from_slice(&1u16.to_le_bytes());
        b[16] = 1;
        b[17..19].copy_from_slice(&16u16.to_le_bytes());
        b[19..21].copy_from_slice(&40u16.to_le_bytes());
        b[22..24].copy_from_slice(&1u16.to_le_bytes());
        b[510] = 0x55;
        b[511] = 0xAA;
        let p = tmp.path().join("donnees.img");
        std::fs::write(&p, &img).unwrap();
        let out = tmp.path().join("out");
        std::fs::create_dir_all(&out).unwrap();
        let e = extract_browser_files_with(p.to_str().unwrap(), &out, &|_| {}).unwrap_err();
        assert!(e.contains("FAT") && e.contains("aucun profil"), "{e}");
    }

    /// MBR : BitLocker, système inconnu, NTFS abîmé, partition vide. Aucun ne doit passer sous silence.
    #[test]
    fn volumes_non_lus_signales() {
        let tmp = tempfile::tempdir().unwrap();
        let mut img = vec![0u8; 512 * 1024];
        img[510] = 0x55;
        img[511] = 0xAA;
        for (i, (ty, start)) in [(7u8, 8u32), (0x83, 208), (7, 408), (7, 608)].into_iter().enumerate() {
            let e = 446 + i * 16;
            img[e + 4] = ty;
            img[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
            img[e + 12..e + 16].copy_from_slice(&200u32.to_le_bytes());
        }
        img[8 * 512 + 3..8 * 512 + 11].copy_from_slice(b"-FVE-FS-");
        img[208 * 512..208 * 512 + 6].copy_from_slice(b"LUKS\xba\xbe");
        img[408 * 512 + 3..408 * 512 + 11].copy_from_slice(b"NTFS    ");
        let p = tmp.path().join("disque.img");
        std::fs::write(&p, &img).unwrap();
        let l = super::image_limits(p.to_str().unwrap());
        assert_eq!(l.len(), 3, "{l:?}");
        assert!(l.iter().any(|x| x.contains("BitLocker") && x.contains("4096")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("non reconnu") && x.contains("106496")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("NTFS") && x.contains("208896")), "{l:?}");
        // Rien d'extrait : le message d'échec le dit aussi.
        let e = extract_browser_files_with(p.to_str().unwrap(), tmp.path(), &|_| {}).unwrap_err();
        assert!(e.contains("BitLocker"), "{e}");
    }

    #[test]
    fn keep_ntfs_name_garde_la_corbeille() {
        assert!(!super::keep_ntfs_name("", "$MFT"));
        assert!(super::keep_ntfs_name("", "$Recycle.Bin"));
        assert!(super::keep_ntfs_name("$Recycle.Bin/S-1-5", "$R1.txt"));
    }

    #[test]
    fn is_tor_dir_variantes() {
        for n in ["Tor Browser", "tor browser (2)", "Tor-Browser_fr", "TorBrowser"] {
            assert!(is_tor_dir(n), "{n}");
        }
        for n in ["Torrent", "Tor", "Browser", "Mozilla"] {
            assert!(!is_tor_dir(n), "{n}");
        }
    }

    #[test]
    fn safe_name_neutralise_la_traversee() {
        assert_eq!(safe_name("Default").as_deref(), Some("Default"));
        assert_eq!(safe_name("..\\..\\evil").as_deref(), Some(".._.._evil"));
        assert_eq!(safe_name("a/b:c").as_deref(), Some("a_b_c"));
        assert_eq!(safe_name(".."), None);
        assert_eq!(safe_name(". . "), None);
        assert_eq!(safe_name(""), None);
    }

    /// Contrôle manuel sur une vraie image : `NF_IMAGE=chemin cargo test vss_image -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn vss_image() {
        use super::*;
        let path = std::env::var("NF_IMAGE").expect("NF_IMAGE");
        let img = Image::open(Path::new(&path)).unwrap();
        for (base, len) in partitions_where(&img, is_ntfs) {
            let len = if len == 0 { u64::MAX / 2 } else { len };
            let snaps = ntfs_snapshots(&img, base, len);
            println!("NTFS @ {base:#x} : {} cliché(s)", snaps.len());
            for (dir, label, fs) in &snaps {
                let users: Vec<String> = list_dir(fs, "Users").into_iter().map(|(n, _)| n).collect();
                let hive = ntfs_read(fs, "Windows/System32/config/SOFTWARE", None, 64 << 20).map(|d| d.len());
                println!("  {dir} | {label} | Users = {users:?} | SOFTWARE = {hive:?} octets");
            }
            if let Ok(fs) = open_ntfs(&img, base, len) {
                let pf = list_dir(&fs, "Windows/Prefetch");
                let users: Vec<String> = list_dir(&fs, "Users").into_iter().map(|(n, _)| n).collect();
                println!("  volume actuel : {} entrées dans Prefetch, Users = {users:?}", pf.len());
            }
        }
    }
}
