//! Activité Windows : traces système de l'utilisateur, hors navigateurs.
//! - Windows Timeline (ActivitiesCache.db) : applications, fichiers et pages ouverts,
//!   durée au premier plan, presse-papiers synchronisé ;
//! - preuves d'exécution et d'ouverture : raccourcis LNK (Recent), Jump Lists,
//!   Prefetch, Amcache, SRUM (octets réseau par application).
//!
//! Recent, Prefetch et les dossiers de Jump Lists sont chargés en bloc (une source
//! par dossier), pas fichier par fichier.

use crate::deepscan::VolumeFs;
use crate::model::{Artifact, Category, Cell, Row};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

/// « Navigateur » des artefacts de ce module (bloc dédié du volet).
pub const WINDOWS: &str = "Activité Windows";

pub fn is_winact(browser: &str) -> bool {
    browser == WINDOWS
}

/// Nature d'après le chemin (minuscules, « / ») : fichiers isolés ou dossiers chargés en bloc.
fn kind_of(lp: &str) -> Option<&'static str> {
    let lp = lp.trim_end_matches('/');
    let name = lp.rsplit('/').next().unwrap_or(lp);
    Some(match name {
        "activitiescache.db" => "win_timeline",
        "wpndatabase.db" => "win_notifications",
        "amcache.hve" => "win_amcache",
        "srudb.dat" => "win_srum",
        // Dossiers : retenus seulement s'ils contiennent des membres (voir `detect`).
        "recent" => "win_lnk_dir",
        "automaticdestinations" => "win_jl_auto",
        "customdestinations" => "win_jl_custom",
        "prefetch" => "win_prefetch",
        _ => return None,
    })
}

/// Extension des fichiers membres d'un dossier chargé en bloc.
fn member_ext(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "win_lnk_dir" => ".lnk",
        "win_jl_auto" => ".automaticdestinations-ms",
        "win_jl_custom" => ".customdestinations-ms",
        "win_prefetch" => ".pf",
        _ => return None,
    })
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn members(dir: &Path, kind: &str) -> Vec<PathBuf> {
    let Some(ext) = member_ext(kind) else { return vec![] };
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && norm(p).ends_with(ext)).collect())
        .unwrap_or_default();
    v.sort();
    v
}

/// Fichiers à copier depuis une image (AD1) : ceux que `collect` retient.
pub fn wanted(path: &str) -> bool {
    let lp = path.replace('\\', "/").to_lowercase();
    let (dir, name) = lp.rsplit_once('/').unwrap_or(("", &lp));
    let in_dir = |k: &str| kind_of(dir) == Some(k) && member_ext(k).is_some_and(|e| name.ends_with(e));
    ["activitiescache.db", "activitiescache.db-wal", "wpndatabase.db", "wpndatabase.db-wal", "amcache.hve", "srudb.dat"].contains(&name)
        || ["win_lnk_dir", "win_jl_auto", "win_jl_custom", "win_prefetch"].iter().any(|k| in_dir(k))
}

/// Reconnaissance par nom, puis contrôle de l'en-tête (ou présence de membres pour un dossier).
pub fn detect(path: &Path) -> Option<&'static str> {
    let kind = kind_of(&norm(path))?;
    if path.is_dir() {
        return (!members(path, kind).is_empty()).then_some(kind);
    }
    let mut head = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    let ok = match kind {
        "win_timeline" | "win_notifications" => n == 16 && &head == b"SQLite format 3\0",
        "win_amcache" => n >= 4 && &head[..4] == b"regf",
        "win_srum" => n >= 8 && head[4..8] == [0xef, 0xcd, 0xab, 0x89],
        _ => false,
    };
    ok.then_some(kind)
}

pub fn load(kind: &str, path_str: &str, evidence: String, sha256: String) -> R<Artifact> {
    let path = Path::new(path_str);
    let (label, cats) = match kind {
        "win_timeline" => ("Windows Timeline (ActivitiesCache.db)", timeline(path)?),
        "win_notifications" => ("Notifications Windows (wpndatabase.db)", notifications(path)?),
        "win_lnk_dir" => ("Raccourcis recents (Recent)", lnk_dir(path)),
        "win_jl_auto" | "win_jl_custom" => ("Jump Lists", jumplists(path, kind)),
        "win_prefetch" => ("Prefetch", prefetch_dir(path)),
        "win_amcache" => ("Amcache.hve", amcache(path)?),
        // Échec signalé dans la source plutôt qu'écarté : l'enquêteur sait que la base existe.
        "win_srum" => ("SRUM (SRUDB.dat)", srum(path).unwrap_or_else(|e| vec![Category::new(&e, &[], vec![])])),
        _ => return Err(format!("Nature inconnue : {kind}")),
    };
    let failed: Vec<String> = cats.iter().filter(|c| c.columns.is_empty()).map(|c| c.name.clone()).collect();
    let categories: Vec<Category> = cats.into_iter().filter(|c| !c.rows.is_empty()).collect();
    let notes = if !failed.is_empty() {
        failed
    } else if categories.is_empty() {
        vec!["Aucune donnee exploitable trouvee.".to_string()]
    } else {
        vec![]
    };
    Ok(Artifact { evidence, path: path_str.to_string(), sha256, browser: WINDOWS.into(), kind: label.into(), categories, notes })
}

/// Compte Windows d'après le chemin (segment après Users / Documents and Settings).
fn user_of(p: &Path) -> String {
    let parts: Vec<String> = p.to_string_lossy().replace('\\', "/").split('/').map(str::to_string).collect();
    parts
        .iter()
        // Dernier « Users » : le dossier d'extraction peut lui-même être sous C:\Users.
        .rposition(|s| s.eq_ignore_ascii_case("users") || s.eq_ignore_ascii_case("documents and settings"))
        .and_then(|i| parts.get(i + 1).cloned())
        .unwrap_or_default()
}

fn sha256_hex(d: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(d))
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

