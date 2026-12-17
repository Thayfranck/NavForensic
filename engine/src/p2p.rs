//! Logiciels de partage pair-à-pair (P2P) : eMule / aMule, Shareaza, clients
//! BitTorrent (qBittorrent, µTorrent, BitTorrent, Transmission, Vuze, Deluge),
//! FrostWire / LimeWire (Gnutella) et fichiers .torrent.
//!
//! Chaque fichier reconnu devient un artefact ordinaire dont le « navigateur »
//! est le nom du logiciel : exports, recherche globale et base SQLite le
//! reprennent sans traitement particulier ; l'interface les range dans un bloc
//! « P2P » distinct des navigateurs.
//!
//! Version et date d'installation : ressource de version de l'exécutable
//! principal et date de modification du désinstalleur (écrit à l'installation),
//! à défaut `AppVersion` (eMule), journal (qBittorrent) ou `born_on` (µTorrent).

use crate::deepscan::VolumeFs;
use crate::model::{Artifact, Category, Cell, Row};
use crate::registry::{Key, Val};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

/// Logiciels reconnus : signatures de chemin (minuscules) → nom affiché.
/// Les plus spécifiques d'abord (« qbittorrent » avant « bittorrent »,
/// « shareaza » avant « emule » : Shareaza range des `.emulecollection`).
pub const SOFTWARE: &[(&[&str], &str)] = &[
    (&["qbittorrent"], "qBittorrent"),
    (&["utorrent"], "µTorrent"),
    (&["shareaza"], "Shareaza"),
    (&["amule"], "aMule"),
    (&["emule"], "eMule"),
    (&["transmission"], "Transmission"),
    (&["deluge"], "Deluge"),
    (&["azureus", "vuze"], "Vuze"),
    (&["frostwire"], "FrostWire"),
    (&["limewire"], "LimeWire"),
    (&["bittorrent"], "BitTorrent"),
];
/// « Logiciel » des .torrent trouvés hors d'un dossier de client (Téléchargements…).
pub const TORRENT_FILES: &str = "Fichiers .torrent";

pub const CAT_INSTALL: &str = "Installation";
pub const INSTALL_COLUMNS: &[&str] = &["Logiciel", "Version", "Date d'installation", "Source", "Emplacement"];

/// Exécutables principaux (version) et désinstalleurs (date d'installation).
const EXES: &[&str] = &[
    "emule.exe", "amule.exe", "shareaza.exe", "qbittorrent.exe", "utorrent.exe", "bittorrent.exe",
    "transmission-qt.exe", "transmission-daemon.exe", "deluge.exe", "azureus.exe", "vuze.exe",
    "frostwire.exe", "limewire.exe",
];
const UNINSTALLERS: &[&str] = &["uninstall.exe", "uninst.exe", "unins000.exe", "uninstaller.exe"];

/// Vrai si `name` est un logiciel P2P (artefact à ranger dans le bloc P2P).
pub fn is_p2p(name: &str) -> bool {
    name == TORRENT_FILES || SOFTWARE.iter().any(|(_, n)| *n == name)
}

/// Logiciel d'après le chemin (minuscules, « / ») ; `TORRENT_FILES` sinon.
pub fn software_of(lp: &str) -> &'static str {
    SOFTWARE.iter().find(|(sigs, _)| sigs.iter().any(|s| lp.contains(s))).map_or(TORRENT_FILES, |(_, n)| n)
}

fn norm_path(p: &str) -> String {
    p.replace('\\', "/").to_lowercase()
}

/// Nature d'un fichier P2P d'après son seul chemin (minuscules, « / »).
fn kind_of(lp: &str) -> Option<&'static str> {
    let name = lp.rsplit('/').next().unwrap_or(lp);
    let soft = software_of(lp);
    let emule = soft == "eMule" || soft == "aMule";
    let utor = soft == "µTorrent" || soft == "BitTorrent";
    Some(match name {
        "known.met" => "p2p_emule_known",
        "storedsearches.met" => "p2p_emule_searches",
        "server.met" => "p2p_emule_servers",
        "clients.met" => "p2p_emule_clients",
        "emfriends.met" => "p2p_emule_friends",
        "ac_searchstrings.dat" => "p2p_emule_acsearch",
        "shareddir.dat" | "sharedfiles.dat" => "p2p_emule_shared",
        "downloads.txt" if emule => "p2p_emule_downloads",
        "preferences.ini" | "amule.conf" if emule => "p2p_emule_prefs",
        "preferences.dat" if emule => "p2p_emule_userhash",
        "statistics.ini" if emule => "p2p_ini",
        "library1.dat" | "library2.dat" => "p2p_shareaza_library",
        "searches.dat" if soft == "Shareaza" => "p2p_shareaza_searches",
        "profile.xml" if soft == "Shareaza" => "p2p_shareaza_profile",
        "resume.dat" if utor => "p2p_bt_resumedat",
        "rss.dat" if utor => "p2p_bt_rss",
        "torrents.fastresume" if soft == "Deluge" => "p2p_deluge_resume",
        "downloads.config" if soft == "Vuze" => "p2p_vuze_downloads",
        "settings.dat" if utor => "p2p_bt_settings",
        "dht.dat" if utor => "p2p_bt_dht",
        "qbittorrent.ini" | "qbittorrent-data.ini" | "frostwire.props" | "limewire.props" => "p2p_ini",
        "qbittorrent.log" => "p2p_qbt_log",
        n if n.ends_with(".part.met") => "p2p_emule_partmet",
        n if n.ends_with(".emulecollection") => "p2p_emule_collection",
        n if n.ends_with(".torrent") => "p2p_torrent",
        n if n.ends_with(".fastresume") => "p2p_bt_resume",
        n if n.ends_with(".resume") && soft == "Transmission" => "p2p_bt_resume",
        n if n.ends_with(".sd") && soft == "Shareaza" => "p2p_shareaza_sd",
        n if EXES.contains(&n) && soft != TORRENT_FILES => "p2p_exe",
        // Ruches du registre (contrôle de la signature regf dans `detect`).
        "ntuser.dat" | "software" | "system" => "p2p_reg",
        _ => return None,
    })
}

/// Fichiers à copier depuis une image : artefacts P2P et désinstalleurs.
pub fn wanted(path: &str) -> bool {
    let lp = norm_path(path);
    let name = lp.rsplit('/').next().unwrap_or(&lp);
    kind_of(&lp).is_some() || (UNINSTALLERS.contains(&name) && software_of(&lp) != TORRENT_FILES)
}

/// Reconnaissance d'un fichier P2P (nom, puis contrôle léger du contenu).
pub fn detect(path: &Path) -> Option<&'static str> {
    let kind = kind_of(&norm_path(&path.to_string_lossy()))?;
    let head = |n: usize| -> Vec<u8> {
        use std::io::Read;
        let mut b = vec![0u8; n];
        let got = std::fs::File::open(path).and_then(|mut f| f.read(&mut b)).unwrap_or(0);
        b.truncate(got);
        b
    };
    let ok = match kind {
        "p2p_torrent" | "p2p_bt_resume" | "p2p_bt_resumedat" | "p2p_bt_settings" | "p2p_bt_dht" | "p2p_bt_rss" | "p2p_deluge_resume"
        | "p2p_vuze_downloads" => head(1) == b"d",
        "p2p_emule_prefs" => String::from_utf8_lossy(&head(4096)).contains("[eMule]"),
        "p2p_shareaza_profile" => String::from_utf8_lossy(&head(4096)).contains("gProfile"),
        "p2p_shareaza_sd" => head(3) == b"SDL",
        "p2p_reg" => head(4) == b"regf",
        _ => !head(1).is_empty(),
    };
    ok.then_some(kind)
}

/// Libellé de la nature (colonne « nature » des sources).
pub fn label(kind: &str, path: &Path) -> String {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
    match kind {
        "p2p_exe" => format!("{name} (installation)"),
        _ => name.to_string(),
    }
}

/// Charge un fichier P2P en artefact.
pub fn load(kind: &str, path_str: &str, evidence: String, sha256: String) -> R<Artifact> {
    let path = Path::new(path_str);
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let soft = software_of(&norm_path(path_str));
    let cats = match kind {
        "p2p_exe" => exe_install(path, &data, soft),
        "p2p_emule_prefs" => emule_prefs(path, &data, soft),
        "p2p_emule_userhash" => emule_userhash(&data),
        "p2p_emule_known" => emule_known(&data)?,
        "p2p_emule_partmet" => emule_partmet(path, &data)?,
        "p2p_emule_searches" => emule_stored_searches(&data)?,
        "p2p_emule_servers" => emule_servers(&data)?,
        "p2p_emule_clients" => emule_clients(&data)?,
        "p2p_emule_friends" => emule_friends(&data)?,
        "p2p_emule_collection" => emule_collection(path, &data)?,
        "p2p_emule_acsearch" => lines_cat("Recherches saisies", "Terme", &data),
        "p2p_emule_shared" => lines_cat("Dossiers et fichiers partages", "Chemin", &data),
        "p2p_emule_downloads" => emule_downloads(&data),
        "p2p_ini" => ini_cat(path, &data),
        "p2p_shareaza_library" => shareaza_library(&data)?,
        "p2p_shareaza_searches" => shareaza_searches(&data)?,
        "p2p_shareaza_profile" => shareaza_profile(&data),
        "p2p_shareaza_sd" => shareaza_sd(path, &data)?,
        "p2p_torrent" => torrent_file(&data)?,
        "p2p_bt_resume" => {
            let mut r = resume_row(&bdecode_all(&data)?, false);
            // qBittorrent : nom absent du .fastresume, présent dans le .torrent voisin.
            if matches!(r.get("Nom"), None | Some(Cell::Null)) {
                let t = std::fs::read(path.with_extension("torrent")).ok().and_then(|t| torrent_file(&t).ok());
                if let Some(n) = t.as_ref().and_then(|c| c[0].rows[0].get("Nom")) {
                    r.set("Nom", n.clone());
                }
            }
            vec![Category::new(CAT_RESUME, RESUME_COLUMNS, vec![r])]
        }
        "p2p_bt_resumedat" => utorrent_resume(&data)?,
        "p2p_bt_rss" => utorrent_rss(&data)?,
        "p2p_deluge_resume" => deluge_resume(&data)?,
        "p2p_vuze_downloads" => vuze_downloads(&data)?,
        "p2p_bt_settings" => utorrent_settings(&data, soft)?,
        "p2p_bt_dht" => bt_dht(&data)?,
        "p2p_qbt_log" => qbt_log(&data, soft),
        _ => vec![],
    };
    let categories: Vec<Category> = cats.into_iter().filter(|c| !c.rows.is_empty()).collect();
    let notes = if categories.is_empty() { vec!["Aucune donnee exploitable trouvee.".to_string()] } else { vec![] };
    Ok(Artifact {
        evidence,
        path: path_str.to_string(),
        sha256,
        browser: soft.to_string(),
        kind: label(kind, path),
        categories,
        notes,
    })
}

// --- Outils de lecture ----------------------------------------------------------

/// Lecteur binaire petit-boutiste borné (erreur propre en fin de données).
struct Rd<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Rd<'a> {
    fn new(b: &'a [u8]) -> Self {
        Rd { b, p: 0 }
    }
    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        let end = self.p.checked_add(n).filter(|&e| e <= self.b.len()).ok_or("Fin de fichier inattendue")?;
        let s = &self.b[self.p..end];
        self.p = end;
        Ok(s)
    }
    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn left(&self) -> usize {
        self.b.len() - self.p
    }
}

/// UTF-8 (BOM retiré) sinon Latin-1.
fn text(b: &[u8]) -> String {
    let b = b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => b.iter().map(|&c| c as char).collect(),
    }
}

