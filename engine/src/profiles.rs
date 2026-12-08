//! Comptes synchronisés et extensions installées, lus dans le profil.
//!
//! Les bases analysées se trouvent dans le dossier de profil du navigateur,
//! aux côtés de fichiers de configuration (`Preferences`, `extensions.json`,
//! dossier `Extensions/`, `prefs.js`…). Ce module remonte depuis le chemin
//! d'une base vers le profil, puis en extrait le compte de synchronisation et
//! la liste des extensions, en lecture seule.

use crate::model::{Artifact, Category, Cell, Row};
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const SYNC_COLUMNS: &[&str] = &["Navigateur", "Service", "Compte", "Détail", "Source"];
pub const EXT_COLUMNS: &[&str] =
    &["Navigateur", "Extension", "Version", "Permissions", "Identifiant"];

fn is_chromium(browser: &str) -> bool {
    matches!(
        browser,
        "Chrome" | "Edge" | "Brave" | "Opera" | "Vivaldi" | "Chromium" | "IE/Edge Legacy"
    )
}

/// Dossiers de profil distincts (un profil peut porter plusieurs bases).
fn profile_dirs(arts: &[Artifact]) -> Vec<(PathBuf, String)> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out = Vec::new();
    for art in arts {
        if let Some(dir) = Path::new(&art.path).parent() {
            let key = format!("{}|{}", dir.display(), art.browser);
            if seen.insert(key) {
                out.push((dir.to_path_buf(), art.browser.clone()));
            }
        }
    }
    out
}

fn read_json(path: &Path) -> Option<Value> {
    let data = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&data).ok()
}

// --- Comptes synchronisés --------------------------------------------------

pub fn build_sync_accounts(arts: &[Artifact]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (dir, browser) in profile_dirs(arts) {
        if is_chromium(&browser) {
            for name in ["Preferences", "Secure Preferences"] {
                let p = dir.join(name);
                if let Some(v) = read_json(&p) {
                    chromium_accounts(&v, &browser, &p.to_string_lossy(), &mut out, &mut seen);
                }
            }
        } else if crate::is_firefox_family(&browser) {
            firefox_accounts(&dir, &mut out, &mut seen);
        }
    }
    out
}

fn chromium_accounts(
    v: &Value,
    browser: &str,
    src: &str,
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
) {
    if let Some(arr) = v.get("account_info").and_then(|a| a.as_array()) {
        for acc in arr {
            let email = acc.get("email").and_then(|e| e.as_str()).unwrap_or("");
            if email.is_empty() {
                continue;
            }
            let name = acc
                .get("full_name")
                .and_then(|n| n.as_str())
                .unwrap_or("")
                .to_string();
            push_sync(out, seen, browser, "Synchronisation", email, &name, src);
        }
    }
}

fn firefox_accounts(
    dir: &Path,
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
) {
    // signedInUser.json
    let sju = dir.join("signedInUser.json");
    if let Some(v) = read_json(&sju) {
        let email = v
            .get("accountData")
            .and_then(|a| a.get("email"))
            .and_then(|e| e.as_str())
            .or_else(|| v.get("email").and_then(|e| e.as_str()))
            .unwrap_or("");
        if !email.is_empty() {
            push_sync(out, seen, "Firefox", "Firefox Sync", email, "", &sju.to_string_lossy());
        }
    }
    // prefs.js : user_pref("services.sync.username", "email");
    let prefs_path = dir.join("prefs.js");
    if let Ok(prefs) = std::fs::read_to_string(&prefs_path) {
        for line in prefs.lines() {
            if let Some(email) = pref_value(line, "services.sync.username") {
                push_sync(out, seen, "Firefox", "Firefox Sync", &email, "", &prefs_path.to_string_lossy());
            }
        }
    }
}

/// Extrait la valeur d'un `user_pref("<clé>", "<valeur>");`.
fn pref_value(line: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let rest = line.split_once(&needle)?.1;
    let start = rest.find('"')? + 1;
    let end = rest[start..].find('"')? + start;
    Some(rest[start..end].to_string())
}