fn row(cols: &[&str], vals: Vec<Cell>) -> Row {
    let mut r = Row::new();
    for (c, v) in cols.iter().zip(vals) {
        r.set(*c, v);
    }
    r
}

fn secs(v: Option<i64>) -> Cell {
    match v {
        Some(s) => crate::time::from_unix_s(s).map_or(Cell::Null, Cell::Time),
        None => Cell::Null,
    }
}

fn ft(v: u64) -> Cell {
    crate::time::from_filetime(v as i64).map_or(Cell::Null, Cell::Time)
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(o..o + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(o..o + 4)?.try_into().ok()?))
}
fn u64_at(b: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(b.get(o..o + 8)?.try_into().ok()?))
}

/// Chaîne ANSI terminée par NUL à partir de `o`.
fn cstr(b: &[u8], o: usize) -> String {
    let s = b.get(o..).unwrap_or(&[]);
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    s[..end].iter().map(|&c| c as char).collect()
}

/// Chaîne UTF-16 terminée par NUL à partir de `o`.
fn wstr(b: &[u8], o: usize) -> String {
    crate::registry::utf16z(b.get(o..).unwrap_or(&[]))
}

// --- Windows Timeline -------------------------------------------------------------

pub const CAT_TIMELINE: &str = "Timeline - activites";
pub const CAT_CLIPBOARD: &str = "Timeline - presse-papiers";
pub const TIMELINE_COLUMNS: &[&str] = &[
    "Application", "Type", "Element", "Description", "Contenu", "Debut", "Fin", "Duree active (s)", "Modifie le", "Expire le", "Table",
];
pub const CLIPBOARD_COLUMNS: &[&str] = &["Texte copie", "Application", "Date", "Expire le", "Table"];

fn activity_type(t: i64) -> String {
    match t {
        5 => "Ouverture (application, fichier ou page)".into(),
        6 => "Utilisation au premier plan".into(),
        10 => "Presse-papiers".into(),
        16 => "Copier / coller".into(),
        // Seuls types restants sous Windows 11 (Timeline utilisateur retirée).
        11 | 12 => format!("Systeme (type {t})"),
        n => format!("Type {n}"),
    }
}

/// AppId : liste JSON [{application, platform}] ; on préfère le chemin Win32 puis le paquet.
fn app_name(app_id: &str) -> String {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(app_id) else { return app_id.to_string() };
    let pick = |plat: &str| {
        list.iter().find(|e| e["platform"].as_str() == Some(plat)).and_then(|e| e["application"].as_str()).map(str::to_string)
    };
    pick("windows_win32").or_else(|| pick("x_exe_path")).or_else(|| pick("packageId")).or_else(|| pick("windows_universal"))
        .or_else(|| list.first().and_then(|e| e["application"].as_str()).map(str::to_string))
        .unwrap_or_default()
}