/// Texte d'un fichier : UTF-16LE si BOM FF FE, sinon UTF-8 / Latin-1.
fn file_text(b: &[u8]) -> String {
    match b.strip_prefix(b"\xFF\xFE") {
        Some(w) => String::from_utf16_lossy(&w.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        None => text(b),
    }
}

fn hex_up(b: &[u8]) -> String {
    hex::encode_upper(b)
}

/// Hash vide (tout à zéro) → chaîne vide.
fn hash_str(b: &[u8]) -> String {
    if b.iter().all(|&c| c == 0) { String::new() } else { hex_up(b) }
}

fn base32(b: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
    let (mut out, mut buf, mut bits) = (String::new(), 0u32, 0);
    for &c in b {
        buf = (buf << 8) | c as u32;
        bits += 8;
        while bits >= 5 {
            out.push(A[((buf >> (bits - 5)) & 31) as usize] as char);
            bits -= 5;
        }
    }
    if bits > 0 {
        out.push(A[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn ipv4(b: &[u8]) -> String {
    format!("{}.{}.{}.{}", b[0], b[1], b[2], b[3])
}

/// Secondes Unix → ms (0 = absent).
fn secs(v: u64) -> Cell {
    crate::time::from_unix_s(i64::try_from(v).unwrap_or(i64::MAX)).map_or(Cell::Null, Cell::Time)
}

/// FILETIME Windows → ms Unix (0 = absent).
fn filetime(v: u64) -> Cell {
    crate::time::from_filetime(i64::try_from(v).unwrap_or(0)).map_or(Cell::Null, Cell::Time)
}

fn row(cols: &[&str], vals: Vec<Cell>) -> Row {
    let mut r = Row::new();
    for (c, v) in cols.iter().zip(vals) {
        r.set(*c, v);
    }
    r
}

fn kv_rows(pairs: Vec<(String, String)>) -> Vec<Row> {
    pairs.into_iter().map(|(k, v)| row(&["Parametre", "Valeur"], vec![Cell::text(k), Cell::text(v)])).collect()
}

fn install_cat(soft: &str, version: Option<String>, date: Cell, source: &str, place: &str) -> Category {
    Category::new(CAT_INSTALL, INSTALL_COLUMNS, vec![row(INSTALL_COLUMNS, vec![
        Cell::text(soft), Cell::opt_text(version), date, Cell::text(source), Cell::text(place),
    ])])
}

// --- Installation : exécutable principal ----------------------------------------------

/// Version d'un exécutable PE : chaîne « ProductVersion » / « FileVersion » de la
/// ressource de version, sinon VS_FIXEDFILEINFO.
pub fn pe_version(data: &[u8]) -> Option<String> {
    let wide = |s: &str| s.encode_utf16().flat_map(|u| u.to_le_bytes()).collect::<Vec<u8>>();
    for key in ["ProductVersion", "FileVersion"] {
        let k = [wide(key), vec![0, 0]].concat();
        let Some(i) = data.windows(k.len()).position(|w| w == k.as_slice()) else { continue };
        let mut p = i + k.len();
        while p + 1 < data.len() && data[p] == 0 && data[p + 1] == 0 && p % 4 != 0 {
            p += 2;
        }
        let units: Vec<u16> = data[p..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).take(64).collect();
        let v = String::from_utf16_lossy(&units).trim().trim_start_matches(['v', 'V']).replace(", ", ".");
        if !v.is_empty() && v.chars().any(|c| c.is_ascii_digit()) {
            return Some(v);
        }
    }
    let sig = 0xFEEF04BDu32.to_le_bytes();
    let i = data.windows(4).position(|w| w == sig)?;
    let f = data.get(i + 8..i + 16)?;
    let (ms, ls) = (u32::from_le_bytes(f[0..4].try_into().ok()?), u32::from_le_bytes(f[4..8].try_into().ok()?));
    Some(format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff))
}

/// Date de modification (ms Unix) ; None si inconnue (cf. `set_mtime`).
pub fn mtime_ms(p: &Path) -> Option<i64> {
    let t = std::fs::metadata(p).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64).filter(|&ms| ms > 0)
}

pub(crate) fn exe_install(path: &Path, data: &[u8], soft: &str) -> Vec<Category> {
    let dir = path.parent().unwrap_or(Path::new("."));
    let exe = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
    // Désinstalleur écrit à l'installation : sa date de modification la date.
    let uninst = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).chain(
        std::fs::read_dir(dir.join("Uninstall")).into_iter().flatten().flatten().map(|e| e.path()),
    ).find(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
        let n = n.to_lowercase();
        // « Uninstall <Nom>.exe » : désinstalleur des applications Electron (electron-builder).
        UNINSTALLERS.contains(&n.as_str()) || (n.starts_with("uninstall ") && n.ends_with(".exe"))
    }));
    let (date, src) = match uninst.as_ref().and_then(|u| mtime_ms(u).map(|t| (u, t))) {
        Some((u, t)) => (Cell::Time(t), format!("{exe} (ressource de version) ; {} (date de modification = installation)", u.file_name().unwrap().to_string_lossy())),
        None => (Cell::Null, format!("{exe} (ressource de version) ; aucun desinstalleur pour dater l'installation")),
    };
    // Emplacement d'origine (dans l'image) plutôt que le dossier temporaire d'extraction.
    let full = dir.to_string_lossy().replace('\\', "/");
    let low = full.to_lowercase();
    let place = match low.find("/program files").or_else(|| low.find("/users/")) {
        Some(i) if dir.starts_with(std::env::temp_dir()) => full[i + 1..].to_string(),
        _ => dir.to_string_lossy().to_string(),
    };
    vec![install_cat(soft, pe_version(data), date, &src, &place)]
}

// --- eMule / aMule --------------------------------------------------------------------

enum TagVal {
    Int(u64),
    Str(String),
    Bytes(Vec<u8>),
}

struct Tag {
    id: u8,
    name: Vec<u8>,
    val: TagVal,
}

/// Tag eMule (ancien format : nom u16 + octets ; nouveau : type|0x80 + id 1 octet).
fn read_tag(r: &mut Rd) -> R<Tag> {
    let t = r.u8()?;
    let (ty, name) = if t & 0x80 != 0 {
        (t & 0x7f, vec![r.u8()?])
    } else {
        let n = r.u16()? as usize;
        (t, r.take(n)?.to_vec())
    };
    let id = if name.len() == 1 { name[0] } else { 0 };
    let val = match ty {
        0x01 => TagVal::Bytes(r.take(16)?.to_vec()),
        0x02 => {
            let n = r.u16()? as usize;
            TagVal::Str(text(r.take(n)?))
        }
        0x03 => TagVal::Int(r.u32()? as u64),
        0x04 => TagVal::Bytes(r.take(4)?.to_vec()),
        0x05 | 0x09 => TagVal::Int(r.u8()? as u64),
        0x06 => {
            let n = r.u16()? as usize;
            TagVal::Bytes(r.take(n.div_ceil(8))?.to_vec())
        }
        0x07 => {
            let n = r.u32()? as usize;
            TagVal::Bytes(r.take(n)?.to_vec())
        }
        0x08 => TagVal::Int(r.u16()? as u64),
        0x0A => {
            let n = r.u8()? as usize;
            TagVal::Bytes(r.take(n)?.to_vec())
        }
        0x0B => TagVal::Int(r.u64()?),
        0x11..=0x20 => TagVal::Str(text(r.take((ty - 0x10) as usize)?)),
        _ => return Err(format!("Tag eMule de type inconnu 0x{ty:02x}")),
    };
    Ok(Tag { id, name, val })
}

fn read_tags(r: &mut Rd) -> R<Vec<Tag>> {
    let n = r.u32()?;
    (0..n).map(|_| read_tag(r)).collect()
}

fn tag_int(tags: &[Tag], id: u8) -> Option<u64> {
    tags.iter().find_map(|t| match (&t.val, t.id == id) {
        (TagVal::Int(v), true) => Some(*v),
        _ => None,
    })
}

fn tag_str(tags: &[Tag], id: u8) -> String {
    tags.iter().find_map(|t| match (&t.val, t.id == id) {
        (TagVal::Str(s), true) => Some(s.clone()),
        _ => None,
    }).unwrap_or_default()
}

fn tag_named(tags: &[Tag], name: &str) -> Option<u64> {
    tags.iter().find_map(|t| match &t.val {
        TagVal::Int(v) if t.name == name.as_bytes() => Some(*v),
        _ => None,
    })
}

/// Taille : FT_FILESIZE (0x02) + FT_FILESIZE_HI (0x3A).
fn tag_size(tags: &[Tag]) -> Option<u64> {
    tag_int(tags, 0x02).map(|lo| lo + (tag_int(tags, 0x3A).unwrap_or(0) << 32))
}

fn ed2k_link(name: &str, size: Option<u64>, hash: &str) -> String {
    if name.is_empty() || hash.is_empty() {
        return String::new();
    }
    let n = name.replace('%', "%25").replace('|', "%7C").replace(' ', "%20");
    format!("ed2k://|file|{n}|{}|{hash}|/", size.unwrap_or(0))
}

const KNOWN_COLUMNS: &[&str] = &[
    "Nom", "Taille", "Hash ED2K", "Date du fichier", "Dernier partage", "Demandes", "Envois acceptes",
    "Octets envoyes", "Lien ed2k",
];

/// known.met : fichiers téléchargés ou partagés, même supprimés depuis.
fn emule_known(d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    let hdr = r.u8()?;
    if hdr != 0x0E && hdr != 0x0F {
        return Err("known.met : en-tete inattendu".into());
    }
    let n = r.u32()?;
    let mut rows = Vec::new();
    for _ in 0..n {
        let date = r.u32()?;
        let hash = hex_up(r.take(16)?);
        let parts = r.u16()? as usize;
        r.take(parts * 16)?;
        let tags = read_tags(&mut r)?;
        let name = tag_str(&tags, 0x01);
        let size = tag_size(&tags);
        let sent = tag_int(&tags, 0x50).map(|lo| lo + (tag_int(&tags, 0x54).unwrap_or(0) << 32));
        rows.push(row(KNOWN_COLUMNS, vec![
            Cell::text(name.clone()),
            Cell::opt_int(size.map(|s| s as i64)),
            Cell::text(hash.clone()),
            secs(date as u64),
            secs(tag_int(&tags, 0x34).unwrap_or(0)),
            Cell::opt_int(tag_int(&tags, 0x51).map(|v| v as i64)),
            Cell::opt_int(tag_int(&tags, 0x52).map(|v| v as i64)),
            Cell::opt_int(sent.map(|v| v as i64)),
            Cell::text(ed2k_link(&name, size, &hash)),
        ]));
    }
    Ok(vec![Category::new("Fichiers connus (telecharges / partages)", KNOWN_COLUMNS, rows)])
}

const PART_COLUMNS: &[&str] = &["Nom", "Taille", "Hash ED2K", "Fichier .part", "Date", "Octets manquants", "Duree active (s)", "Lien ed2k"];

/// *.part.met : téléchargement eMule en cours.
fn emule_partmet(path: &Path, d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    let hdr = r.u8()?;
    if !matches!(hdr, 0xE0 | 0xE2) {
        return Err(".part.met : version non prise en charge".into());
    }
    let date = r.u32()?;
    let hash = hex_up(r.take(16)?);
    let parts = r.u16()? as usize;
    r.take(parts * 16)?;
    let tags = read_tags(&mut r)?;
    let name = tag_str(&tags, 0x01);
    let size = tag_size(&tags);
    // Trous : tags nommés « \x09<n> » (début) et « \x0A<n> » (fin).
    let mut gaps: std::collections::BTreeMap<Vec<u8>, (u64, u64)> = Default::default();
    for t in &tags {
        if let (TagVal::Int(v), [k, rest @ ..]) = (&t.val, t.name.as_slice()) {
            match k {
                0x09 => gaps.entry(rest.to_vec()).or_default().0 = *v,
                0x0A => gaps.entry(rest.to_vec()).or_default().1 = *v,
                _ => {}
            }
        }
    }
    let missing: u64 = gaps.values().map(|(s, e)| e.saturating_sub(*s)).sum();
    let part = tag_str(&tags, 0x12);
    let part = if part.is_empty() { path.file_name().unwrap().to_string_lossy().trim_end_matches(".met").to_string() } else { part };
    Ok(vec![Category::new("Fichiers en cours de telechargement (.part.met)", PART_COLUMNS, vec![row(PART_COLUMNS, vec![
        Cell::text(name.clone()),
        Cell::opt_int(size.map(|s| s as i64)),
        Cell::text(hash.clone()),
        Cell::text(part),
        secs(date as u64),
        Cell::Int(missing as i64),
        Cell::opt_int(tag_int(&tags, 0x23).map(|v| v as i64)),
        Cell::text(ed2k_link(&name, size, &hash)),
    ])])])
}

const RESULT_COLUMNS: &[&str] = &["Recherche", "Nom", "Taille", "Hash ED2K", "Sources", "Sources completes", "Client", "Lien ed2k"];

/// StoredSearches.met : recherches eMule conservées et leurs résultats.
fn emule_stored_searches(d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    r.u8()?; // en-tête 0x0F
    r.u8()?; // version
    let n = r.u16()?;
    let mut searches = Vec::new();
    let mut rows = Vec::new();
    for _ in 0..n {
        r.u32()?; // identifiant
        r.u8()?; // type
        r.u8()?; // fichiers d'un client
        let s16 = |r: &mut Rd| -> R<String> {
            let l = r.u16()? as usize;
            Ok(text(r.take(l)?))
        };
        let title = s16(&mut r)?;
        let expr = s16(&mut r)?;
        let ftype = s16(&mut r)?;
        let term = if expr.is_empty() { title } else { expr };
        let count = r.u32()?;
        searches.push(row(&["Terme", "Type de fichier", "Resultats"], vec![Cell::text(term.clone()), Cell::text(ftype), Cell::Int(count as i64)]));
        for _ in 0..count {
            let hash = hex_up(r.take(16)?);
            let ip = r.take(4)?.to_vec();
            let port = r.u16()?;
            let tags = read_tags(&mut r)?;
            let name = tag_str(&tags, 0x01);
            let size = tag_size(&tags);
            // ID haut (> 0x00FFFFFF) = adresse IP joignable.
            let id = u32::from_le_bytes(ip.clone().try_into().unwrap());
            let client = if id > 0x00FF_FFFF { format!("{}:{port}", ipv4(&ip)) } else if id > 0 { format!("ID {id}") } else { String::new() };
            rows.push(row(RESULT_COLUMNS, vec![
                Cell::text(term.clone()),
                Cell::text(name.clone()),
                Cell::opt_int(size.map(|s| s as i64)),
                Cell::text(hash.clone()),
                Cell::opt_int(tag_int(&tags, 0x15).map(|v| v as i64)),
                Cell::opt_int(tag_int(&tags, 0x30).map(|v| v as i64)),
                Cell::text(client),
                Cell::text(ed2k_link(&name, size, &hash)),
            ]));
        }
    }
    Ok(vec![
        Category::new("Recherches conservees", &["Terme", "Type de fichier", "Resultats"], searches),
        Category::new("Resultats de recherche", RESULT_COLUMNS, rows),
    ])
}