#[allow(clippy::too_many_arguments)]
fn push_sync(
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
    browser: &str,
    service: &str,
    account: &str,
    detail: &str,
    src: &str,
) {
    if !seen.insert((browser.to_string(), account.to_string())) {
        return;
    }
    let mut r = Row::new();
    r.set("Navigateur", Cell::text(browser));
    r.set("Service", Cell::text(service));
    r.set("Compte", Cell::text(account));
    r.set("Détail", Cell::text(detail));
    r.set("Source", Cell::text(src));
    r.set("_chemin", Cell::text(src));
    out.push(r);
}

// --- Appareils synchronisés (Chromium « Sync Data/LevelDB ») ---------------

pub const SYNC_DEVICE_COLUMNS: &[&str] = &[
    "Navigateur", "Appareil", "Type", "Fabricant", "Modèle", "Agent de synchro",
    "Version Chrome", "Dernière mise à jour", "Identifiant", "Source",
];

enum Pv<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

/// Champs de premier niveau d'un message protobuf (varint et longueur).
fn proto_fields(d: &[u8]) -> Vec<(u64, Pv<'_>)> {
    use crate::leveldb::{slice, varint};
    let mut out = Vec::new();
    let mut p = 0;
    while p < d.len() {
        let Some(key) = varint(d, &mut p) else { break };
        match key & 7 {
            0 => match varint(d, &mut p) {
                Some(v) => out.push((key >> 3, Pv::Int(v))),
                None => break,
            },
            2 => match slice(d, &mut p) {
                Some(b) => out.push((key >> 3, Pv::Bytes(b))),
                None => break,
            },
            1 => p += 8,
            5 => p += 4,
            _ => break,
        }
    }
    out
}

/// Messages DeviceInfoSpecifics bruts du profil, avec leur source :
/// Chrome récent (`Sync Data/LevelDB`, clés `device_info-dt-*`) et ancien
/// Chrome (`Sync Data/SyncData.sqlite3`, table `metas`, champ 154522 de
/// EntitySpecifics).
fn device_info_blobs(dir: &Path) -> Vec<(Vec<u8>, String)> {
    let db = dir.join("Sync Data").join("LevelDB");
    let src = db.to_string_lossy().to_string();
    let mut out: Vec<(Vec<u8>, String)> = crate::leveldb::read_dir(&db)
        .into_iter()
        .filter(|(k, _)| k.starts_with(b"device_info-dt-"))
        .map(|(_, v)| (v, src.clone()))
        .collect();
    let old = dir.join("Sync Data").join("SyncData.sqlite3");
    if let Ok(db) = crate::db::ReadOnlyDb::open(&old) {
        let src = old.to_string_lossy().to_string();
        let blobs: Vec<Vec<u8>> = db
            .conn
            .prepare("SELECT specifics FROM metas")
            .and_then(|mut st| st.query_map([], |r| r.get::<_, Vec<u8>>(0))?.collect())
            .unwrap_or_default();
        for b in blobs {
            for (n, x) in proto_fields(&b) {
                if let (154522, Pv::Bytes(d)) = (n, x) {
                    out.push((d.to_vec(), src.clone()));
                }
            }
        }
    }
    out
}