/// ClipboardPayload : [{"content": base64, "formatName": "Text"}].
fn clipboard_text(p: &str) -> String {
    use base64::Engine;
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str::<serde_json::Value>(p) else { return String::new() };
    list.iter()
        .filter(|e| e["formatName"].as_str().is_some_and(|f| f.eq_ignore_ascii_case("text")))
        .filter_map(|e| base64::engine::general_purpose::STANDARD.decode(e["content"].as_str()?).ok())
        .map(|b| String::from_utf8_lossy(&b).into_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

fn as_text(v: rusqlite::types::Value) -> String {
    match v {
        rusqlite::types::Value::Text(s) => s,
        rusqlite::types::Value::Blob(b) => String::from_utf8_lossy(&b).into_owned(),
        rusqlite::types::Value::Integer(n) => n.to_string(),
        rusqlite::types::Value::Real(f) => f.to_string(),
        rusqlite::types::Value::Null => String::new(),
    }
}

pub const NOTIF_CATEGORY: &str = "Notifications Windows";
const NOTIF_COLUMNS: &[&str] = &["Date", "Application", "Navigateur", "Texte", "Type", "Expiration", "Tag", "Groupe"];

/// Navigateur émetteur d'une notification, d'après l'identifiant de l'application.
fn notif_browser(app: &str) -> &'static str {
    let a = app.to_ascii_lowercase();
    [("msedge", "Microsoft Edge"), ("chrome", "Google Chrome"), ("firefox", "Mozilla Firefox"), ("308046b0af4a39cb", "Mozilla Firefox"),
     ("opera", "Opera"), ("brave", "Brave"), ("vivaldi", "Vivaldi")]
        .iter()
        .find(|(k, _)| a.contains(k))
        .map_or("", |(_, n)| n)
}

/// wpndatabase.db (Windows 10 / 11) : notifications affichées, dont celles des sites web
/// relayées par les navigateurs (texte du toast, application, date d'arrivée).
fn notifications(path: &Path) -> R<Vec<Category>> {
    let db = crate::db::ReadOnlyDb::open(path)?;
    if !db.table_names().contains("Notification") {
        return Err("Table Notification absente".into());
    }
    let has_handler = db.table_names().contains("NotificationHandler");
    let join = if has_handler { "LEFT JOIN NotificationHandler h ON h.RecordId = n.HandlerId" } else { "" };
    let app = if has_handler { "h.PrimaryId" } else { "n.HandlerId" };
    let sql = format!("SELECT n.ArrivalTime, {app}, n.Payload, n.Type, n.ExpiryTime, n.Tag, n.\"Group\" FROM Notification n {join} ORDER BY n.ArrivalTime DESC");
    let text_re = regex::Regex::new(r"(?s)<text[^>]*>(.*?)</text>").unwrap();
    let mut stmt = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
    let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    while let Some(r) = rows.next().map_err(|e| e.to_string())? {
        let v = |i: usize| r.get::<_, rusqlite::types::Value>(i).map(as_text).unwrap_or_default();
        let ft = |i: usize| r.get::<_, Option<i64>>(i).ok().flatten().and_then(crate::time::from_filetime);
        let payload = v(2);
        let texts: Vec<String> = text_re
            .captures_iter(&payload)
            .map(|c| c[1].replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'"))
            .filter(|t| !t.trim().is_empty())
            .collect();
        let app = v(1);
        out.push(row(NOTIF_COLUMNS, vec![
            Cell::opt_time(ft(0)),
            Cell::text(app.clone()),
            Cell::text(notif_browser(&app)),
            Cell::text(if texts.is_empty() { payload } else { texts.join(" — ") }),
            Cell::text(v(3)),
            Cell::opt_time(ft(4)),
            Cell::text(v(5)),
            Cell::text(v(6)),
        ]));
    }
    Ok(vec![Category::new(NOTIF_CATEGORY, NOTIF_COLUMNS, out)])
}

fn timeline(path: &Path) -> R<Vec<Category>> {
    let db = crate::db::ReadOnlyDb::open(path)?;
    let tables = db.table_names();
    let (mut acts, mut clips) = (Vec::new(), Vec::new());
    // ActivityOperation : opérations en attente d'envoi, dont des activités déjà retirées d'Activity.
    for table in ["Activity", "ActivityOperation"].into_iter().filter(|t| tables.contains(*t)) {
        let cols = db.columns(table);
        let mut stmt = db.conn.prepare(&format!("SELECT * FROM \"{table}\"")).map_err(|e| e.to_string())?;
        let names: Vec<String> = stmt.column_names().iter().map(|s| s.to_string()).collect();
        let mut rows = stmt.query([]).map_err(|e| e.to_string())?;
        while let Some(r) = rows.next().map_err(|e| e.to_string())? {
            let get = |c: &str| names.iter().position(|n| n == c).and_then(|i| r.get::<_, rusqlite::types::Value>(i).ok());
            let txt = |c: &str| get(c).map(as_text).unwrap_or_default();
            let int = |c: &str| match get(c) {
                Some(rusqlite::types::Value::Integer(n)) => Some(n),
                _ => None,
            };
            let payload: serde_json::Value = serde_json::from_str(&txt("Payload")).unwrap_or_default();
            let app = {
                let n = app_name(&txt("AppId"));
                if n.is_empty() { payload["appDisplayName"].as_str().unwrap_or("").to_string() } else { n }
            };
            let clip = if cols.contains("ClipboardPayload") { clipboard_text(&txt("ClipboardPayload")) } else { String::new() };
            if !clip.is_empty() {
                clips.push(row(CLIPBOARD_COLUMNS, vec![
                    Cell::text(clip), Cell::text(app.clone()), secs(int("StartTime").or(int("LastModifiedTime"))), secs(int("ExpirationTime")), Cell::text(table),
                ]));
            }
            let s = |k: &str| payload[k].as_str().unwrap_or("").to_string();
            acts.push(row(TIMELINE_COLUMNS, vec![
                Cell::text(app),
                Cell::text(int("ActivityType").map(activity_type).unwrap_or_default()),
                Cell::text(s("displayText")),
                Cell::text(s("description")),
                Cell::text(s("contentUri")),
                secs(int("StartTime")),
                secs(int("EndTime")),
                Cell::opt_int(payload["activeDurationSeconds"].as_i64()),
                secs(int("LastModifiedTime")),
                secs(int("ExpirationTime")),
                Cell::text(table),
            ]));
        }
    }
    Ok(vec![Category::new(CAT_TIMELINE, TIMELINE_COLUMNS, acts), Category::new(CAT_CLIPBOARD, CLIPBOARD_COLUMNS, clips)])
}

// --- Raccourcis LNK (MS-SHLLINK) ---------------------------------------------------

/// Contenu utile d'un raccourci.
#[derive(Default, Debug)]
pub(crate) struct Lnk {
    pub target: String,
    pub args: String,
    pub size: u32,
    pub created: u64,
    pub accessed: u64,
    pub written: u64,
    pub volume: String,
    pub machine: String,
    pub mac: String,
}

const LNK_HEAD: [u8; 20] = [0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46];

pub(crate) fn parse_lnk(b: &[u8]) -> Option<Lnk> {
    if b.get(..20)? != LNK_HEAD {
        return None;
    }
    let flags = u32_at(b, 0x14)?;
    let mut l = Lnk {
        created: u64_at(b, 0x1C)?,
        accessed: u64_at(b, 0x24)?,
        written: u64_at(b, 0x2C)?,
        size: u32_at(b, 0x34)?,
        ..Default::default()
    };
    let mut p = 0x4C;
    if flags & 0x01 != 0 {
        p += 2 + u16_at(b, p)? as usize;
    }
    if flags & 0x02 != 0 {
        // LinkInfo : volume + chemin local, ou partage réseau.
        let li = p;
        let size = u32_at(b, li)? as usize;
        let hsize = u32_at(b, li + 4)? as usize;
        let lflags = u32_at(b, li + 8)?;
        let suffix = if hsize >= 0x24 {
            wstr(b, li + u32_at(b, li + 32)? as usize)
        } else {
            cstr(b, li + u32_at(b, li + 24)? as usize)
        };
        if lflags & 1 != 0 {
            let vol = li + u32_at(b, li + 12)? as usize;
            let dtype = match u32_at(b, vol + 4).unwrap_or(0) {
                2 => "amovible",
                3 => "fixe",
                4 => "reseau",
                5 => "CD-ROM",
                _ => "inconnu",
            };
            let label = match u32_at(b, vol + 12) {
                Some(0x14) => wstr(b, vol + u32_at(b, vol + 16).unwrap_or(0) as usize),
                Some(o) => cstr(b, vol + o as usize),
                None => String::new(),
            };
            l.volume = format!("{dtype}, n° {:08X}{}", u32_at(b, vol + 8).unwrap_or(0), if label.is_empty() { String::new() } else { format!(", « {label} »") });
            let base = if hsize >= 0x24 && u32_at(b, li + 28).unwrap_or(0) != 0 {
                wstr(b, li + u32_at(b, li + 28)? as usize)
            } else {
                cstr(b, li + u32_at(b, li + 16)? as usize)
            };
            l.target = base + &suffix;
        } else if lflags & 2 != 0 {
            let net = li + u32_at(b, li + 20)? as usize;
            let share = cstr(b, net + u32_at(b, net + 8)? as usize);
            l.target = if suffix.is_empty() { share } else { format!("{share}\\{suffix}") };
        }
        p = li + size;
    }
    let unicode = flags & 0x80 != 0;
    let mut strings = Vec::new();
    for bit in [0x04, 0x08, 0x10, 0x20, 0x40] {
        if flags & bit == 0 {
            continue;
        }
        let n = u16_at(b, p)? as usize;
        let s = if unicode {
            let raw = b.get(p + 2..p + 2 + n * 2)?;
            p += 2 + n * 2;
            String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        } else {
            let raw = b.get(p + 2..p + 2 + n)?;
            p += 2 + n;
            raw.iter().map(|&c| c as char).collect()
        };
        strings.push((bit, s));
    }
    let get = |bit| strings.iter().find(|(b, _)| *b == bit).map(|(_, s)| s.clone()).unwrap_or_default();
    l.args = get(0x20);
    if l.target.is_empty() {
        // Pas de LinkInfo (cible sur un chemin relatif ou un élément du shell).
        l.target = get(0x08);
    }
    // Blocs supplémentaires : TrackerDataBlock (machine NetBIOS, MAC du droid).
    while let (Some(size), Some(sig)) = (u32_at(b, p), u32_at(b, p + 4)) {
        if size < 8 {
            break;
        }
        if sig == 0xA000_0003 && size >= 0x60 {
            l.machine = cstr(b.get(p + 16..p + 32).unwrap_or(&[]), 0);
            // ObjectID du droid (GUID v1) : nœud = adresse MAC, octets 10..16.
            if let Some(m) = b.get(p + 58..p + 64) {
                l.mac = m.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(":");
            }
        }
        p += size as usize;
    }
    Some(l)
}

pub const CAT_LNK: &str = "Fichiers ouverts (raccourcis LNK)";
pub const LNK_COLUMNS: &[&str] = &[
    "Cible", "Arguments", "Taille cible", "Cible creee le", "Cible modifiee le", "Cible accedee le", "Volume", "Machine",
    "Adresse MAC", "Raccourci", "Raccourci modifie le", "Utilisateur", "SHA-256 du raccourci",
];

fn lnk_row(l: Lnk, name: &str, mtime: Cell, user: &str, sha: &str) -> Row {
    row(LNK_COLUMNS, vec![
        Cell::text(l.target), Cell::text(l.args), Cell::Int(i64::from(l.size)), ft(l.created), ft(l.written), ft(l.accessed),
        Cell::text(l.volume), Cell::text(l.machine), Cell::text(l.mac), Cell::text(name), mtime, Cell::text(user), Cell::text(sha),
    ])
}

fn mtime_cell(p: &Path) -> Cell {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(Cell::Null, |d| Cell::Time(d.as_millis() as i64))
}

/// Dossier Recent : un raccourci par fichier ou dossier ouvert.
fn lnk_dir(dir: &Path) -> Vec<Category> {
    let user = user_of(dir);
    let rows = members(dir, "win_lnk_dir")
        .into_iter()
        .filter_map(|p| {
            let d = std::fs::read(&p).ok()?;
            Some(lnk_row(parse_lnk(&d)?, &file_name(&p), mtime_cell(&p), &user, &sha256_hex(&d)))
        })
        .collect();
    vec![Category::new(CAT_LNK, LNK_COLUMNS, rows)]
}

// --- Jump Lists -------------------------------------------------------------------

pub const CAT_JUMPLIST: &str = "Jump Lists (elements recents par application)";
pub const JL_COLUMNS: &[&str] = &[
    "Application", "Cible", "Arguments", "Dernier acces", "Acces", "Epingle", "Machine", "Cible modifiee le", "Volume", "Fichier", "Utilisateur",
];

/// AppID connus (nom du fichier de Jump List).
fn app_of_jumplist(file: &str) -> String {
    let id = file.split('.').next().unwrap_or("").to_lowercase();
    let known = match id.as_str() {
        "f01b4d95cf55d32a" => "Explorateur Windows",
        "5f7b5f1e01b83767" => "Accès rapide (Explorateur)",
        "9b9cdc69c1c24e2b" => "Bloc-notes (64 bits)",
        "918e0ecb43d17e23" => "Bloc-notes (32 bits)",
        "1bc392b8e104a00e" => "Connexion Bureau à distance",
        "7e4dca80246863e3" => "Panneau de configuration",
        "12dc1ea8e34b5a6" => "Paint",
        _ => "",
    };
    if known.is_empty() { id } else { format!("{known} ({id})") }
}

/// Entrée du DestList d'une Jump List automatique.
struct DlEntry {
    id: u64,
    at: u64,
    count: Option<u32>,
    pinned: bool,
    host: String,
    path: String,
}

/// DestList : dernier accès, nombre d'accès, épinglage, machine et chemin de chaque entrée.
/// Disposition relevée sur Windows 7 (v1) et Windows 11 (v6) : date à +100, épinglage à +108.
fn destlist(d: &[u8]) -> Vec<DlEntry> {
    let mut out = Vec::new();
    let version = u32_at(d, 0).unwrap_or(0);
    let count = u32_at(d, 4).unwrap_or(0).min(10_000);
    let mut p = 32;
    for _ in 0..count {
        let host = cstr(d.get(p + 72..p + 88).unwrap_or(&[]), 0);
        // Windows 10 / 11 : n° sur 4 octets, compteur à +116, longueur du chemin à +128.
        let (id, cnt, len_at) = if version >= 3 {
            (u32_at(d, p + 88).map(u64::from), u32_at(d, p + 116), p + 128)
        } else {
            (u64_at(d, p + 88), None, p + 112)
        };
        let (Some(id), Some(at), Some(pin), Some(len)) = (id, u64_at(d, p + 100), u32_at(d, p + 108), u16_at(d, len_at)) else { break };
        let len = len as usize;
        let Some(raw) = d.get(len_at + 2..len_at + 2 + len * 2) else { break };
        let path = String::from_utf16_lossy(&raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        out.push(DlEntry { id, at, count: cnt, pinned: pin != u32::MAX, host, path });
        p = len_at + 2 + len * 2 + if version >= 3 { 4 } else { 0 };
    }
    out
}

fn jl_row(app: &str, l: Lnk, at: Cell, n: Option<u32>, pinned: bool, host: String, file: &str, user: &str) -> Row {
    let machine = if host.is_empty() { l.machine.clone() } else { host };
    row(JL_COLUMNS, vec![
        Cell::text(app), Cell::text(l.target), Cell::text(l.args), at, Cell::opt_int(n.map(i64::from)),
        Cell::text(if pinned { "oui" } else { "" }), Cell::text(machine), ft(l.written), Cell::text(l.volume), Cell::text(file), Cell::text(user),
    ])
}

fn jumplists(dir: &Path, kind: &str) -> Vec<Category> {
    let user = user_of(dir);
    let mut rows = Vec::new();
    for p in members(dir, kind) {
        let file = file_name(&p);
        let app = app_of_jumplist(&file);
        let Ok(d) = std::fs::read(&p) else { continue };
        if kind == "win_jl_custom" {
            // CustomDestinations : raccourcis LNK mis bout à bout.
            let mut i = 0;
            while let Some(o) = d.get(i..).and_then(|s| s.windows(20).position(|w| w == LNK_HEAD)) {
                if let Some(l) = parse_lnk(&d[i + o..]) {
                    rows.push(jl_row(&app, l, Cell::Null, None, false, String::new(), &file, &user));
                }
                i += o + 20;
            }
            continue;
        }
        let Ok(mut cf) = cfb::CompoundFile::open(std::io::Cursor::new(d)) else { continue };
        let read = |cf: &mut cfb::CompoundFile<std::io::Cursor<Vec<u8>>>, name: &str| {
            let mut v = Vec::new();
            cf.open_stream(name).ok().and_then(|mut s| std::io::Read::read_to_end(&mut s, &mut v).ok()).map(|_| v)
        };
        let dl = read(&mut cf, "DestList").map(|d| destlist(&d)).unwrap_or_default();
        let names: Vec<String> = cf.read_root_storage().filter(|e| e.is_stream()).map(|e| e.name().to_string()).collect();
        for name in names.iter().filter(|n| *n != "DestList") {
            let Some(mut l) = read(&mut cf, name).and_then(|s| parse_lnk(&s)) else { continue };
            let meta = u64::from_str_radix(name, 16).ok().and_then(|id| dl.iter().find(|e| e.id == id));
            if l.target.is_empty() {
                // Cible « shell » sans chemin (ISO monté, dossier spécial) : chemin du DestList.
                l.target = meta.map(|e| e.path.clone()).unwrap_or_default();
            }
            let (at, n, pin, host) = meta.map_or((Cell::Null, None, false, String::new()), |e| (ft(e.at), e.count, e.pinned, e.host.clone()));
            rows.push(jl_row(&app, l, at, n, pin, host, &file, &user));
        }
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.get("Dernier acces").and_then(|c| c.time_ms()).unwrap_or(i64::MIN)));
    vec![Category::new(CAT_JUMPLIST, JL_COLUMNS, rows)]
}

// --- Prefetch ---------------------------------------------------------------------

/// Décompression Xpress Huffman (Prefetch « MAM » de Windows 8.1+) par ntdll.
/// shortcut: API Windows, donc Prefetch compressés illisibles ailleurs ; NavForensics ne cible que Windows.
#[cfg(windows)]
fn xpress_huff(src: &[u8], out_len: usize) -> Option<Vec<u8>> {
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetCompressionWorkSpaceSize(fmt: u16, ws: *mut u32, frag: *mut u32) -> i32;
        fn RtlDecompressBufferEx(fmt: u16, out: *mut u8, out_len: u32, src: *const u8, src_len: u32, fin: *mut u32, ws: *mut u8) -> i32;
    }
    const XPRESS_HUFF: u16 = 4;
    let (mut ws, mut frag, mut fin) = (0u32, 0u32, 0u32);
    let mut out = vec![0u8; out_len];
    unsafe {
        if RtlGetCompressionWorkSpaceSize(XPRESS_HUFF, &mut ws, &mut frag) != 0 {
            return None;
        }
        let mut work = vec![0u8; ws as usize];
        let st = RtlDecompressBufferEx(XPRESS_HUFF, out.as_mut_ptr(), out_len as u32, src.as_ptr(), src.len() as u32, &mut fin, work.as_mut_ptr());
        if st != 0 {
            return None;
        }
    }
    out.truncate(fin as usize);
    Some(out)
}

#[cfg(not(windows))]
fn xpress_huff(_: &[u8], _: usize) -> Option<Vec<u8>> {
    None
}

pub const CAT_PREFETCH: &str = "Programmes executes (Prefetch)";
pub const PREFETCH_COLUMNS: &[&str] = &[
    "Programme", "Executions", "Derniere execution", "Executions precedentes", "Fichiers utilisateur ouverts", "Fichiers charges", "Hash", "Fichier .pf",
];

pub(crate) struct Pf {
    pub exe: String,
    pub hash: u32,
    pub runs: Option<u32>,
    pub times: Vec<u64>,
    pub files: Vec<String>,
}

pub(crate) fn parse_prefetch(raw: &[u8]) -> Option<Pf> {
    let d = if raw.get(..4) == Some(b"MAM\x04") {
        // Taille annoncée par le fichier : un Prefetch réel fait moins de 1 Mo décompressé.
        xpress_huff(raw.get(8..)?, (u32_at(raw, 4)? as usize).min(16 << 20))?
    } else {
        raw.to_vec()
    };
    if d.get(4..8)? != b"SCCA" {
        return None;
    }
    let version = u32_at(&d, 0)?;
    let (times_at, ntimes, runs_at) = match version {
        17 => (0x78, 1, 0x90),
        23 => (0x80, 1, 0x98),
        26 => (0x80, 8, 0xD0),
        // Deux variantes Windows 10 : bloc d'informations de 224 ou 216 octets.
        30 | 31 => (0x80, 8, if u32_at(&d, 0x54)? == 0x128 { 0xC8 } else { 0xD0 }),
        _ => return None,
    };
    let times = (0..ntimes).filter_map(|i| u64_at(&d, times_at + i * 8)).filter(|&t| t != 0).collect();
    let (fo, fs) = (u32_at(&d, 0x64)? as usize, u32_at(&d, 0x68)? as usize);
    let names = d.get(fo..fo.saturating_add(fs)).unwrap_or(&[]);
    let files = String::from_utf16_lossy(&names.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>())
        .split('\0')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    Some(Pf { exe: wstr(&d.get(0x10..0x4C)?.to_vec(), 0), hash: u32_at(&d, 0x4C)?, runs: u32_at(&d, runs_at), times, files })
}

fn prefetch_dir(dir: &Path) -> Vec<Category> {
    let rows = members(dir, "win_prefetch")
        .into_iter()
        .filter_map(|p| {
            let pf = parse_prefetch(&std::fs::read(&p).ok()?)?;
            // Texte (plusieurs dates dans une cellule) : toujours en UTC.
            let earlier: Vec<String> = pf.times.iter().skip(1)
                .filter_map(|&t| crate::time::from_filetime(t as i64))
                .filter_map(chrono::DateTime::from_timestamp_millis)
                .map(|d| d.format("%d/%m/%Y %H:%M:%S UTC").to_string())
                .collect();
            // Documents de l'utilisateur chargés par le programme (hors AppData et bibliothèques).
            let user_files: Vec<&String> = pf.files.iter().filter(|f| {
                let u = f.to_uppercase();
                u.contains("\\USERS\\") && !u.contains("\\APPDATA\\") && !u.ends_with(".DLL")
            }).take(50).collect();
            Some(row(PREFETCH_COLUMNS, vec![
                Cell::text(pf.exe), Cell::opt_int(pf.runs.map(i64::from)), pf.times.first().map_or(Cell::Null, |&t| ft(t)),
                Cell::text(earlier.join(" | ")), Cell::text(user_files.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(" | ")),
                Cell::Int(pf.files.len() as i64), Cell::text(format!("{:08X}", pf.hash)), Cell::text(file_name(&p)),
            ]))
        })
        .collect();
    vec![Category::new(CAT_PREFETCH, PREFETCH_COLUMNS, rows)]
}

// --- Amcache ----------------------------------------------------------------------

pub const CAT_AMCACHE_FILES: &str = "Amcache - executables";
pub const CAT_AMCACHE_APPS: &str = "Amcache - applications installees";
pub const AMC_FILE_COLUMNS: &[&str] = &["Chemin", "Nom", "SHA-1", "Taille", "Editeur", "Produit", "Version", "Date de compilation", "Premiere trace (cle)"];
pub const AMC_APP_COLUMNS: &[&str] = &["Nom", "Editeur", "Version", "Installe le", "Dossier", "Source", "Cle modifiee le"];

fn amcache(path: &Path) -> R<Vec<Category>> {
    use crate::registry::{Hive, Key};
    let hive = Hive::parse(std::fs::read(path).map_err(|e| e.to_string())?)?;
    let root = hive.root();
    let sval = |k: &crate::registry::HKey, n: &str| k.value(n).map(|v| v.display()).unwrap_or_default();
    let sha1 = |s: String| s.strip_prefix("0000").map(str::to_string).unwrap_or(s);
    let mut files = Vec::new();
    // Windows 10+ : Root\InventoryApplicationFile.
    for k in root.sub(r"Root\InventoryApplicationFile").map(|k| k.subkeys()).unwrap_or_default() {
        let size = match k.value("Size") {
            Some(crate::registry::Val::U64(n)) => Cell::Int(n as i64),
            Some(crate::registry::Val::U32(n)) => Cell::Int(i64::from(n)),
            Some(v) => Cell::text(v.display()),
            None => Cell::Null,
        };
        files.push(row(AMC_FILE_COLUMNS, vec![
            Cell::text(sval(&k, "LowerCaseLongPath")), Cell::text(sval(&k, "Name")), Cell::text(sha1(sval(&k, "FileId"))), size,
            Cell::text(sval(&k, "Publisher")), Cell::text(sval(&k, "ProductName")), Cell::text(sval(&k, "Version")),
            Cell::text(sval(&k, "LinkDate")), k.mtime().map_or(Cell::Null, Cell::Time),
        ]));
    }
    // Windows 7 / 8 : Root\File\{volume}\{id} (15 = chemin, 101 = SHA-1).
    for vol in root.sub(r"Root\File").map(|k| k.subkeys()).unwrap_or_default() {
        for k in vol.subkeys() {
            let p = sval(&k, "15");
            files.push(row(AMC_FILE_COLUMNS, vec![
                Cell::text(p.clone()), Cell::text(p.rsplit('\\').next().unwrap_or("").to_string()), Cell::text(sha1(sval(&k, "101"))), Cell::Null,
                Cell::text(sval(&k, "1")), Cell::text(sval(&k, "0")), Cell::text(sval(&k, "5")), Cell::Null, k.mtime().map_or(Cell::Null, Cell::Time),
            ]));
        }
    }
    let apps = root
        .sub(r"Root\InventoryApplication")
        .map(|k| k.subkeys())
        .unwrap_or_default()
        .into_iter()
        .map(|k| row(AMC_APP_COLUMNS, vec![
            Cell::text(sval(&k, "Name")), Cell::text(sval(&k, "Publisher")), Cell::text(sval(&k, "Version")), Cell::text(sval(&k, "InstallDate")),
            Cell::text(sval(&k, "RootDirPath")), Cell::text(sval(&k, "Source")), k.mtime().map_or(Cell::Null, Cell::Time),
        ]))
        .collect();
    Ok(vec![Category::new(CAT_AMCACHE_FILES, AMC_FILE_COLUMNS, files), Category::new(CAT_AMCACHE_APPS, AMC_APP_COLUMNS, apps)])
}

// --- SRUM -------------------------------------------------------------------------

pub const CAT_SRUM_NET: &str = "SRUM - donnees reseau par application";
pub const CAT_SRUM_APP: &str = "SRUM - utilisation des applications";
pub const SRUM_NET_COLUMNS: &[&str] = &["Date", "Application", "Utilisateur (SID)", "Octets envoyes", "Octets recus", "Interface"];
pub const SRUM_APP_COLUMNS: &[&str] = &[
    "Date", "Application", "Utilisateur (SID)", "Octets lus (premier plan)", "Octets ecrits (premier plan)", "Octets lus (arriere-plan)", "Octets ecrits (arriere-plan)",
];
const SRUM_NET: &str = "{973F5D5C-1D90-4944-BE8E-24B94231A174}";
const SRUM_APP: &str = "{D10CA2FE-6FCF-4F6D-848E-B2E99266FA89}";

/// SID binaire → « S-1-5-21-… ».
fn sid(b: &[u8]) -> String {
    if b.len() < 8 {
        return String::new();
    }
    let auth = b[2..8].iter().fold(0u64, |a, &x| (a << 8) | u64::from(x));
    let subs = (0..b[1] as usize).filter_map(|i| u32_at(b, 8 + i * 4)).map(|v| format!("-{v}")).collect::<String>();
    format!("S-{}-{auth}{subs}", b[0])
}

fn srum(path: &Path) -> R<Vec<Category>> {
    use crate::ese::{col, count_val, decode};
    use ese_core::{EseDatabase, EseValue};
    let tmp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let copy = tmp.path().join("SRUDB.dat");
    std::fs::copy(path, &copy).map_err(|e| format!("Copie de SRUDB.dat impossible ({e}) : fichier verrouillé sur une machine active."))?;
    let db = EseDatabase::open(&copy).map_err(|e| format!("Ouverture ESE : {e}"))?;
    let ext = db.is_extended_format();
    // shortcut: ese-core ne décode le catalogue que des bases à grandes pages (WebCache) ;
    // SRUDB.dat (pages de 4 Kio) ressort sans colonnes. À lever avec un décodage du catalogue 4 Kio.
    if db.table_columns(SRUM_NET).map_or(true, |c| c.is_empty()) {
        return Err("SRUDB.dat trouvé, mais son format ESE (pages de 4 Kio) n'est pas encore lu par NavForensics : \
                    octets réseau par application non disponibles."
            .into());
    }
    let records = |table: &str| -> Vec<Vec<(String, EseValue)>> {
        let (Ok(cols), Ok(cur)) = (db.table_columns(table), db.table_records(table)) else { return vec![] };
        cur.filter_map(|r| r.ok()).filter_map(|(_, _, d)| decode(&d, &cols, ext)).collect()
    };
    // SruDbIdMapTable : index → chemin d'application (UTF-16) ou SID (IdType 3).
    let mut ids = std::collections::HashMap::new();
    for r in records("SruDbIdMapTable") {
        let (Some(idx), Some(EseValue::Binary(blob))) = (col(&r, "IdIndex").and_then(count_val), col(&r, "IdBlob")) else { continue };
        let ty = col(&r, "IdType").and_then(count_val).unwrap_or(0);
        ids.insert(idx, if ty == 3 { sid(blob) } else { crate::registry::utf16z(blob) });
    }
    let name = |r: &[(String, EseValue)], c: &str| col(r, c).and_then(count_val).map(|i| ids.get(&i).cloned().unwrap_or_else(|| format!("#{i}"))).unwrap_or_default();
    let date = |r: &[(String, EseValue)]| match col(r, "TimeStamp") {
        // Date OLE : jours depuis le 30/12/1899.
        Some(EseValue::DateTime(d)) => crate::time::guard(((d - 25569.0) * 86_400_000.0) as i64).map_or(Cell::Null, Cell::Time),
        _ => Cell::Null,
    };
    let num = |r: &[(String, EseValue)], c: &str| Cell::opt_int(col(r, c).and_then(count_val));
    let net = records(SRUM_NET)
        .iter()
        .map(|r| row(SRUM_NET_COLUMNS, vec![date(r), Cell::text(name(r, "AppId")), Cell::text(name(r, "UserId")), num(r, "BytesSent"), num(r, "BytesRecvd"), num(r, "InterfaceLuid")]))
        .collect();
    let app = records(SRUM_APP)
        .iter()
        .map(|r| row(SRUM_APP_COLUMNS, vec![
            date(r), Cell::text(name(r, "AppId")), Cell::text(name(r, "UserId")), num(r, "ForegroundBytesRead"), num(r, "ForegroundBytesWritten"),
            num(r, "BackgroundBytesRead"), num(r, "BackgroundBytesWritten"),
        ]))
        .collect();
    Ok(vec![Category::new(CAT_SRUM_NET, SRUM_NET_COLUMNS, net), Category::new(CAT_SRUM_APP, SRUM_APP_COLUMNS, app)])
}

// --- Collecte sur un volume ---------------------------------------------------------

fn find_dir(vol: &mut dyn VolumeFs, dir: &str, name: &str) -> Option<String> {
    // Racine du volume : « Users » et non « /Users » (chemin absolu de la machine pour LocalDir).
    let join = |n: String| if dir.is_empty() { n } else { format!("{dir}/{n}") };
    vol.list(dir).into_iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(name)).map(|e| join(e.name))
}