const SERVER_COLUMNS: &[&str] = &["Nom", "IP", "Port", "Description", "Utilisateurs", "Fichiers", "Dernier contact", "Version"];

fn emule_servers(d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    r.u8()?;
    let n = r.u32()?;
    let mut rows = Vec::new();
    for _ in 0..n {
        let ip = ipv4(r.take(4)?);
        let port = r.u16()?;
        let tags = read_tags(&mut r)?;
        rows.push(row(SERVER_COLUMNS, vec![
            Cell::text(tag_str(&tags, 0x01)),
            Cell::text(ip),
            Cell::Int(port as i64),
            Cell::text(tag_str(&tags, 0x0B)),
            Cell::opt_int(tag_named(&tags, "users").map(|v| v as i64)),
            Cell::opt_int(tag_named(&tags, "files").map(|v| v as i64)),
            secs(tag_int(&tags, 0x90).unwrap_or(0)),
            Cell::text(tag_str(&tags, 0x91)),
        ]));
    }
    Ok(vec![Category::new("Serveurs eD2K", SERVER_COLUMNS, rows)])
}

const CLIENT_COLUMNS: &[&str] = &["Hash client", "Octets envoyes a ce client", "Octets recus de ce client", "Derniere rencontre"];

/// clients.met : crédits des pairs avec qui des données ont été échangées.
fn emule_clients(d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    let ver = r.u8()?;
    let n = r.u32()?;
    let mut rows = Vec::new();
    for _ in 0..n {
        let hash = hex_up(r.take(16)?);
        let (up, down, seen, uphi, downhi) = (r.u32()?, r.u32()?, r.u32()?, r.u32()?, r.u32()?);
        r.u16()?;
        if ver >= 0x12 {
            r.u8()?;
            r.take(80)?;
        }
        rows.push(row(CLIENT_COLUMNS, vec![
            Cell::text(hash),
            Cell::Int(((uphi as u64) << 32 | up as u64) as i64),
            Cell::Int(((downhi as u64) << 32 | down as u64) as i64),
            secs(seen as u64),
        ]));
    }
    Ok(vec![Category::new("Pairs connus (clients.met)", CLIENT_COLUMNS, rows)])
}

const FRIEND_COLUMNS: &[&str] = &["Nom", "Hash utilisateur", "IP", "Port", "Derniere rencontre", "Dernier chat"];

fn emule_friends(d: &[u8]) -> R<Vec<Category>> {
    let mut r = Rd::new(d);
    r.u8()?;
    let n = r.u32()?;
    let mut rows = Vec::new();
    for _ in 0..n {
        let hash = hash_str(r.take(16)?);
        let ip = ipv4(r.take(4)?);
        let port = r.u16()?;
        let (seen, chat) = (r.u32()?, r.u32()?);
        let tags = read_tags(&mut r)?;
        rows.push(row(FRIEND_COLUMNS, vec![
            Cell::text(tag_str(&tags, 0x01)), Cell::text(hash), Cell::text(ip), Cell::Int(port as i64), secs(seen as u64), secs(chat as u64),
        ]));
    }
    Ok(vec![Category::new("Amis", FRIEND_COLUMNS, rows)])
}

const COLL_COLUMNS: &[&str] = &["Collection", "Nom", "Taille", "Hash ED2K", "Lien ed2k"];

/// .emulecollection : binaire (tags) ou texte (liens ed2k).
fn emule_collection(path: &Path, d: &[u8]) -> R<Vec<Category>> {
    let coll = path.file_name().unwrap().to_string_lossy().to_string();
    let mut rows = Vec::new();
    let mut push = |name: String, size: Option<u64>, hash: String| {
        rows.push(row(COLL_COLUMNS, vec![
            Cell::text(coll.clone()), Cell::text(name.clone()), Cell::opt_int(size.map(|s| s as i64)), Cell::text(hash.clone()), Cell::text(ed2k_link(&name, size, &hash)),
        ]));
    };
    if d.starts_with(b"ed2k://") || file_text(d).trim_start().starts_with("ed2k://") {
        for l in file_text(d).lines() {
            if let Some((name, size, hash)) = parse_ed2k(l.trim()) {
                push(name, size, hash);
            }
        }
    } else {
        let mut r = Rd::new(d);
        r.u32()?; // version
        read_tags(&mut r)?;
        for _ in 0..r.u32()? {
            let tags = read_tags(&mut r)?;
            let hash = tags.iter().find_map(|t| match (&t.val, t.id) {
                (TagVal::Bytes(b), 0x28) if b.len() == 16 => Some(hex_up(b)),
                _ => None,
            }).unwrap_or_default();
            push(tag_str(&tags, 0x01), tag_size(&tags), hash);
        }
    }
    Ok(vec![Category::new("Collections", COLL_COLUMNS, rows)])
}

/// `ed2k://|file|nom|taille|hash|/` → (nom décodé, taille, hash).
fn parse_ed2k(l: &str) -> Option<(String, Option<u64>, String)> {
    let i = l.find("ed2k://|file|")?;
    let mut it = l[i + 13..].split('|');
    let name = it.next()?;
    let size = it.next()?.parse().ok();
    let hash = it.next()?.to_uppercase();
    Some((pct_decode(name), size, hash))
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    text(&out)
}

fn lines_cat(name: &str, col: &str, d: &[u8]) -> Vec<Category> {
    let rows = file_text(d)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .enumerate()
        .map(|(i, l)| row(&["Ordre", col], vec![Cell::Int(i as i64 + 1), Cell::text(l)]))
        .collect();
    vec![Category::new(name, &["Ordre", col], rows)]
}

const DLTXT_COLUMNS: &[&str] = &["Fichier .part", "Nom", "Taille", "Hash ED2K", "Lien ed2k", "Liste du"];

/// downloads.txt (et .bak) : liste des téléchargements exportée par eMule.
fn emule_downloads(d: &[u8]) -> Vec<Category> {
    let t = file_text(d);
    let date = t.lines().find_map(|l| l.trim().strip_prefix("Date:")).unwrap_or("").trim().to_string();
    let rows = t
        .lines()
        .filter_map(|l| {
            let (part, link) = l.split_once('\t')?;
            let (name, size, hash) = parse_ed2k(link)?;
            Some(row(DLTXT_COLUMNS, vec![
                Cell::text(part.trim()), Cell::text(name), Cell::opt_int(size.map(|s| s as i64)), Cell::text(hash), Cell::text(link.trim()), Cell::text(date.clone()),
            ]))
        })
        .collect();
    vec![Category::new("Liste des telechargements (downloads.txt)", DLTXT_COLUMNS, rows)]
}

/// INI : paires (section\clé, valeur) ; blobs Qt résumés.
fn ini_pairs(d: &[u8]) -> Vec<(String, String)> {
    let mut sec = String::new();
    let mut out = Vec::new();
    for l in file_text(d).lines() {
        let l = l.trim();
        if l.starts_with('[') && l.ends_with(']') {
            sec = l[1..l.len() - 1].to_string();
        } else if let Some((k, v)) = l.split_once('=') {
            let v = if v.starts_with("@ByteArray(") || v.starts_with("\"@Variant(") || v.starts_with("@Variant(") { "[donnee binaire]" } else { v };
            let k = if sec.is_empty() { k.trim().to_string() } else { format!("{sec}\\{}", k.trim()) };
            out.push((k, v.trim().to_string()));
        }
    }
    out
}

fn ini_cat(path: &Path, d: &[u8]) -> Vec<Category> {
    let stats = path.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().starts_with("statistics"));
    vec![Category::new(if stats { "Statistiques" } else { "Configuration" }, &["Parametre", "Valeur"], kv_rows(ini_pairs(d)))]
}

/// preferences.ini (eMule) / amule.conf : configuration + version, pseudo,
/// dossiers ; première utilisation d'après statistics.ini (statsDateTimeLastReset).
fn emule_prefs(path: &Path, d: &[u8], soft: &str) -> Vec<Category> {
    let pairs = ini_pairs(d);
    let get = |k: &str| pairs.iter().find(|(n, _)| n.rsplit('\\').next().is_some_and(|x| x.eq_ignore_ascii_case(k))).map(|(_, v)| v.clone());
    let stats = std::fs::read(path.with_file_name("statistics.ini")).ok().map(|s| ini_pairs(&s)).unwrap_or_default();
    let first = stats.iter().find(|(k, _)| k.ends_with("statsDateTimeLastReset")).and_then(|(_, v)| v.parse::<u64>().ok());
    let src = if first.is_some() {
        "preferences.ini (AppVersion) ; statistics.ini (statsDateTimeLastReset : premiere utilisation ou remise a zero des statistiques)"
    } else {
        "preferences.ini (AppVersion)"
    };
    let place = [("Pseudo", get("Nick")), ("Dossier Incoming", get("IncomingDir")), ("Dossier Temp", get("TempDir"))]
        .into_iter()
        .filter_map(|(k, v)| v.filter(|v| !v.is_empty()).map(|v| format!("{k} : {v}")))
        .collect::<Vec<_>>()
        .join(" ; ");
    vec![
        install_cat(soft, get("AppVersion"), secs(first.unwrap_or(0)), src, &place),
        Category::new("Configuration", &["Parametre", "Valeur"], kv_rows(pairs)),
    ]
}

/// preferences.dat : hash utilisateur eMule (identifiant du poste sur le réseau).
fn emule_userhash(d: &[u8]) -> Vec<Category> {
    let rows = d.get(1..17).map(|h| kv_rows(vec![("Hash utilisateur eMule".into(), hex_up(h))])).unwrap_or_default();
    vec![Category::new("Configuration", &["Parametre", "Valeur"], rows)]
}

// --- Shareaza (CArchive MFC, d'après ShareazaParser de F. M. Pfeifer) ------------

/// Lecteur CArchive : chaînes CString, compteurs, booléens sur 4 octets.
struct Ar<'a>(Rd<'a>);

impl<'a> Ar<'a> {
    fn len(&mut self) -> R<(usize, bool)> {
        let b = self.0.u8()?;
        if b < 0xff {
            return Ok((b as usize, false));
        }
        let w = self.0.u16()?;
        if w == 0xfffe {
            let (n, _) = self.len()?;
            return Ok((n, true));
        }
        if w == 0xffff {
            return Ok((self.0.u32()? as usize, false));
        }
        Ok((w as usize, false))
    }
    fn string(&mut self) -> R<String> {
        let (n, uni) = self.len()?;
        if uni {
            let b = self.0.take(n * 2)?;
            Ok(String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()))
        } else {
            Ok(self.0.take(n)?.iter().map(|&c| c as char).collect())
        }
    }
    fn count(&mut self) -> R<u32> {
        let n = self.0.u16()?;
        if n == 0xffff { self.0.u32() } else { Ok(n as u32) }
    }
    fn bool(&mut self) -> R<bool> {
        Ok(self.0.u32()? != 0)
    }
    fn i32(&mut self) -> R<i32> {
        Ok(self.0.u32()? as i32)
    }
    /// Hash précédé de son indicateur de validité.
    fn hash(&mut self, n: usize) -> R<Vec<u8>> {
        if self.bool()? { Ok(self.0.take(n)?.to_vec()) } else { Ok(vec![]) }
    }
    fn xml(&mut self) -> R<()> {
        self.string()?;
        self.string()?;
        for _ in 0..self.count()? {
            self.string()?;
            self.string()?;
        }
        for _ in 0..self.count()? {
            self.xml()?;
        }
        Ok(())
    }
}

fn h16(b: &[u8]) -> String {
    if b.is_empty() { String::new() } else { hash_str(b) }
}

fn h32(b: &[u8]) -> String {
    if b.is_empty() || b.iter().all(|&c| c == 0) { String::new() } else { base32(b) }
}

const LIB_COLUMNS: &[&str] = &[
    "Dossier", "Nom", "Taille", "Date du fichier", "Partage", "SHA1", "Tiger", "MD5", "ED2K", "BTH", "Telechargements (hits)",
    "Envois", "Commentaires", "Sources",
];