/// Appareils déclarés sur le compte de synchronisation (DeviceInfoSpecifics :
/// 1 cache_guid, 2 client_name, 3 device_type, 4 sync_user_agent,
/// 5 chrome_version, 8 last_updated_timestamp (ms), 11 manufacturer, 12 model).
/// Numéros vérifiés sur un profil Edge réel (7 = signin_scoped_device_id).
pub fn build_sync_devices(arts: &[Artifact]) -> Vec<Row> {
    let mut best: std::collections::BTreeMap<(String, String), (i64, Row)> = Default::default();
    for (dir, browser) in profile_dirs(arts) {
        if !is_chromium(&browser) {
            continue;
        }
        for (v, src) in device_info_blobs(&dir) {
            let f = proto_fields(&v);
            let s = |n: u64| {
                f.iter()
                    .find_map(|(t, x)| match x {
                        Pv::Bytes(b) if *t == n => Some(String::from_utf8_lossy(b).into_owned()),
                        _ => None,
                    })
                    .unwrap_or_default()
            };
            let i = |n: u64| f.iter().find_map(|(t, x)| match x {
                Pv::Int(v) if *t == n => Some(*v),
                _ => None,
            });
            let (guid, name) = (s(1), s(2));
            if name.is_empty() {
                continue;
            }
            let kind = match i(3) {
                Some(1) => "Windows",
                Some(2) => "Mac",
                Some(3) => "Linux",
                Some(4) => "ChromeOS",
                Some(6) => "Téléphone",
                Some(7) => "Tablette",
                Some(_) => "Autre",
                None => "",
            };
            let ts = i(8).and_then(|t| crate::time::from_unix_ms(t as i64));
            let mut r = Row::new();
            r.set("Navigateur", Cell::text(&browser));
            r.set("Appareil", Cell::text(&name));
            r.set("Type", Cell::text(kind));
            r.set("Fabricant", Cell::text(s(11)));
            r.set("Modèle", Cell::text(s(12)));
            r.set("Agent de synchro", Cell::text(s(4)));
            r.set("Version Chrome", Cell::text(s(5)));
            r.set("Dernière mise à jour", ts.map(Cell::Time).unwrap_or(Cell::Null));
            r.set("Identifiant", Cell::text(&guid));
            r.set("Source", Cell::text(&src));
            r.set("_chemin", Cell::text(&src));
            // Plusieurs versions d'un même appareil : on garde la plus récente.
            let t = ts.unwrap_or(i64::MIN);
            let key = (browser.clone(), if guid.is_empty() { name.clone() } else { guid });
            if best.get(&key).is_none_or(|(old, _)| t >= *old) {
                best.insert(key, (t, r));
            }
        }
    }
    best.into_values().map(|(_, r)| r).collect()
}

/// cache_guid → nom d'appareil, lus dans les DeviceInfo de la synchronisation du profil.
fn device_names(dir: &Path) -> std::collections::HashMap<String, String> {
    let mut m = std::collections::HashMap::new();
    for (v, _) in device_info_blobs(dir) {
        let f = proto_fields(&v);
        let s = |n: u64| {
            f.iter().find_map(|(t, x)| match x {
                Pv::Bytes(b) if *t == n => Some(String::from_utf8_lossy(b).into_owned()),
                _ => None,
            })
        };
        if let (Some(guid), Some(name)) = (s(1), s(2)) {
            if !guid.is_empty() && !name.is_empty() {
                m.insert(guid, name);
            }
        }
    }
    m
}

/// Remplace, dans les visites synchronisées, le GUID de l'appareil d'origine par
/// « Nom — GUID » quand le profil déclare cet appareil (DeviceInfo). Le GUID reste
/// visible pour la traçabilité.
pub fn resolve_origin_devices(cats: &mut [Category], profile_dir: &Path) {
    let names = device_names(profile_dir);
    if !names.is_empty() {
        apply_device_names(cats, &names);
    }
}

fn apply_device_names(cats: &mut [Category], names: &std::collections::HashMap<String, String>) {
    for cat in cats.iter_mut().filter(|c| c.name == "Visites") {
        for r in &mut cat.rows {
            let Some(guid) = r
                .get("Appareil d'origine (GUID)")
                .map(|c| c.as_search())
                .filter(|g| !g.is_empty())
            else {
                continue;
            };
            if let Some(name) = names.get(&guid) {
                r.set("Appareil d'origine (GUID)", Cell::text(&format!("{name} — {guid}")));
            }
        }
    }
}

// --- Appareils Cast découverts (extension Chrome Media Router) ---------------

pub const CAST_COLUMNS: &[&str] =
    &["Navigateur", "Appareil", "Modèle", "Adresse IP", "Réseau", "Clé", "Source"];

/// Chrome Media Router (stable) et sa variante de développement.
const MEDIA_ROUTER_IDS: &[&str] = &["pkedcjkdefgpdelpbcmbmeomcjbeemfm", "enhhojjnijigcajfphajepfemndkmdlo"];