/// Copie `rel` sous `out` (chemin conservé) ; `push` : à charger ensuite.
fn copy(vol: &mut dyn VolumeFs, rel: &str, modified: Option<i64>, out: &Path, extracted: &mut Vec<PathBuf>, push: bool) {
    let Some(data) = vol.read(rel, crate::e01::MAX_FILE as u64) else { return };
    let dest = rel.split('/').filter_map(crate::e01::safe_name).fold(out.to_path_buf(), |p, s| p.join(s));
    if dest.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&dest, data).is_ok() {
        crate::p2p::set_mtime(&dest, modified);
        if push {
            extracted.push(dest);
        }
    }
}

/// Copie les membres d'un dossier chargé en bloc ; le dossier copié est à charger.
fn copy_dir(vol: &mut dyn VolumeFs, rel: &str, kind: &str, out: &Path, extracted: &mut Vec<PathBuf>) {
    let Some(ext) = member_ext(kind) else { return };
    let mut any = Vec::new();
    for f in vol.list(rel).into_iter().filter(|e| !e.is_dir && e.name.to_lowercase().ends_with(ext)) {
        copy(vol, &format!("{rel}/{}", f.name), f.modified, out, &mut any, true);
    }
    if let Some(dir) = any.first().and_then(|p| p.parent()) {
        extracted.push(dir.to_path_buf());
    }
}