fn tri(v: u32) -> &'static str {
    match v {
        1 => "Non",
        2 => "Oui",
        _ => "Inconnu",
    }
}

fn lib_file(a: &mut Ar, v: i32, folder: &str, shared: u32) -> R<(u32, Row)> {
    let name = a.string()?;
    let index = a.0.u32()?;
    let size = if v >= 17 { a.0.u64()? } else { a.0.u32()? as u64 };
    let time = a.0.u64()?;
    let mut sh = if v >= 5 { a.0.u32()? } else if a.0.u8()? == 0 { 1 } else { 0 };
    if sh == 0 {
        sh = shared;
    }
    if v >= 21 && a.0.u64()? > 0 {
        a.0.u64()?;
    }
    let sha1 = a.hash(20)?;
    let tiger = if v >= 8 { a.hash(24)? } else { vec![] };
    let (md5, ed2k) = if v >= 11 { (a.hash(16)?, a.hash(16)?) } else { (vec![], vec![]) };
    let bth = if v >= 26 { a.hash(20)? } else { vec![] };
    if v >= 4 {
        a.0.u32()?;
    }
    let uri = a.string()?;
    let mut auto = false;
    if !uri.is_empty() {
        if v < 27 {
            auto = a.bool()?;
            if !auto {
                a.0.u64()?;
            }
        }
        a.xml()?;
    }
    let mut comments = String::new();
    if v >= 13 {
        let rating = a.i32()?;
        comments = a.string()?;
        if v >= 16 {
            a.string()?;
        }
        if v >= 27 {
            a.bool()?;
            a.0.u64()?;
        } else if auto && (rating != 0 || !comments.is_empty()) {
            a.0.u64()?;
        }
    }
    let hits = a.0.u32()?;
    let uploads = a.0.u32()?;
    if v >= 14 {
        a.bool()?;
    }
    if v >= 20 {
        a.bool()?;
    }
    let mut sources = Vec::new();
    if v >= 2 {
        for _ in 0..a.count()? {
            sources.push(a.string()?);
            if v >= 10 { a.0.u64()?; } else { a.0.u32()?; }
        }
    }
    Ok((index, row(LIB_COLUMNS, vec![
        Cell::text(folder), Cell::text(name), Cell::Int(size as i64), filetime(time), Cell::text(tri(sh)),
        Cell::text(h16(&sha1)), Cell::text(h16(&tiger)), Cell::text(h16(&md5)), Cell::text(h16(&ed2k)), Cell::text(h32(&bth)),
        Cell::Int(hits as i64), Cell::Int(uploads as i64), Cell::text(comments), Cell::text(sources.join(" | ")),
    ])))
}

fn lib_folder(a: &mut Ar, v: i32, parent_shared: u32, rows: &mut Vec<(u32, Row)>, depth: u32) -> R<()> {
    if depth > 64 {
        return Err("Library : arborescence trop profonde".into());
    }
    let path = a.string()?;
    let mut sh = if v >= 5 { a.0.u32()? } else if a.0.u8()? == 0 { 1 } else { 0 };
    if sh == 0 {
        sh = parent_shared;
    }
    if v >= 3 {
        a.bool()?;
    }
    for _ in 0..a.count()? {
        lib_folder(a, v, sh, rows, depth + 1)?;
    }
    for _ in 0..a.count()? {
        rows.push(lib_file(a, v, &path, sh)?);
    }
    Ok(())
}

fn album(a: &mut Ar, v: i32, depth: u32) -> R<()> {
    if depth > 64 {
        return Err("Library : albums trop profonds".into());
    }
    a.string()?;
    if a.count()? != 0 {
        a.xml()?;
    }
    if v >= 19 {
        a.hash(20)?;
    }
    if v >= 24 {
        a.hash(16)?;
    }
    a.string()?;
    a.bool()?;
    a.bool()?;
    if v >= 9 {
        a.string()?;
    }
    for _ in 0..a.count()? {
        album(a, v, depth + 1)?;
    }
    for _ in 0..a.count()? {
        a.0.u32()?;
    }
    Ok(())
}

/// Library1.dat / Library2.dat : dossiers et fichiers partagés, fichiers
/// récents, dernier torrent partagé, fichiers « fantômes » (retirés).
fn shareaza_library(d: &[u8]) -> R<Vec<Category>> {
    let mut a = Ar(Rd::new(d));
    let saved = a.0.u64()?;
    let v = a.i32()?;
    if !(1..=200).contains(&v) {
        return Err("Library.dat : version inattendue".into());
    }
    if v >= 29 {
        a.0.u32()?;
    }
    a.0.u32()?;
    if v >= 28 {
        a.0.take(12)?;
    }
    let mut files = Vec::new();
    for _ in 0..a.count()? {
        lib_folder(&mut a, v, 0, &mut files, 0)?;
    }
    if v >= 6 {
        album(&mut a, v, 0)?;
    }
    let mut recent = Vec::new();
    for _ in 0..a.count()? {
        let t = a.0.u64()?;
        recent.push((t, a.0.u32()?));
    }
    let mut info = vec![("Enregistrement de la bibliotheque".to_string(), filetime(saved)), ("Version du format".into(), Cell::Int(v as i64))];
    if v > 22 {
        let p = a.string()?;
        if !p.is_empty() {
            let name = a.string()?;
            let t = a.0.u32()?;
            let h = a.0.take(20)?;
            info.push(("Dernier torrent partage".into(), Cell::text(format!("{name} ({p})"))));
            info.push(("Dernier torrent partage : date".into(), secs(t as u64)));
            info.push(("Dernier torrent partage : BTH".into(), Cell::text(base32(h))));
        }
    }
    let mut ghosts = Vec::new();
    if v >= 18 {
        for _ in 0..a.count()? {
            ghosts.push(lib_file(&mut a, v, "", 0)?.1);
        }
    }
    let name_of = |i: u32| files.iter().find(|(x, _)| *x == i).map(|(_, r)| (r.get("Dossier").cloned(), r.get("Nom").cloned()));
    let rec_rows = recent
        .iter()
        .map(|(t, i)| {
            let (dir, name) = name_of(*i).unwrap_or((None, None));
            row(&["Date", "Dossier", "Nom", "Index"], vec![filetime(*t), dir.unwrap_or(Cell::Null), name.unwrap_or(Cell::Null), Cell::Int(*i as i64)])
        })
        .collect();
    Ok(vec![
        Category::new("Bibliotheque partagee", LIB_COLUMNS, files.into_iter().map(|(_, r)| r).collect()),
        Category::new("Fichiers recents (bibliotheque)", &["Date", "Dossier", "Nom", "Index"], rec_rows),
        Category::new("Fichiers fantomes (retires de la bibliotheque)", LIB_COLUMNS, ghosts),
        Category::new("Informations (bibliotheque)", &["Parametre", "Valeur"], info.into_iter().map(|(k, v)| row(&["Parametre", "Valeur"], vec![Cell::text(k), v])).collect()),
    ])
}