/// Valeur Local Storage : 0x00 = UTF-16LE, 0x01 = Latin-1 ; sinon UTF-8.
fn ls_text(v: &[u8]) -> String {
    match v.first() {
        Some(0) => {
            let u: Vec<u16> = v[1..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
            String::from_utf16_lossy(&u)
        }
        Some(1) => v[1..].iter().map(|&b| b as char).collect(),
        _ => String::from_utf8_lossy(v).into_owned(),
    }
}

/// Parcourt le JSON à la recherche d'objets portant une IP ou un modèle ;
/// le nom de réseau peut être porté par un objet parent. Résultat :
/// [nom, modèle, ip, réseau].
fn cast_walk(v: &Value, net: &str, hits: &mut Vec<[String; 4]>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| cast_walk(x, net, hits)),
        Value::Object(m) => {
            let get = |pred: &dyn Fn(&str) -> bool| {
                m.iter()
                    .find(|(k, x)| x.is_string() && pred(&k.to_ascii_lowercase()))
                    .and_then(|(_, x)| x.as_str())
                    .unwrap_or("")
                    .to_string()
            };
            let here = get(&|k| k.contains("network") || k.contains("ssid") || k == "wifi");
            let net = if here.is_empty() { net.to_string() } else { here };
            let ip = get(&|k| matches!(k, "ip" | "host" | "address") || k.contains("ipaddress") || k.contains("ip_address"));
            let model = get(&|k| k.contains("model"));
            if !ip.is_empty() || !model.is_empty() {
                let name = get(&|k| {
                    matches!(k, "name" | "friendlyname" | "friendly_name" | "devicename" | "receivername")
                });
                hits.push([name, model, ip, net.clone()]);
            }
            m.values().for_each(|x| cast_walk(x, &net, hits));
        }
        // JSON sérialisé dans une chaîne.
        Value::String(s) if s.starts_with('{') || s.starts_with('[') => {
            if let Ok(inner) = serde_json::from_str::<Value>(s) {
                cast_walk(&inner, net, hits);
            }
        }
        _ => {}
    }
}

/// (clé, valeur texte, source) stockées par l'extension Media Router :
/// Local Storage leveldb (clés « _<origine>\0<encodage><clé> »),
/// chrome.storage (Local Extension Settings) et, pour les anciens Chrome,
/// `Local Storage/chrome-extension_<id>_0.localstorage` (SQLite, UTF-16LE).
/// Les données utiles sont sous les clés `mr.temp.*` / `mr.persistent.*` (JSON).
fn media_router_values(dir: &Path) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let ls = dir.join("Local Storage").join("leveldb");
    let src = ls.to_string_lossy().to_string();
    for (k, v) in crate::leveldb::read_dir(&ls) {
        let key = String::from_utf8_lossy(&k).into_owned();
        if MEDIA_ROUTER_IDS.iter().any(|id| key.contains(id)) {
            let name = key.rsplit('\0').next().unwrap_or(&key).trim_start_matches('\u{1}').to_string();
            out.push((name, ls_text(&v), src.clone()));
        }
    }
    for id in MEDIA_ROUTER_IDS {
        let d = dir.join("Local Extension Settings").join(id);
        let src = d.to_string_lossy().to_string();
        for (k, v) in crate::leveldb::read_dir(&d) {
            out.push((String::from_utf8_lossy(&k).into_owned(), String::from_utf8_lossy(&v).into_owned(), src.clone()));
        }
        let old = dir.join("Local Storage").join(format!("chrome-extension_{id}_0.localstorage"));
        if let Ok(db) = crate::db::ReadOnlyDb::open(&old) {
            let src = old.to_string_lossy().to_string();
            let rows: Vec<(String, Vec<u8>)> = db
                .conn
                .prepare("SELECT key, value FROM ItemTable")
                .and_then(|mut st| st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect())
                .unwrap_or_default();
            for (k, v) in rows {
                let u: Vec<u16> = v.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                out.push((k, String::from_utf16_lossy(&u), src.clone()));
            }
        }
    }
    out
}