/// Copie les traces d'activité Windows d'un volume (NTFS, FAT ou dossier) sous `out`.
pub fn collect(vol: &mut dyn VolumeFs, out: &Path, extracted: &mut Vec<PathBuf>) {
    if let Some(win) = find_dir(vol, "", "Windows") {
        if let Some(pf) = find_dir(vol, &win, "Prefetch") {
            copy_dir(vol, &pf, "win_prefetch", out, extracted);
        }
        let amc = find_dir(vol, &win, "AppCompat").and_then(|a| find_dir(vol, &a, "Programs"));
        let sru = find_dir(vol, &win, "System32").and_then(|s| find_dir(vol, &s, "sru"));
        for (dir, file) in [(amc, "amcache.hve"), (sru, "srudb.dat")] {
            let Some(dir) = dir else { continue };
            for f in vol.list(&dir).into_iter().filter(|e| !e.is_dir && e.name.eq_ignore_ascii_case(file)) {
                copy(vol, &format!("{dir}/{}", f.name), f.modified, out, extracted, true);
            }
        }
    }
    let Some(users) = ["Users", "Documents and Settings"].iter().find_map(|n| find_dir(vol, "", n)) else { return };
    for u in vol.list(&users).into_iter().filter(|u| u.is_dir) {
        if crate::cancel::requested() {
            return;
        }
        let home = format!("{users}/{}", u.name);
        // Recent et ses Jump Lists : AppData/Roaming/Microsoft/Windows/Recent.
        let recent = find_dir(vol, &home, "AppData")
            .and_then(|a| find_dir(vol, &a, "Roaming"))
            .and_then(|r| find_dir(vol, &r, "Microsoft"))
            .and_then(|m| find_dir(vol, &m, "Windows"))
            .and_then(|w| find_dir(vol, &w, "Recent"));
        if let Some(recent) = recent {
            copy_dir(vol, &recent, "win_lnk_dir", out, extracted);
            for (sub, kind) in [("AutomaticDestinations", "win_jl_auto"), ("CustomDestinations", "win_jl_custom")] {
                if let Some(d) = find_dir(vol, &recent, sub) {
                    copy_dir(vol, &d, kind, out, extracted);
                }
            }
        }
        // Notifications : AppData/Local/Microsoft/Windows/Notifications/wpndatabase.db (+ -wal).
        let notif = find_dir(vol, &home, "AppData")
            .and_then(|a| find_dir(vol, &a, "Local"))
            .and_then(|l| find_dir(vol, &l, "Microsoft"))
            .and_then(|m| find_dir(vol, &m, "Windows"))
            .and_then(|w| find_dir(vol, &w, "Notifications"));
        if let Some(dir) = notif {
            for f in vol.list(&dir).into_iter().filter(|e| !e.is_dir) {
                let n = f.name.to_lowercase();
                if n == "wpndatabase.db" || n == "wpndatabase.db-wal" {
                    copy(vol, &format!("{dir}/{}", f.name), f.modified, out, extracted, n.ends_with(".db"));
                }
            }
        }
        // Timeline : AppData/Local/ConnectedDevicesPlatform/<compte>/ActivitiesCache.db (+ -wal).
        let cdp = find_dir(vol, &home, "AppData").and_then(|a| find_dir(vol, &a, "Local")).and_then(|l| find_dir(vol, &l, "ConnectedDevicesPlatform"));
        if let Some(cdp) = cdp {
            for acct in vol.list(&cdp).into_iter().filter(|e| e.is_dir) {
                let dir = format!("{cdp}/{}", acct.name);
                for f in vol.list(&dir).into_iter().filter(|e| !e.is_dir) {
                    let n = f.name.to_lowercase();
                    if n == "activitiescache.db" || n == "activitiescache.db-wal" {
                        copy(vol, &format!("{dir}/{}", f.name), f.modified, out, extracted, n.ends_with(".db"));
                    }
                }
            }
        }
    }
}

/// Traces d'activité Windows de tous les volumes d'une image.
pub fn collect_image(image_path: &str, out: &Path, extracted: &mut Vec<PathBuf>, progress: &dyn Fn(&str)) {
    let Ok(vols) = crate::e01::volumes(image_path) else { return };
    for (label, mut v) in vols {
        progress(&format!("{label} — activité Windows…"));
        collect(&mut *v, &out.join("winact").join(label.replace('/', "-")), extracted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appid_et_presse_papiers() {
        let app = r#"[{"application":"Microsoft.Office.WINWORD.EXE.15","platform":"windows_win32"},{"application":"x","platform":"packageId"}]"#;
        assert_eq!(app_name(app), "Microsoft.Office.WINWORD.EXE.15");
        assert_eq!(app_name(r#"[{"application":"y","platform":"packageId"}]"#), "y");
        // « mot de passe » en base64
        assert_eq!(clipboard_text(r#"[{"content":"bW90IGRlIHBhc3Nl","formatName":"Text"}]"#), "mot de passe");
        assert_eq!(clipboard_text("pas du json"), "");
    }
}