fn guid(b: &[u8]) -> String {
    // Ordre des octets d'un GUID Windows (comme uuid.UUID(bytes=…) en Python : ordre brut).
    let h = hex::encode(b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

const SZ_SEARCH_COLUMNS: &[&str] = &["Recherche", "Identifiant", "Reseaux", "SHA1", "ED2K", "BTH"];
const SZ_HIT_COLUMNS: &[&str] = &[
    "Recherche", "Nom", "Taille", "Trouve le", "Adresse", "Logiciel du pair", "Pseudo", "ED2K", "SHA1", "BTH", "MD5", "URL",
];

/// Searches.dat : recherches Shareaza et résultats reçus (un résultat par pair).
fn shareaza_searches(d: &[u8]) -> R<Vec<Category>> {
    let mut a = Ar(Rd::new(d));
    let mut searches = Vec::new();
    let mut by_guid: Vec<(String, String)> = Vec::new();
    let mut hits = Vec::new();
    while a.0.left() >= 2 && a.count()? == 1 {
        a.i32()?; // version de la fenêtre
        for _ in 0..a.count()? {
            let mv = a.i32()?;
            let qv = a.i32()?;
            let g = guid(a.0.take(16)?);
            let text = a.string()?;
            let sha1 = a.hash(20)?;
            a.hash(24)?;
            let ed2k = a.hash(16)?;
            let bth = a.hash(20)?;
            if qv >= 7 {
                a.hash(16)?;
            }
            if !a.string()?.is_empty() {
                a.xml()?;
            }
            if qv >= 5 {
                a.0.take(20)?;
            }
            if qv >= 8 {
                a.0.take(16)?;
            }
            a.i32()?;
            a.bool()?;
            a.bool()?;
            let mut nets = Vec::new();
            if mv >= 3 {
                for n in ["G2", "G1", "ED2K"] {
                    if a.bool()? {
                        nets.push(n);
                    }
                }
            }
            if mv >= 4 && a.bool()? {
                nets.push("DC");
            }
            by_guid.push((g.clone(), text.clone()));
            searches.push(row(SZ_SEARCH_COLUMNS, vec![
                Cell::text(text), Cell::text(g), Cell::text(nets.join(", ")), Cell::text(h16(&sha1)), Cell::text(h16(&ed2k)), Cell::text(h32(&bth)),
            ]));
        }
        a.string()?; // schéma
        // MatchList
        let v = a.i32()?;
        a.string()?;
        a.0.take(4 * 6)?;
        if v >= 12 {
            a.0.take(4 * 4)?;
        }
        if v >= 17 {
            a.0.take(4 * 2)?;
        }
        a.0.take(if v >= 10 { 16 } else { 8 })?;
        a.0.take(4 * 3)?; // sources, colonne de tri, sens
        for _ in 0..a.count()? {
            a.0.take(if v >= 10 { 8 } else { 4 })?;
            a.string()?;
            a.hash(20)?;
            a.hash(24)?;
            a.hash(16)?;
            if v >= 13 {
                a.hash(20)?;
                a.hash(16)?;
            }
            a.0.take(4 * 4)?;
            a.string()?;
            a.0.take(4 * 4)?;
            let np = a.count()? as usize;
            a.0.take(np)?;
            let nh = a.count()?;
            let mut file_hits = Vec::new();
            for _ in 0..nh {
                let sid = guid(a.0.take(16)?);
                if v >= 9 {
                    a.i32()?;
                }
                a.0.take(16)?;
                let ip = ipv4(a.0.take(4)?);
                if v >= 16 {
                    a.0.take(16)?;
                }
                let port = a.0.u16()?;
                a.0.u32()?;
                a.string()?;
                let vendor = a.string()?;
                a.0.take(4 * 6)?;
                a.0.take(4 * 2)?;
                let sha1 = a.hash(20)?;
                a.hash(24)?;
                let ed2k = a.hash(16)?;
                let (bth, md5) = if v >= 13 { (a.hash(20)?, a.hash(16)?) } else { (vec![], vec![]) };
                let url = a.string()?;
                let name = a.string()?;
                a.0.u32()?;
                a.bool()?;
                let size = if v >= 10 { a.0.u64()? } else { a.0.u32()? as u64 };
                a.0.take(8)?;
                a.bool()?;
                a.string()?;
                if v >= 11 {
                    a.bool()?;
                }
                let schema = a.string()?;
                a.string()?;
                if !schema.is_empty() {
                    a.xml()?;
                }
                a.i32()?;
                a.string()?;
                a.bool()?;
                if v >= 12 {
                    a.bool()?;
                }
                a.bool()?;
                a.bool()?;
                let nick = if v >= 15 { a.string()? } else { String::new() };
                file_hits.push((sid, name, size, ip, port, vendor, nick, ed2k, sha1, bth, md5, url));
            }
            let found = if v >= 14 {
                a.0.take(4)?;
                secs(a.0.u64()?)
            } else {
                Cell::Null
            };
            for (sid, name, size, ip, port, vendor, nick, ed2k, sha1, bth, md5, url) in file_hits {
                let search = by_guid.iter().find(|(g, _)| *g == sid).map(|(_, t)| t.clone()).unwrap_or_default();
                hits.push(row(SZ_HIT_COLUMNS, vec![
                    Cell::text(search), Cell::text(name), Cell::Int(size as i64), found.clone(), Cell::text(format!("{ip}:{port}")),
                    Cell::text(vendor), Cell::text(nick), Cell::text(h16(&ed2k)), Cell::text(h16(&sha1)), Cell::text(h32(&bth)),
                    Cell::text(h16(&md5)), Cell::text(url),
                ]));
            }
        }
    }
    Ok(vec![Category::new("Recherches", SZ_SEARCH_COLUMNS, searches), Category::new("Resultats de recherche", SZ_HIT_COLUMNS, hits)])
}

/// Profile.xml : pseudo et identifiants réseau (GUID Gnutella / BitTorrent).
fn shareaza_profile(d: &[u8]) -> Vec<Category> {
    let t = text(d);
    let re = regex::Regex::new(r#"<(\w+)\s+(\w+)="([^"]*)""#).unwrap();
    let rows = re
        .captures_iter(&t)
        .filter(|c| &c[1] != "gProfile")
        .map(|c| (format!("{} ({})", &c[1], &c[2]), c[3].to_string()))
        .collect();
    vec![Category::new("Profil", &["Parametre", "Valeur"], kv_rows(rows))]
}

const SD_COLUMNS: &[&str] = &["Nom", "Taille", "Hash ED2K", "Sources", "Fichier"];

/// .sd (Incomplete) : téléchargement Shareaza en cours ; nom, taille, sources.
fn shareaza_sd(path: &Path, d: &[u8]) -> R<Vec<Category>> {
    let mut a = Ar(Rd::new(d));
    a.0.take(3)?;
    a.i32()?;
    let name = a.string()?;
    // Sources : chaînes Unicode CArchive (FF FE FF <len>) contenant une URL.
    let mut sources = Vec::new();
    let mut i = a.0.p;
    while i + 4 < d.len() {
        if d[i..i + 3] == [0xFF, 0xFE, 0xFF] && d[i + 3] < 0xFF {
            let n = d[i + 3] as usize;
            if let Some(b) = d.get(i + 4..i + 4 + n * 2) {
                let s = String::from_utf16_lossy(&b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
                if s.contains("://") && !s.contains("w3.org/") && !s.contains("/schemas/") && !sources.contains(&s) {
                    sources.push(s);
                }
                i += 4 + n * 2;
                continue;
            }
        }
        i += 1;
    }
    let fname = path.file_name().unwrap().to_string_lossy().to_string();
    let hash = fname.strip_prefix("ed2k_").and_then(|s| s.strip_suffix(".sd")).map(str::to_uppercase).unwrap_or_default();
    // Taille : dernier segment des sources ed2kftp://…/<hash>/<taille>/.
    let size = sources.iter().find_map(|s| s.trim_end_matches('/').rsplit('/').next()?.parse::<i64>().ok());
    Ok(vec![Category::new("Telechargement incomplet (.sd)", SD_COLUMNS, vec![row(SD_COLUMNS, vec![
        Cell::text(name), Cell::opt_int(size), Cell::text(hash), Cell::text(sources.join(" | ")), Cell::text(fname),
    ])])])
}

// --- BitTorrent -----------------------------------------------------------------------

#[derive(Debug)]
enum B {
    I(i64),
    S(Vec<u8>),
    L(Vec<B>),
    D(Vec<(Vec<u8>, B)>),
}

impl B {
    fn get(&self, k: &str) -> Option<&B> {
        match self {
            B::D(d) => d.iter().find(|(x, _)| x == k.as_bytes()).map(|(_, v)| v),
            _ => None,
        }
    }
    fn int(&self, k: &str) -> Option<i64> {
        match self.get(k)? {
            B::I(v) => Some(*v),
            _ => None,
        }
    }
    fn bytes(&self, k: &str) -> Option<&[u8]> {
        match self.get(k)? {
            B::S(v) => Some(v),
            _ => None,
        }
    }
    fn str(&self, k: &str) -> String {
        self.bytes(k).map(text).unwrap_or_default()
    }
}

fn bdecode(b: &[u8], p: &mut usize, depth: u32) -> R<B> {
    if depth > 200 {
        return Err("bencode trop imbrique".into());
    }
    let c = *b.get(*p).ok_or("bencode tronque")?;
    match c {
        b'i' => {
            let end = b[*p..].iter().position(|&x| x == b'e').ok_or("bencode : entier tronque")? + *p;
            let v = std::str::from_utf8(&b[*p + 1..end]).ok().and_then(|s| s.parse().ok()).ok_or("bencode : entier invalide")?;
            *p = end + 1;
            Ok(B::I(v))
        }
        b'l' | b'd' => {
            *p += 1;
            let mut items = Vec::new();
            let mut dict = Vec::new();
            while *b.get(*p).ok_or("bencode tronque")? != b'e' {
                if c == b'l' {
                    items.push(bdecode(b, p, depth + 1)?);
                } else {
                    let B::S(k) = bdecode(b, p, depth + 1)? else { return Err("bencode : cle invalide".into()) };
                    dict.push((k, bdecode(b, p, depth + 1)?));
                }
            }
            *p += 1;
            Ok(if c == b'l' { B::L(items) } else { B::D(dict) })
        }
        b'0'..=b'9' => {
            let colon = b[*p..].iter().position(|&x| x == b':').ok_or("bencode : chaine tronquee")? + *p;
            let n: usize = std::str::from_utf8(&b[*p..colon]).ok().and_then(|s| s.parse().ok()).ok_or("bencode : longueur invalide")?;
            let s = b.get(colon + 1..colon + 1 + n).ok_or("bencode : chaine tronquee")?.to_vec();
            *p = colon + 1 + n;
            Ok(B::S(s))
        }
        _ => Err("bencode invalide".into()),
    }
}

fn bdecode_all(b: &[u8]) -> R<B> {
    bdecode(b, &mut 0, 0)
}

const TORRENT_COLUMNS: &[&str] = &[
    "Nom", "Info-hash", "Taille", "Fichiers", "Contenu", "Tracker", "Cree le", "Cree par", "Commentaire", "Lien magnet",
];

/// .torrent : contenu annoncé, info-hash (SHA-1 du dictionnaire info), trackers.
fn torrent_file(d: &[u8]) -> R<Vec<Category>> {
    use sha1::{Digest, Sha1};
    // Repère la plage brute du dictionnaire « info » pour l'info-hash.
    let mut p = 1;
    let mut root = Vec::new();
    let mut info_span = None;
    if d.first() != Some(&b'd') {
        return Err(".torrent invalide".into());
    }
    while *d.get(p).ok_or(".torrent tronque")? != b'e' {
        let B::S(k) = bdecode(d, &mut p, 1)? else { return Err(".torrent invalide".into()) };
        let start = p;
        let v = bdecode(d, &mut p, 1)?;
        if k == b"info" {
            info_span = Some((start, p));
        }
        root.push((k, v));
    }
    let root = B::D(root);
    let info = root.get("info").ok_or(".torrent sans dictionnaire info")?;
    let ih = info_span.map(|(s, e)| hex::encode(Sha1::digest(&d[s..e]))).unwrap_or_default();
    let name = { let n = info.str("name.utf-8"); if n.is_empty() { info.str("name") } else { n } };
    let (size, list): (i64, Vec<String>) = match info.get("files") {
        Some(B::L(files)) => (
            files.iter().filter_map(|f| f.int("length")).sum(),
            files
                .iter()
                .map(|f| match f.get("path") {
                    Some(B::L(parts)) => parts.iter().filter_map(|x| if let B::S(s) = x { Some(text(s)) } else { None }).collect::<Vec<_>>().join("/"),
                    _ => String::new(),
                })
                .collect(),
        ),
        _ => (info.int("length").unwrap_or(0), vec![name.clone()]),
    };
    let mut contents: Vec<String> = list.iter().take(50).cloned().collect();
    if list.len() > 50 {
        contents.push(format!("… (+{})", list.len() - 50));
    }
    let magnet = if ih.is_empty() { String::new() } else { format!("magnet:?xt=urn:btih:{ih}&dn={}", name.replace(' ', "+")) };
    Ok(vec![Category::new("Fichiers .torrent", TORRENT_COLUMNS, vec![row(TORRENT_COLUMNS, vec![
        Cell::text(name), Cell::text(ih), Cell::Int(size), Cell::Int(list.len() as i64), Cell::text(contents.join(" | ")),
        Cell::text(root.str("announce")), secs(root.int("creation date").unwrap_or(0).max(0) as u64),
        Cell::text(root.str("created by")), Cell::text(root.str("comment")), Cell::text(magnet),
    ])])])
}

const CAT_RESUME: &str = "Torrents (donnees de reprise)";
const RESUME_COLUMNS: &[&str] = &[
    "Nom", "Info-hash", "Dossier", "Ajoute le", "Termine le", "Derniere activite", "Octets recus", "Octets envoyes", "Pairs", "Trackers",
];

fn first_int(d: &B, keys: &[&str]) -> Option<i64> {
    keys.iter().find_map(|k| d.int(k))
}

fn first_str(d: &B, keys: &[&str]) -> String {
    keys.iter().map(|k| d.str(k)).find(|s| !s.is_empty()).unwrap_or_default()
}

/// Données de reprise (libtorrent .fastresume, Transmission .resume, entrée
/// resume.dat µTorrent) → une ligne. `utorrent` : format « peers6 » µTorrent.
fn resume_row(d: &B, utorrent: bool) -> Row {
    let ih = ["info-hash", "info"].iter().find_map(|k| d.bytes(k).filter(|b| b.len() == 20)).map(hex::encode).unwrap_or_default();
    let mut peers = Vec::new();
    if let Some(b) = d.bytes("peers") {
        peers.extend(b.chunks_exact(6).map(|c| format!("{}:{}", ipv4(c), u16::from_be_bytes([c[4], c[5]]))));
    }
    if let Some(b) = d.bytes("peers6") {
        if utorrent {
            // µTorrent (BitTorrent-Forensics) : 10 o + port LE + IPv4 + port LE.
            peers.extend(b.chunks_exact(18).map(|c| format!("{}:{}", ipv4(&c[12..16]), u16::from_le_bytes([c[16], c[17]]))));
        } else {
            peers.extend(b.chunks_exact(18).map(|c| {
                let ip: [u8; 16] = c[..16].try_into().unwrap();
                format!("[{}]:{}", std::net::Ipv6Addr::from(ip), u16::from_be_bytes([c[16], c[17]]))
            }));
        }
    }
    let mut trackers = Vec::new();
    fn walk(b: &B, out: &mut Vec<String>) {
        match b {
            B::S(s) => out.push(text(s)),
            B::L(l) => l.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    if let Some(t) = d.get("trackers") {
        walk(t, &mut trackers);
    }
    let t = |keys: &[&str]| secs(first_int(d, keys).unwrap_or(0).max(0) as u64);
    row(RESUME_COLUMNS, vec![
        Cell::text(first_str(d, &["qBt-name", "name", "caption"])),
        Cell::text(ih),
        Cell::text(first_str(d, &["save_path", "qBt-savePath", "destination", "path"])),
        t(&["added_time", "added-date", "added_on"]),
        t(&["completed_time", "done-date", "completed_on"]),
        // µTorrent : « last seen complete » (avec espaces) ; son « last_active » est une durée.
        t(&["last_download", "last_upload", "activity-date", "last_seen_complete", "last seen complete"]),
        Cell::opt_int(first_int(d, &["total_downloaded", "downloaded"])),
        Cell::opt_int(first_int(d, &["total_uploaded", "uploaded"])),
        Cell::text(peers.join(" ")),
        Cell::text(trackers.join(" | ")),
    ])
}

/// resume.dat (µTorrent / BitTorrent) : une entrée par torrent.
fn utorrent_resume(d: &[u8]) -> R<Vec<Category>> {
    let B::D(entries) = bdecode_all(d)? else { return Err("resume.dat invalide".into()) };
    let rows = entries
        .iter()
        .filter(|(k, v)| !k.starts_with(b".") && k != b"rec" && matches!(v, B::D(_)))
        .map(|(k, v)| {
            let mut r = resume_row(v, true);
            if r.get("Nom").is_none_or(|c| matches!(c, Cell::Null)) {
                r.set("Nom", Cell::text(text(k)));
            }
            r
        })
        .collect();
    Ok(vec![Category::new(CAT_RESUME, RESUME_COLUMNS, rows)])
}

/// torrents.fastresume (Deluge) : { info-hash hexadécimal : données de reprise libtorrent bencodées }.
fn deluge_resume(d: &[u8]) -> R<Vec<Category>> {
    let B::D(entries) = bdecode_all(d)? else { return Err("torrents.fastresume invalide".into()) };
    let rows = entries
        .iter()
        .filter_map(|(k, v)| {
            let B::S(inner) = v else { return None };
            let mut r = resume_row(&bdecode_all(inner).ok()?, false);
            if r.get("Info-hash").is_none_or(|c| c.as_search().is_empty()) {
                r.set("Info-hash", Cell::text(text(k)));
            }
            Some(r)
        })
        .collect();
    Ok(vec![Category::new(CAT_RESUME, RESUME_COLUMNS, rows)])
}

/// downloads.config (Vuze / Azureus) : liste « downloads » (torrent, save_dir, uploaded, downloaded…).
fn vuze_downloads(d: &[u8]) -> R<Vec<Category>> {
    let top = bdecode_all(d)?;
    let Some(B::L(list)) = top.get("downloads") else { return Err("downloads.config sans liste downloads".into()) };
    let rows = list
        .iter()
        .map(|v| {
            let mut r = resume_row(v, false);
            let torrent = v.str("torrent");
            if r.get("Nom").is_none_or(|c| c.as_search().is_empty()) {
                r.set("Nom", Cell::text(torrent.rsplit(['/', '\\']).next().unwrap_or(&torrent)));
            }
            if r.get("Dossier").is_none_or(|c| c.as_search().is_empty()) {
                r.set("Dossier", Cell::text(v.str("save_dir")));
            }
            r
        })
        .collect();
    Ok(vec![Category::new(CAT_RESUME, RESUME_COLUMNS, rows)])
}

const RSS_COLUMNS: &[&str] = &["Flux", "Element", "URL", "Date"];

/// rss.dat (µTorrent / BitTorrent) : flux RSS abonnés et éléments vus ou téléchargés.
/// Format non documenté : tout dictionnaire portant une « url » donne une ligne.
fn utorrent_rss(d: &[u8]) -> R<Vec<Category>> {
    fn walk(b: &B, feed: &str, out: &mut Vec<Row>, depth: u32) {
        match b {
            B::L(l) if depth < 8 => l.iter().for_each(|x| walk(x, feed, out, depth + 1)),
            B::D(m) if depth < 8 => {
                let url = b.str("url");
                let name = first_str(b, &["name", "alias", "title"]);
                let here = if url.is_empty() { feed.to_string() } else { url.clone() };
                if !url.is_empty() {
                    let t = first_int(b, &["time", "timestamp", "added", "last_update"]).filter(|t| *t > 0).map(|t| t as u64);
                    out.push(row(RSS_COLUMNS, vec![Cell::text(feed), Cell::text(name), Cell::text(url), t.map(secs).unwrap_or(Cell::Null)]));
                }
                m.iter().for_each(|(_, v)| walk(v, &here, out, depth + 1));
            }
            _ => {}
        }
    }
    let mut rows = Vec::new();
    walk(&bdecode_all(d)?, "", &mut rows, 0);
    Ok(vec![Category::new("Flux RSS", RSS_COLUMNS, rows)])
}

/// born_on : secondes depuis 1601 (µTorrent 3.x, vérifié sur 3.6.0), ou depuis 1970 si plus petit.
fn utorrent_born(v: i64) -> u64 {
    (if v > 11_644_473_600 { v - 11_644_473_600 } else { v }).max(0) as u64
}

/// « v » : majeure << 25 | mineure << 21 | correctif << 17 | build (16 bits) ; 113359134 → 3.6.0.47390.
fn utorrent_version(v: i64) -> String {
    if v < 1 << 25 {
        return v.to_string();
    }
    format!("{}.{}.{}.{}", v >> 25, (v >> 21) & 15, (v >> 17) & 15, v & 0xffff)
}

/// settings.dat (µTorrent / BitTorrent) : paramètres ; born_on = première exécution.
fn utorrent_settings(d: &[u8], soft: &str) -> R<Vec<Category>> {
    let B::D(entries) = bdecode_all(d)? else { return Err("settings.dat invalide".into()) };
    let mut pairs = Vec::new();
    for (k, v) in &entries {
        let val = match v {
            B::I(i) => i.to_string(),
            B::S(s) if s.iter().all(|&c| c >= 0x20 || c == b'\t') => text(s),
            _ => continue,
        };
        pairs.push((text(k), val));
    }
    let root = B::D(entries);
    let born = utorrent_born(root.int("born_on").unwrap_or(0));
    let version = root.int("v").map(utorrent_version);
    Ok(vec![
        install_cat(soft, version, secs(born), "settings.dat (born_on : premiere execution ; v : numero de version interne)", ""),
        Category::new("Configuration", &["Parametre", "Valeur"], kv_rows(pairs)),
    ])
}

/// dht.dat : adresse IP externe du poste et nœuds DHT mémorisés.
fn bt_dht(d: &[u8]) -> R<Vec<Category>> {
    let root = bdecode_all(d)?;
    let cols = &["Noeud", "IP", "Port"];
    let mut rows = Vec::new();
    if let Some(ip) = root.bytes("ip").filter(|b| b.len() >= 4) {
        rows.push(row(cols, vec![Cell::text("(adresse IP externe du poste)"), Cell::text(ipv4(ip)), Cell::Null]));
    }
    if let Some(n) = root.bytes("nodes") {
        rows.extend(n.chunks_exact(26).map(|c| row(cols, vec![Cell::text(hex::encode(&c[..20])), Cell::text(ipv4(&c[20..24])), Cell::Int(u16::from_be_bytes([c[24], c[25]]) as i64)])));
    }
    Ok(vec![Category::new("Noeuds DHT", cols, rows)])
}

/// qbittorrent.log : journal ; version et première exécution journalisée.
fn qbt_log(d: &[u8], soft: &str) -> Vec<Category> {
    let t = file_text(d);
    let cols = &["Date (heure locale du poste)", "Niveau", "Message"];
    let re = regex::Regex::new(r"^\((\w)\) (\S+) - (.*)$").unwrap();
    let rows: Vec<Row> = t
        .lines()
        .filter_map(|l| re.captures(l.trim()))
        .map(|c| {
            let lvl = match &c[1] { "N" => "Normal", "I" => "Info", "W" => "Avertissement", "C" => "Critique", x => x };
            row(cols, vec![Cell::text(&c[2]), Cell::text(lvl), Cell::text(&c[3])])
        })
        .collect();
    let vre = regex::Regex::new(r"qBittorrent v(\d[\w.]*)").unwrap();
    let version = vre.captures_iter(&t).last().map(|c| c[1].to_string());
    let first = rows.first().and_then(|r| r.get(cols[0])).map(|c| c.as_search()).unwrap_or_default();
    let src = format!("qbittorrent.log (version demarree ; premiere entree journalisee : {first}, heure locale du poste)");
    vec![install_cat(soft, version, Cell::Null, &src, ""), Category::new("Journal", cols, rows)]
}

// --- Synthèse (bloc P2P, vue exportable, rapports) ------------------------------------

/// Version et date d'installation d'un logiciel : lignes « Installation » de
/// ses artefacts (date la plus ancienne ; versions distinctes, exécutable d'abord).
pub fn version_install(arts: &[Artifact], soft: &str) -> (Option<String>, Option<i64>) {
    let rows: Vec<&Row> = arts
        .iter()
        .filter(|a| a.browser == soft)
        .flat_map(|a| a.categories.iter().filter(|c| c.name == CAT_INSTALL).flat_map(|c| c.rows.iter()))
        .collect();
    let src_exe = |r: &&&Row| r.get("Source").map(|c| c.as_search()).unwrap_or_default().contains(".exe");
    let mut versions: Vec<String> = Vec::new();
    for r in rows.iter().filter(src_exe).chain(rows.iter()) {
        if let Some(Cell::Text(v)) = r.get("Version") {
            if !versions.contains(v) {
                versions.push(v.clone());
            }
        }
    }
    let version = (!versions.is_empty()).then(|| versions.join(" / "));
    let date = rows.iter().filter_map(|r| r.get("Date d'installation").and_then(|c| c.time_ms())).min();
    (version, date)
}

pub const CHAIN_COLUMNS: &[&str] = &[
    "Lien", "Nom", "Navigateur", "Vu dans le navigateur", "URL ou fichier", "Logiciel P2P", "Trouve dans", "Date P2P", "Empreinte",
];

/// Empreinte d'un lien magnet (BTIH hexadécimal ou base32) ou ed2k, et nom annoncé.
fn link_hash(s: &str) -> Option<(&'static str, String, String)> {
    let low = s.to_ascii_lowercase();
    if let Some(i) = low.find("urn:btih:") {
        let h: String = low[i + 9..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
        let hex = match h.len() {
            40 if h.bytes().all(|b| b.is_ascii_hexdigit()) => h,
            32 => {
                let mut bits = (0u64, 0u32);
                let mut out = Vec::new();
                for c in h.to_ascii_uppercase().bytes() {
                    let v = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567".iter().position(|x| *x == c)? as u64;
                    bits = ((bits.0 << 5) | v, bits.1 + 5);
                    if bits.1 >= 8 {
                        out.push((bits.0 >> (bits.1 - 8)) as u8);
                        bits.1 -= 8;
                    }
                }
                hex::encode(out)
            }
            _ => return None,
        };
        let name = low.find("dn=").map(|j| s[j + 3..].split('&').next().unwrap_or("").replace('+', " ")).unwrap_or_default();
        return Some(("Lien magnet", hex, name));
    }
    let i = low.find("ed2k://|file|")?;
    let parts: Vec<&str> = s[i + 13..].split('|').collect();
    let hash = parts.get(2).filter(|h| h.len() == 32 && h.bytes().all(|b| b.is_ascii_hexdigit()))?;
    Some(("Lien ed2k", hash.to_ascii_lowercase(), parts[0].to_string()))
}

/// Chaîne navigateur → logiciel P2P : lien magnet / ed2k ou fichier .torrent vu dans un navigateur,
/// puis retrouvé (même empreinte, même nom de .torrent) dans les artefacts d'un logiciel P2P.
pub fn build_browser_p2p(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashMap;
    let first_time = |c: &Category, r: &Row| c.columns.iter().find_map(|k| r.get(k).and_then(|v| v.time_ms()));
    // Côté P2P : empreinte (hex minuscule) ou nom de .torrent → (logiciel, élément, date).
    let mut p2p: HashMap<String, Vec<(String, String, Option<i64>)>> = HashMap::new();
    for a in arts.iter().filter(|a| is_p2p(&a.browser)) {
        let file = Path::new(&a.path).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        for c in &a.categories {
            for r in &c.rows {
                let what = format!("{} : {}", c.name, r.get("Nom").map(|v| v.as_search()).unwrap_or_default());
                for k in ["Info-hash", "Hash ED2K", "ED2K", "BTH"] {
                    if let Some(h) = r.get(k).map(|v| v.as_search().to_ascii_lowercase()).filter(|h| h.len() == 32 || h.len() == 40) {
                        p2p.entry(h).or_default().push((a.browser.clone(), what.clone(), first_time(c, r)));
                    }
                }
            }
        }
        if file.ends_with(".torrent") {
            p2p.entry(file).or_default().push((a.browser.clone(), format!("Fichier {}", a.path), None));
        }
    }
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for a in arts.iter().filter(|a| !is_p2p(&a.browser)) {
        for c in &a.categories {
            for r in &c.rows {
                for v in r.values.values() {
                    let Cell::Text(s) = v else { continue };
                    let found = link_hash(s).map(|(k, h, n)| (k, h.clone(), n, h)).or_else(|| {
                        let l = s.to_ascii_lowercase();
                        let name = l.rsplit(['/', '\\']).next().filter(|n| n.ends_with(".torrent") && !l.starts_with("magnet:"))?;
                        Some(("Fichier .torrent", name.to_string(), name.to_string(), String::new()))
                    });
                    let Some((kind, key, name, hash)) = found else { continue };
                    for (soft, what, t) in p2p.get(&key).into_iter().flatten() {
                        if !seen.insert((a.path.clone(), s.clone(), what.clone())) {
                            continue;
                        }
                        let mut x = Row::new();
                        x.set("Lien", Cell::text(kind));
                        x.set("Nom", Cell::text(name.clone()));
                        x.set("Navigateur", Cell::text(&a.browser));
                        x.set("Vu dans le navigateur", Cell::opt_time(first_time(c, r)));
                        x.set("URL ou fichier", Cell::text(s.clone()));
                        x.set("Logiciel P2P", Cell::text(soft.clone()));
                        x.set("Trouve dans", Cell::text(what.clone()));
                        x.set("Date P2P", Cell::opt_time(*t));
                        x.set("Empreinte", Cell::text(hash.clone()));
                        out.push(x);
                    }
                }
            }
        }
    }
    out
}

pub const DIFFUSION_COLUMNS: &[&str] = &[
    "Indice", "Logiciel", "Fichier", "Empreinte", "Octets envoyes", "Demandes recues", "Envois", "Derniere activite", "Source",
];

/// Partage et diffusion : par fichier, ce qui montre qu'il a été proposé ou envoyé à d'autres
/// (known.met, données de reprise BitTorrent, bibliothèque Shareaza), du plus envoyé au moins.
pub fn build_diffusion(arts: &[Artifact]) -> Vec<Row> {
    let int = |r: &Row, k: &str| r.get(k).and_then(|c| c.int_val()).filter(|n| *n > 0);
    let txt = |r: &Row, ks: &[&str]| ks.iter().filter_map(|k| r.get(k)).map(|c| c.as_search()).find(|s| !s.is_empty());
    let mut out: Vec<(i64, Row)> = Vec::new();
    for a in arts.iter().filter(|a| is_p2p(&a.browser)) {
        for c in &a.categories {
            let shareaza = c.name == "Bibliotheque partagee";
            if !(shareaza || c.name == CAT_RESUME || c.name == "Fichiers connus (telecharges / partages)") {
                continue;
            }
            for r in &c.rows {
                let sent = int(r, "Octets envoyes");
                let asked = int(r, "Demandes");
                let uploads = int(r, "Envois acceptes").or_else(|| int(r, "Envois"));
                let shared = shareaza && txt(r, &["Partage"]).as_deref() == Some("Oui");
                let indice = if sent.is_some() || uploads.is_some() {
                    "Envoi constate"
                } else if asked.is_some() {
                    "Demandes recues"
                } else if shared {
                    "Partage actif"
                } else {
                    continue;
                };
                let mut x = Row::new();
                x.set("Indice", Cell::text(indice));
                x.set("Logiciel", Cell::text(&a.browser));
                x.set("Fichier", Cell::opt_text(txt(r, &["Nom"])));
                x.set("Empreinte", Cell::opt_text(txt(r, &["Hash ED2K", "Info-hash", "SHA1", "ED2K", "BTH"])));
                x.set("Octets envoyes", Cell::opt_int(sent));
                x.set("Demandes recues", Cell::opt_int(asked));
                x.set("Envois", Cell::opt_int(uploads));
                let last = ["Dernier partage", "Derniere activite", "Termine le", "Date du fichier"].iter().find_map(|k| r.get(k).and_then(|c| c.time_ms()));
                x.set("Derniere activite", Cell::opt_time(last));
                x.set("Source", Cell::text(&a.evidence));
                out.push((sent.unwrap_or(0), x));
            }
        }
    }
    out.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    out.into_iter().map(|(_, r)| r).collect()
}

pub const P2P_COLUMNS: &[&str] = &["Logiciel", "Version", "Installation", "Artefact", "Element", "Details", "Date", "Source"];

/// Une ligne par élément P2P, toutes sources confondues (vue « Synthèse P2P »,
/// rapports HTML / PDF, classeur XLSX).
pub fn build_p2p(arts: &[Artifact]) -> Vec<Row> {
    let mut out = Vec::new();
    for a in arts.iter().filter(|a| is_p2p(&a.browser)) {
        let (ver, inst) = version_install(arts, &a.browser);
        for c in &a.categories {
            for r in &c.rows {
                let mut cells = c.columns.iter().filter_map(|k| r.get(k).filter(|v| !matches!(v, Cell::Null)).map(|v| (k, v)));
                let first = cells.next().map(|(_, v)| v.as_search()).unwrap_or_default();
                let date = c.columns.iter().find_map(|k| r.get(k).and_then(|v| v.time_ms()));
                let details = cells
                    .filter(|(_, v)| !matches!(v, Cell::Time(_)))
                    .map(|(k, v)| format!("{k} : {}", v.as_search()))
                    .collect::<Vec<_>>()
                    .join(" ; ");
                out.push(row(P2P_COLUMNS, vec![
                    Cell::text(a.browser.clone()), Cell::opt_text(ver.clone()), Cell::opt_time(inst), Cell::text(c.name.clone()),
                    Cell::text(first), Cell::text(details), Cell::opt_time(date), Cell::text(a.evidence.clone()),
                ]));
            }
        }
    }
    out
}

// --- Registre Windows -----------------------------------------------------------------

/// Une trace du registre : logiciel, catégorie, colonnes, ligne.
type Hit = (&'static str, &'static str, &'static [&'static str], Row);

const UA_COLS: &[&str] = &["Programme", "Executions", "Derniere execution", "Temps au premier plan (s)", "Cle"];
const BAM_COLS: &[&str] = &["Programme", "Derniere execution", "Utilisateur (SID)", "Cle"];
const RUN_COLS: &[&str] = &["Nom", "Commande", "Date de la cle", "Cle"];
const ASSOC_COLS: &[&str] = &["Protocole / extension", "Commande", "Date de la cle", "Cle"];
const FW_COLS: &[&str] = &["Regle", "Programme", "Action", "Direction", "Active", "Protocole / port", "Cle"];
const PARAM_COLS: &[&str] = &["Cle", "Valeur", "Donnee", "Date de la cle"];
const RECENT_COLS: &[&str] = &["Fichier", "Rang", "Date de la cle", "Cle"];
/// Protocoles et extensions associés aux logiciels P2P.
const ASSOCS: &[&str] = &[".torrent", "magnet", "ed2k", "gnutella", "gnet", "shareaza", "gwc", "uhc", "ukhl", "bittorrent"];
/// Garde-fou du parcours des clés d'un éditeur.
const MAX_PARAMS: usize = 5000;

fn p2p_soft(s: &str) -> Option<&'static str> {
    Some(software_of(&s.to_lowercase())).filter(|s| *s != TORRENT_FILES)
}

fn rot13(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'a'..='z' => (((c as u8 - b'a') + 13) % 26 + b'a') as char,
            'A'..='Z' => (((c as u8 - b'A') + 13) % 26 + b'A') as char,
            _ => c,
        })
        .collect()
}

fn ft_at(b: &[u8], at: usize) -> Cell {
    b.get(at..at + 8).map_or(Cell::Null, |x| filetime(u64::from_le_bytes(x.try_into().unwrap())))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()))
}

/// Ruche utilisateur (NTUSER.DAT / HKCU) : UserAssist, Run, .torrent récents,
/// puis la partie « Software » comme une ruche SOFTWARE.
fn reg_user<K: Key>(root: &K, src: &str, out: &mut Vec<Hit>) {
    const UA: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\UserAssist";
    for g in root.sub(UA).map(|k| k.subkeys()).unwrap_or_default() {
        let Some(count) = g.sub("Count") else { continue };
        let key = format!(r"{src}\{UA}\{}\Count", g.name());
        for (n, v) in count.values() {
            let name = rot13(&n);
            let (Some(soft), Val::Bin(b)) = (p2p_soft(&name), v) else { continue };
            // Windows 7+ : 72 octets (compteur, temps au premier plan, dernière exécution) ;
            // XP : 16 octets (compteur à partir de 5).
            let (runs, focus, last) = if b.len() >= 68 {
                (u32_at(&b, 4).map(i64::from), u32_at(&b, 12).map(|ms| i64::from(ms) / 1000), ft_at(&b, 60))
            } else {
                (u32_at(&b, 4).map(|c| i64::from(c.saturating_sub(5))), None, ft_at(&b, 8))
            };
            out.push((soft, "Executions (registre UserAssist)", UA_COLS, row(UA_COLS, vec![
                Cell::text(name), Cell::opt_int(runs), last, Cell::opt_int(focus), Cell::text(key.clone()),
            ])));
        }
    }
    const RD: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\RecentDocs\.torrent";
    if let Some(k) = root.sub(RD) {
        let vals = k.values();
        let order: Vec<u32> = match vals.iter().find(|(n, _)| n == "MRUListEx") {
            Some((_, Val::Bin(b))) => b.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).take_while(|&i| i != u32::MAX).collect(),
            _ => vec![],
        };
        for (rank, i) in order.iter().enumerate() {
            if let Some((_, Val::Bin(b))) = vals.iter().find(|(n, _)| *n == i.to_string()) {
                // Seule l'entrée la plus récente a une date : celle de la clé.
                let date = if rank == 0 { Cell::opt_time(k.mtime()) } else { Cell::Null };
                out.push((TORRENT_FILES, "Fichiers .torrent ouverts (RecentDocs)", RECENT_COLS, row(RECENT_COLS, vec![
                    Cell::text(crate::registry::utf16z(b)), Cell::Int(rank as i64 + 1), date, Cell::text(format!(r"{src}\{RD}")),
                ])));
            }
        }
    }
    if let Some(s) = root.sub("Software") {
        reg_software(&s, &format!(r"{src}\Software"), out);
    }
}