/// Appareils de diffusion (Chromecast, TV…) mémorisés par l'extension Media
/// Router : Local Storage (leveldb ou SQLite ancien) et chrome.storage.
pub fn build_cast_devices(arts: &[Artifact]) -> Vec<Row> {
    let ipv4 = regex::Regex::new(r"\b(?:25[0-5]|2[0-4]\d|1?\d?\d)(?:\.(?:25[0-5]|2[0-4]\d|1?\d?\d)){3}\b").unwrap();
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (dir, browser) in profile_dirs(arts) {
        if !is_chromium(&browser) {
            continue;
        }
        {
            for (key_name, text, src) in media_router_values(&dir) {
                let mut hits = Vec::new();
                if let Ok(j) = serde_json::from_str::<Value>(&text) {
                    cast_walk(&j, "", &mut hits);
                }
                // Repli : IP visibles hors JSON structuré reconnu.
                for m in ipv4.find_iter(&text) {
                    if !hits.iter().any(|h| h[2].contains(m.as_str())) {
                        hits.push([String::new(), String::new(), m.as_str().to_string(), String::new()]);
                    }
                }
                for [name, model, ip, net] in hits {
                    if !seen.insert(format!("{browser}|{name}|{model}|{ip}|{net}")) {
                        continue;
                    }
                    let mut r = Row::new();
                    r.set("Navigateur", Cell::text(&browser));
                    r.set("Appareil", Cell::text(name));
                    r.set("Modèle", Cell::text(model));
                    r.set("Adresse IP", Cell::text(ip));
                    r.set("Réseau", Cell::text(net));
                    r.set("Clé", Cell::text(&key_name));
                    r.set("Source", Cell::text(&src));
                    r.set("_chemin", Cell::text(&src));
                    out.push(r);
                }
            }
        }
    }
    out
}

// --- Extensions ------------------------------------------------------------

pub fn build_extensions(arts: &[Artifact]) -> Vec<Row> {
    let mut out = Vec::new();
    let mut seen: HashSet<(String, String)> = HashSet::new();
    for (dir, browser) in profile_dirs(arts) {
        if is_chromium(&browser) {
            chromium_extensions(&dir, &browser, &mut out, &mut seen);
        } else if crate::is_firefox_family(&browser) {
            firefox_extensions(&dir, &mut out, &mut seen);
        }
    }
    out
}

fn chromium_extensions(
    dir: &Path,
    browser: &str,
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
) {
    let ext_dir = dir.join("Extensions");
    let ids = match std::fs::read_dir(&ext_dir) {
        Ok(d) => d,
        Err(_) => return,
    };
    for id_entry in ids.flatten() {
        let id = id_entry.file_name().to_string_lossy().to_string();
        let vers = match std::fs::read_dir(id_entry.path()) {
            Ok(d) => d,
            Err(_) => continue,
        };
        for ver_entry in vers.flatten() {
            let manifest = ver_entry.path().join("manifest.json");
            if let Some(v) = read_json(&manifest) {
                let raw_name = v.get("name").and_then(|n| n.as_str()).unwrap_or("");
                let name = if raw_name.is_empty() || raw_name.starts_with("__MSG_") {
                    format!("(id {id})")
                } else {
                    raw_name.to_string()
                };
                let version = v.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string();
                let perms = collect_perms(&v);
                push_ext(out, seen, browser, &name, &version, &perms, &id, &manifest.to_string_lossy());
            }
        }
    }
}

fn collect_perms(v: &Value) -> String {
    let mut perms: Vec<String> = Vec::new();
    for key in ["permissions", "optional_permissions", "host_permissions"] {
        if let Some(arr) = v.get(key).and_then(|a| a.as_array()) {
            for p in arr {
                if let Some(s) = p.as_str() {
                    perms.push(s.to_string());
                }
            }
        }
    }
    perms.join(", ")
}