/// Ruche SOFTWARE (ou HKCU\Software) : désinstallation (version, date),
/// démarrage automatique, associations de protocoles, clés des éditeurs.
fn reg_software<K: Key>(root: &K, src: &str, out: &mut Vec<Hit>) {
    for view in ["", r"WOW6432Node\"] {
        let base = format!(r"{view}Microsoft\Windows\CurrentVersion\Uninstall");
        for k in root.sub(&base).map(|k| k.subkeys()).unwrap_or_default() {
            let dn = k.str_value("DisplayName");
            let Some(soft) = p2p_soft(&format!("{} {}", k.name(), dn.as_deref().unwrap_or(""))) else { continue };
            let idate = k.str_value("InstallDate").map(|d| format!(" ; InstallDate {d}")).unwrap_or_default();
            out.push((soft, CAT_INSTALL, INSTALL_COLUMNS, row(INSTALL_COLUMNS, vec![
                Cell::text(dn.unwrap_or_else(|| k.name())),
                Cell::opt_text(k.str_value("DisplayVersion")),
                Cell::opt_time(k.mtime()),
                Cell::text(format!(r"Registre {src}\{base}\{} (DisplayVersion{idate} ; date = derniere ecriture de la cle)", k.name())),
                Cell::opt_text(k.str_value("InstallLocation").or_else(|| k.str_value("UninstallString"))),
            ])));
        }
        for run in ["Run", "RunOnce"] {
            let p = format!(r"{view}Microsoft\Windows\CurrentVersion\{run}");
            let Some(k) = root.sub(&p) else { continue };
            for (n, v) in k.values() {
                let cmd = v.display();
                let Some(soft) = p2p_soft(&format!("{n} {cmd}")) else { continue };
                out.push((soft, "Demarrage automatique (registre)", RUN_COLS, row(RUN_COLS, vec![
                    Cell::text(n), Cell::text(cmd), Cell::opt_time(k.mtime()), Cell::text(format!(r"{src}\{p}")),
                ])));
            }
        }
    }
    if let Some(classes) = root.sub("Classes") {
        for a in ASSOCS {
            let Some(k) = classes.sub(a) else { continue };
            // Extension : la commande est sous la classe (ProgID) désignée.
            let prog = if a.starts_with('.') { k.str_value("").and_then(|p| classes.sub(&p)) } else { None };
            let target = prog.as_ref().unwrap_or(&k);
            let Some(cmd) = target.sub(r"shell\open\command").and_then(|c| c.str_value("")) else { continue };
            let soft = p2p_soft(&cmd).unwrap_or(TORRENT_FILES);
            out.push((soft, "Associations (registre)", ASSOC_COLS, row(ASSOC_COLS, vec![
                Cell::text(*a), Cell::text(cmd), Cell::opt_time(target.sub(r"shell\open\command").and_then(|c| c.mtime())),
                Cell::text(format!(r"{src}\Classes\{}", if prog.is_some() { target.name() } else { a.to_string() })),
            ])));
        }
    }
    // Clés propres aux éditeurs (Software\Shareaza, Software\BitTorrent…) : tout est relevé.
    let mut vendors = root.subkeys();
    vendors.extend(root.sub("WOW6432Node").map(|k| k.subkeys()).unwrap_or_default());
    for k in vendors {
        if let Some(soft) = p2p_soft(&k.name()) {
            let mut n = 0;
            dump_key(&k, &format!(r"{src}\{}", k.name()), soft, out, &mut n, 0);
        }
    }
}

fn dump_key<K: Key>(k: &K, path: &str, soft: &'static str, out: &mut Vec<Hit>, n: &mut usize, depth: usize) {
    if depth > 10 || *n > MAX_PARAMS {
        return;
    }
    let date = k.mtime();
    for (name, v) in k.values() {
        *n += 1;
        out.push((soft, "Parametres (registre)", PARAM_COLS, row(PARAM_COLS, vec![
            Cell::text(path), Cell::text(if name.is_empty() { "(par defaut)".to_string() } else { name }), Cell::text(v.display()), Cell::opt_time(date),
        ])));
    }
    for s in k.subkeys() {
        dump_key(&s, &format!(r"{path}\{}", s.name()), soft, out, n, depth + 1);
    }
}

/// Ruche SYSTEM : règles du pare-feu et dernière exécution (BAM).
fn reg_system<K: Key>(root: &K, src: &str, out: &mut Vec<Hit>) {
    // shortcut: ControlSet001 sans lire Select\Current ; suffisant sauf jeu de contrôle restauré.
    let Some(cs) = root.sub("ControlSet001") else { return };
    const FW: &str = r"Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
    if let Some(k) = cs.sub(FW) {
        for (id, v) in k.values() {
            let Some(rule) = v.as_str().map(str::to_string) else { continue };
            let f = |key: &str| rule.split('|').find_map(|p| p.strip_prefix(key).and_then(|x| x.strip_prefix('='))).unwrap_or("").to_string();
            let Some(soft) = p2p_soft(&format!("{} {}", f("App"), f("Name"))) else { continue };
            let port = [f("Protocol"), f("LPort")].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" / ");
            out.push((soft, "Pare-feu Windows (registre)", FW_COLS, row(FW_COLS, vec![
                Cell::text(f("Name")), Cell::text(f("App")), Cell::text(f("Action")), Cell::text(f("Dir")), Cell::text(f("Active")),
                Cell::text(port), Cell::text(format!(r"{src}\ControlSet001\{FW} ({id})")),
            ])));
        }
    }
    for bam in [r"Services\bam\State\UserSettings", r"Services\bam\UserSettings"] {
        for sid in cs.sub(bam).map(|k| k.subkeys()).unwrap_or_default() {
            for (n, v) in sid.values() {
                let (Some(soft), Val::Bin(b)) = (p2p_soft(&n), v) else { continue };
                out.push((soft, "Derniere execution (registre BAM)", BAM_COLS, row(BAM_COLS, vec![
                    Cell::text(n), ft_at(&b, 0), Cell::text(sid.name()), Cell::text(format!(r"{src}\ControlSet001\{bam}")),
                ])));
            }
        }
    }
}