fn firefox_extensions(
    dir: &Path,
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
) {
    let ext_json = dir.join("extensions.json");
    let v = match read_json(&ext_json) {
        Some(v) => v,
        None => return,
    };
    let ext_json_s = ext_json.to_string_lossy().to_string();
    let addons = match v.get("addons").and_then(|a| a.as_array()) {
        Some(a) => a,
        None => return,
    };
    for a in addons {
        // Ignore les composants internes du navigateur.
        if a.get("location").and_then(|l| l.as_str()) == Some("app-builtin") {
            continue;
        }
        let name = a
            .get("defaultLocale")
            .and_then(|d| d.get("name"))
            .and_then(|n| n.as_str())
            .unwrap_or("")
            .to_string();
        if name.is_empty() {
            continue;
        }
        let version = a.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let id = a.get("id").and_then(|x| x.as_str()).unwrap_or("").to_string();
        let perms = a
            .get("userPermissions")
            .and_then(|p| p.get("permissions"))
            .and_then(|p| p.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        push_ext(out, seen, "Firefox", &name, &version, &perms, &id, &ext_json_s);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_ext(
    out: &mut Vec<Row>,
    seen: &mut HashSet<(String, String)>,
    browser: &str,
    name: &str,
    version: &str,
    perms: &str,
    id: &str,
    chemin: &str,
) {
    if !seen.insert((browser.to_string(), id.to_string())) {
        return;
    }
    let mut r = Row::new();
    r.set("Navigateur", Cell::text(browser));
    r.set("Extension", Cell::text(name));
    r.set("Version", Cell::text(version));
    r.set("Permissions", Cell::text(perms));
    r.set("Identifiant", Cell::text(id));
    r.set("_chemin", Cell::text(chemin));
    out.push(r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_guid_replaced_by_device_name() {
        let mut r = Row::new();
        r.set("Appareil d'origine (GUID)", Cell::text("Zm9vYmFy"));
        let mut r2 = Row::new();
        r2.set("Appareil d'origine (GUID)", Cell::text("inconnu"));
        let mut cats = vec![Category::new(
            "Visites",
            &["Appareil d'origine (GUID)"],
            vec![r, r2],
        )];
        let names = [("Zm9vYmFy".to_string(), "Pixel 7".to_string())].into_iter().collect();
        apply_device_names(&mut cats, &names);
        assert_eq!(cats[0].rows[0].get("Appareil d'origine (GUID)").unwrap().as_search(), "Pixel 7 — Zm9vYmFy");
        assert_eq!(cats[0].rows[1].get("Appareil d'origine (GUID)").unwrap().as_search(), "inconnu");
    }

    #[test]
    fn cast_walk_inherits_network() {
        let j: Value = serde_json::from_str(
            r#"{"networkName":"Maison-5G","sinks":[{"friendlyName":"Salon","modelName":"Chromecast","ipAddress":"192.168.1.20"}]}"#,
        )
        .unwrap();
        let mut hits = Vec::new();
        cast_walk(&j, "", &mut hits);
        assert_eq!(hits, vec![["Salon", "Chromecast", "192.168.1.20", "Maison-5G"].map(String::from)]);
    }

    #[test]
    fn cast_from_old_chrome_localstorage() {
        // Structure DIAL de mr.dial.DeviceDescriptionService (source Media Router).
        let tmp = tempfile::TempDir::new().unwrap();
        let ls = tmp.path().join("Local Storage");
        std::fs::create_dir_all(&ls).unwrap();
        let db = rusqlite::Connection::open(ls.join("chrome-extension_pkedcjkdefgpdelpbcmbmeomcjbeemfm_0.localstorage")).unwrap();
        db.execute("CREATE TABLE ItemTable (key TEXT, value BLOB)", []).unwrap();
        let json = r#"[["dev1",{"friendlyName":"TV Salon","ipAddress":"192.168.0.42","modelName":"Eureka Dongle","uniqueId":"uuid:1"}]]"#;
        let blob: Vec<u8> = json.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        db.execute("INSERT INTO ItemTable VALUES ('mr.temp.mr.dial.DeviceDescriptionService', ?1)", [blob]).unwrap();
        drop(db);
        let art = Artifact {
            evidence: String::new(),
            path: tmp.path().join("History").to_string_lossy().into(),
            sha256: String::new(),
            browser: "Chrome".into(),
            kind: String::new(),
            categories: vec![],
            notes: vec![],
        };
        let rows = build_cast_devices(&[art]);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("Appareil").unwrap().as_search(), "TV Salon");
        assert_eq!(rows[0].get("Modèle").unwrap().as_search(), "Eureka Dongle");
        assert_eq!(rows[0].get("Adresse IP").unwrap().as_search(), "192.168.0.42");
    }

    #[test]
    fn proto_device_info() {
        // 2: "Pixel 7", 3: 6 (téléphone), 8: 1700000000000
        let mut d = vec![0x12, 7];
        d.extend_from_slice(b"Pixel 7");
        d.extend_from_slice(&[0x18, 6, 0x40, 0x80, 0xd0, 0x95, 0xff, 0xbc, 0x31]);
        let f = proto_fields(&d);
        assert!(matches!(f[0], (2, Pv::Bytes(b"Pixel 7"))));
        assert!(matches!(f[1], (3, Pv::Int(6))));
        assert!(matches!(f[2], (8, Pv::Int(1_700_000_000_000))));
    }
}