/// Artefacts P2P d'une clé racine (ruche ou registre de la machine) :
/// un artefact par logiciel trouvé.
pub fn registry_artifacts<K: Key>(root: &K, src: &str, evidence: &str, path: &str, sha256: &str) -> Vec<Artifact> {
    let mut hits = Vec::new();
    reg_user(root, src, &mut hits);
    reg_software(root, src, &mut hits);
    reg_system(root, src, &mut hits);
    let mut arts: Vec<Artifact> = Vec::new();
    if let Some(c) = crate::profile_extra::ie_typed_urls(root) {
        arts.push(Artifact {
            evidence: evidence.to_string(),
            path: path.to_string(),
            sha256: sha256.to_string(),
            browser: "Internet Explorer / Edge Legacy".into(),
            kind: format!("{src} (registre)"),
            categories: vec![c],
            notes: vec![],
        });
    }
    for (soft, cat, cols, r) in hits {
        let i = match arts.iter().position(|a| a.browser == soft) {
            Some(i) => i,
            None => {
                arts.push(Artifact {
                    evidence: evidence.to_string(),
                    path: path.to_string(),
                    sha256: sha256.to_string(),
                    browser: soft.to_string(),
                    kind: format!("{src} (registre)"),
                    categories: vec![],
                    notes: vec![],
                });
                arts.len() - 1
            }
        };
        let cats = &mut arts[i].categories;
        match cats.iter_mut().find(|c| c.name == cat) {
            Some(c) => c.rows.push(r),
            None => cats.push(Category::new(cat, cols, vec![r])),
        }
    }
    arts
}

/// Ruche hors ligne (NTUSER.DAT, SOFTWARE, SYSTEM) : artefacts P2P.
pub fn load_registry(path_str: &str, evidence: String, sha256: String) -> R<Vec<Artifact>> {
    let hive = crate::registry::Hive::parse(std::fs::read(path_str).map_err(|e| e.to_string())?)?;
    let src = Path::new(path_str).file_name().and_then(|n| n.to_str()).unwrap_or("ruche").to_uppercase();
    Ok(registry_artifacts(&hive.root(), &src, &evidence, path_str, &sha256))
}

/// Registre de la machine (« Ce poste ») : HKCU, HKLM\SOFTWARE, HKLM\SYSTEM.
#[cfg(windows)]
pub fn live_registry() -> Vec<Artifact> {
    use crate::registry::live::{open, HKCU, HKLM};
    let mut out = Vec::new();
    for (root, sub, src) in [(HKCU, "", "HKCU"), (HKLM, "SOFTWARE", r"HKLM\SOFTWARE"), (HKLM, "SYSTEM", r"HKLM\SYSTEM")] {
        if let Some(k) = open(root, sub) {
            out.extend(registry_artifacts(&k, src, &format!("Ce poste : registre {src}"), src, ""));
        }
    }
    out
}

#[cfg(not(windows))]
pub fn live_registry() -> Vec<Artifact> {
    vec![]
}

// --- Extraction depuis une image ----------------------------------------------------------

/// Dossiers parcourus sous un profil utilisateur (en plus des dossiers de logiciels).
const USER_DIRS: &[&str] = &[
    "appdata", "local", "roaming", "downloads", "desktop", "documents", "téléchargements", "bureau", "onedrive",
    ".config", ".local", "share", "library", "application support",
];

/// Copie les artefacts P2P d'un volume (NTFS, ext4, FAT ou dossier) sous
/// `out` : profils utilisateurs (Users, home) et Program Files ; conserve la
/// date de modification (date d'installation des désinstalleurs).
pub fn collect(vol: &mut dyn VolumeFs, out: &Path, extracted: &mut Vec<PathBuf>) {
    for top in vol.list("") {
        let t = top.name.to_lowercase();
        if !top.is_dir {
            continue;
        }
        if ["users", "home", "documents and settings"].contains(&t.as_str()) {
            for u in vol.list(&top.name) {
                if u.is_dir {
                    walk(vol, &format!("{}/{}", top.name, u.name), out, extracted, 0, false);
                }
            }
        } else if t.starts_with("program files") || t == "opt" || t == "usr" {
            walk(vol, &top.name, out, extracted, 0, false);
        } else if t == "windows" {
            // Ruches SOFTWARE et SYSTEM : désinstallation, pare-feu, dernière exécution.
            let find = |vol: &mut dyn VolumeFs, dir: &str, name: &str| {
                vol.list(dir).into_iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(name)).map(|e| format!("{dir}/{}", e.name))
            };
            let Some(s32) = find(vol, &top.name, "system32") else { continue };
            let Some(cfg) = find(vol, &s32, "config") else { continue };
            for e in vol.list(&cfg) {
                if !e.is_dir && ["software", "system"].contains(&e.name.to_lowercase().as_str()) {
                    copy(vol, &format!("{cfg}/{}", e.name), out, extracted);
                }
            }
        }
    }
}

fn walk(vol: &mut dyn VolumeFs, rel: &str, out: &Path, extracted: &mut Vec<PathBuf>, depth: usize, inside: bool) {
    if depth > 10 || crate::cancel::requested() {
        return;
    }
    for e in vol.list(rel) {
        let child = format!("{rel}/{}", e.name);
        let n = e.name.to_lowercase();
        if e.is_dir {
            let soft = software_of(&n) != TORRENT_FILES || crate::comms::software_dir(&n);
            // « Programs » (%LOCALAPPDATA%\Programs) : installations par utilisateur (Session…).
            let user_dir = USER_DIRS.contains(&n.as_str()) || n == "programs";
            if inside || soft || (user_dir && depth < 4) {
                walk(vol, &child, out, extracted, depth + 1, inside || soft);
            }
        } else if wanted(&child) || crate::comms::wanted(&child) {
            copy(vol, &child, out, extracted);
        }
    }
}

fn copy(vol: &mut dyn VolumeFs, rel: &str, out: &Path, extracted: &mut Vec<PathBuf>) {
    // shortcut: fichier lu en entier en mémoire et ignoré sans note au-delà de MAX_FILE (2 Go) ; à lever par une copie par morceaux si une base de messagerie dépasse cette taille.
    let Some(data) = vol.read(rel, crate::e01::MAX_FILE as u64) else { return };
    let dest = rel.split('/').filter_map(crate::e01::safe_name).fold(out.to_path_buf(), |p, s| p.join(s));
    if dest.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&dest, data).is_ok() {
        set_mtime(&dest, vol.modified(rel));
        extracted.push(dest);
    }
}

/// Reporte la date de modification d'origine (ms Unix) sur un fichier extrait. Date inconnue :
/// 1970, que `mtime_ms` rend par None, pour ne jamais présenter la date d'extraction.
pub fn set_mtime(p: &Path, ms: Option<i64>) {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms.unwrap_or(0).max(0) as u64);
    let _ = std::fs::File::options().write(true).open(p).and_then(|f| f.set_modified(t));
}

/// Artefacts P2P de tous les volumes d'une image E01 / brute / VHD.
pub fn collect_image(image_path: &str, out: &Path, extracted: &mut Vec<PathBuf>, progress: &dyn Fn(&str)) {
    let Ok(vols) = crate::e01::volumes(image_path) else { return };
    for (label, mut v) in vols {
        progress(&format!("{label} — logiciels P2P…"));
        collect(&mut *v, &out.join("p2p").join(label.replace('/', "-")), extracted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reconnaissance_par_chemin() {
        assert_eq!(kind_of("c:/users/x/appdata/local/emule/config/known.met"), Some("p2p_emule_known"));
        assert_eq!(software_of("c:/users/x/appdata/roaming/shareaza/collections/a.emulecollection"), "Shareaza");
        assert_eq!(software_of("c:/users/x/appdata/local/qbittorrent/bt_backup/x.torrent"), "qBittorrent");
        assert_eq!(software_of("c:/users/x/downloads/a.torrent"), TORRENT_FILES);
        assert_eq!(kind_of("c:/users/x/downloads/emule/temp/001.part.met"), Some("p2p_emule_partmet"));
        assert_eq!(kind_of("c:/program files/qbittorrent/qbittorrent.exe"), Some("p2p_exe"));
        assert_eq!(kind_of("c:/users/x/documents/downloads.txt"), None);
        assert!(wanted("C:/Program Files (x86)/eMule/Uninstall.exe"));
        assert!(!wanted("C:/Program Files/Foo/Uninstall.exe"));
    }

    #[test]
    fn known_met_et_lien_ed2k() {
        // En-tête 0x0E, 1 fichier, 2 tags (nom, taille) au nouveau format.
        let mut d = vec![0x0E, 1, 0, 0, 0];
        d.extend(1_716_000_000u32.to_le_bytes());
        d.extend([0xAB; 16]);
        d.extend([0, 0, 2, 0, 0, 0]);
        d.extend([0x82, 0x01, 5, 0]);
        d.extend(b"a b.t");
        d.extend([0x83, 0x02, 99, 0, 0, 0]);
        let cats = emule_known(&d).unwrap();
        let r = &cats[0].rows[0];
        assert_eq!(r.get("Nom").unwrap().as_search(), "a b.t");
        assert_eq!(r.get("Taille").unwrap().as_search(), "99");
        assert!(r.get("Lien ed2k").unwrap().as_search().starts_with("ed2k://|file|a%20b.t|99|ABAB"));
        assert_eq!(parse_ed2k("ed2k://|file|linux%20cheat.pdf|30839|1AAF|/").unwrap().0, "linux cheat.pdf");
    }

    #[test]
    fn torrent_et_info_hash() {
        let info = b"d6:lengthi5e4:name3:abc12:piece lengthi16384e6:pieces0:e";
        let t = [b"d8:announce3:udp4:info".as_slice(), info, b"e"].concat();
        let cats = torrent_file(&t).unwrap();
        let r = &cats[0].rows[0];
        use sha1::{Digest, Sha1};
        assert_eq!(r.get("Info-hash").unwrap().as_search(), hex::encode(Sha1::digest(info)));
        assert_eq!(r.get("Nom").unwrap().as_search(), "abc");
        assert_eq!(r.get("Taille").unwrap().as_search(), "5");
    }

    #[test]
    fn utorrent_settings_reels() {
        // Valeurs relevées sur µTorrent 3.6.0.47390 installé le 04/11/2026.
        assert_eq!(utorrent_version(113_359_134), "3.6.0.47390");
        assert_eq!(utorrent_born(13_438_286_021), 1_793_812_421);
        assert_eq!(utorrent_born(1_700_000_000), 1_700_000_000);
    }

    #[test]
    fn version_pe_et_base32() {
        let mut d = b"xx".to_vec();
        d.extend("ProductVersion".encode_utf16().flat_map(|u| u.to_le_bytes()));
        d.extend([0, 0]);
        d.extend("0.70b".encode_utf16().flat_map(|u| u.to_le_bytes()));
        d.extend([0, 0]);
        assert_eq!(pe_version(&d).as_deref(), Some("0.70b"));
        assert_eq!(base32(&[0u8; 5]), "AAAAAAAA");
    }

    /// Image de test fournie (non versionnée) : `Artefacts P2P.ad1` à la racine.
    #[test]
    fn image_ad1_de_test() {
        let img = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Artefacts P2P.ad1");
        if !img.exists() {
            return;
        }
        let out = tempfile::tempdir().unwrap();
        let files = crate::e01::extract_browser_files(&img.to_string_lossy(), out.path()).unwrap();
        let arts: Vec<Artifact> = files.iter().filter_map(|f| crate::load_artifact(&f.to_string_lossy(), None).ok()).collect();
        let soft: std::collections::BTreeSet<&str> = arts.iter().map(|a| a.browser.as_str()).collect();
        for s in ["eMule", "Shareaza", "qBittorrent", TORRENT_FILES] {
            assert!(soft.contains(s), "{s} absent : {soft:?}");
        }
        let count = |s: &str, c: &str| arts.iter().filter(|a| a.browser == s).flat_map(|a| &a.categories).filter(|x| x.name == c).map(|x| x.rows.len()).sum::<usize>();
        assert_eq!(count("Shareaza", "Resultats de recherche"), 504, "comme ShareazaParser.py");
        assert!(count("Shareaza", "Bibliotheque partagee") >= 70);
        assert_eq!(count("eMule", "Recherches saisies"), 5);
        assert!(count("eMule", "Resultats de recherche") > 500);
        for s in ["eMule", "Shareaza", "qBittorrent"] {
            let (v, d) = version_install(&arts, s);
            assert!(v.is_some() && d.is_some(), "{s} : version {v:?} date {d:?}");
        }
        assert!(version_install(&arts, "eMule").0.unwrap().contains("0.70a"));
    }
}
