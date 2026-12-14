//! Artefacts de profil complémentaires : DIPS et Media History (Chromium), WebAssistDatabase
//! (Edge), TransportSecurity et Network Persistent State (Chromium), cookies, onglets iCloud
//! et onglets fermés de Safari.

use crate::db::ReadOnlyDb;
use crate::model::{Category, Cell, Row};
use crate::time::{from_safari, from_unix_ms, from_unix_s, from_webkit};
use std::collections::HashMap;
use std::path::Path;

type R<T> = Result<T, String>;

/// Horodatage d'unité incertaine, deviné par l'ordre de grandeur (dates 1990-2100) :
/// µs depuis 1601 (WebKit), µs / ms / s Unix, s depuis 1601.
pub(crate) fn guess_time(v: i64) -> Option<i64> {
    match v {
        v if v > 10_000_000_000_000_000 => from_webkit(v),
        v if v > 100_000_000_000_000 => from_unix_ms(v / 1000),
        v if v > 100_000_000_000 => from_unix_ms(v),
        v if v > 10_000_000_000 => from_unix_s(v - 11_644_473_600),
        v => from_unix_s(v),
    }
}

/// Lignes d'une requête : `cols` = (expression SQL, colonne affichée, est une date).
fn query(db: &ReadOnlyDb, from: &str, cols: &[(String, &str, bool)], order: &str) -> Vec<Row> {
    let sel: Vec<&str> = cols.iter().map(|c| c.0.as_str()).collect();
    let sql = format!("SELECT {} FROM {from} {order}", sel.join(", "));
    let Ok(mut st) = db.conn.prepare(&sql) else { return vec![] };
    let res = st.query_map([], |r| {
        let mut row = Row::new();
        for (i, (_, name, is_time)) in cols.iter().enumerate() {
            let v: rusqlite::types::Value = r.get(i)?;
            let cell = match v {
                rusqlite::types::Value::Integer(n) if *is_time => Cell::opt_time(guess_time(n).filter(|_| n != 0)),
                rusqlite::types::Value::Real(f) if *is_time => Cell::opt_time(guess_time(f as i64)),
                rusqlite::types::Value::Integer(n) => Cell::Int(n),
                rusqlite::types::Value::Real(f) => Cell::text(f.to_string()),
                rusqlite::types::Value::Text(s) if !s.is_empty() => Cell::text(s),
                _ => Cell::Null,
            };
            row.set(*name, cell);
        }
        Ok(row)
    });
    res.map(|it| it.flatten().collect()).unwrap_or_default()
}

/// (colonne SQL si présente, libellé, date) ; les colonnes absentes du schéma sont omises.
fn present(db: &ReadOnlyDb, table: &str, alias: &str, want: &[(&str, &'static str, bool)]) -> Vec<(String, &'static str, bool)> {
    let c = db.columns(table);
    want.iter().filter(|w| c.contains(w.0)).map(|w| (format!("{alias}.\"{}\"", w.0), w.1, w.2)).collect()
}

fn cat(name: &str, cols: &[(String, &str, bool)], rows: Vec<Row>) -> Option<Category> {
    let names: Vec<&str> = cols.iter().map(|c| c.1).collect();
    (!rows.is_empty()).then(|| Category::new(name, &names, rows))
}

// --- DIPS (Chromium) -------------------------------------------------------------------

pub fn is_dips(db: &ReadOnlyDb) -> bool {
    db.table_names().contains("bounces") && db.columns("bounces").contains("site")
}

/// Base DIPS : première et dernière interaction de l'utilisateur par site, conservées
/// indépendamment de l'historique (non vidées avec lui).
pub fn chromium_dips(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let cols = present(db, "bounces", "b", &[
        ("site", "Site", false),
        // Noms actuels (Chromium 2026), puis anciens.
        ("first_user_activation_time", "Premiere interaction", true),
        ("last_user_activation_time", "Derniere interaction", true),
        ("first_bounce_time", "Premier rebond", true),
        ("last_bounce_time", "Dernier rebond", true),
        ("first_user_interaction_time", "Premiere interaction", true),
        ("last_user_interaction_time", "Derniere interaction", true),
        ("first_site_storage_time", "Premier stockage", true),
        ("last_site_storage_time", "Dernier stockage", true),
        ("first_stateful_bounce_time", "Premier rebond", true),
        ("last_stateful_bounce_time", "Dernier rebond", true),
        ("first_web_authn_assertion_time", "Premiere connexion WebAuthn", true),
        ("last_web_authn_assertion_time", "Derniere connexion WebAuthn", true),
    ]);
    let mut out: Vec<Category> = cat("Interactions par site (DIPS)", &cols, query(db, "bounces b", &cols, "ORDER BY 1")).into_iter().collect();
    if db.table_names().contains("popups") {
        let pc = present(db, "popups", "p", &[
            ("opener_site", "Site ouvrant", false),
            ("popup_site", "Fenetre ouverte", false),
            ("last_popup_time", "Derniere ouverture", true),
        ]);
        out.extend(cat("Fenetres ouvertes par site (DIPS)", &pc, query(db, "popups p", &pc, "ORDER BY 3 DESC")));
    }
    Ok(out)
}

// --- Media History (Chromium) ------------------------------------------------------------

pub fn is_media_history(db: &ReadOnlyDb) -> bool {
    let t = db.table_names();
    t.contains("playbackSession") || (t.contains("playback") && t.contains("origin"))
}

/// Médias lus : sessions (titre, artiste, album, durée, position) et temps de visionnage.
pub fn chromium_media_history(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let mut out = Vec::new();
    let t = db.table_names();
    if t.contains("playbackSession") {
        let mut cols = present(db, "playbackSession", "s", &[
            ("last_updated_time_s", "Date", true),
            ("url", "URL", false),
            ("title", "Titre", false),
            ("artist", "Artiste", false),
            ("album", "Album", false),
            ("source_title", "Source", false),
        ]);
        let c = db.columns("playbackSession");
        for (col, label) in [("duration_ms", "Duree (s)"), ("position_ms", "Position (s)")] {
            if c.contains(col) {
                cols.push((format!("s.\"{col}\" / 1000"), label, false));
            }
        }
        out.extend(cat("Medias lus (sessions)", &cols, query(db, "playbackSession s", &cols, "ORDER BY 1 DESC")));
    }
    if t.contains("playback") {
        let cols = present(db, "playback", "p", &[
            ("last_updated_time_s", "Date", true),
            ("url", "URL", false),
            ("watch_time_s", "Temps regarde (s)", false),
            ("has_video", "Video", false),
            ("has_audio", "Audio", false),
        ]);
        out.extend(cat("Medias lus (temps de visionnage)", &cols, query(db, "playback p", &cols, "ORDER BY 1 DESC")));
    }
    Ok(out)
}

// --- WebAssistDatabase (Edge) ------------------------------------------------------------

pub fn is_webassist(db: &ReadOnlyDb) -> bool {
    db.table_names().contains("navigation_history") && db.columns("navigation_history").contains("url")
}

/// Historique propre à Edge (« WebAssistDatabase ») : souvent conservé après l'effacement
/// de l'historique principal.
pub fn edge_webassist(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let cols = present(db, "navigation_history", "n", &[
        ("last_visited_time", "Derniere visite", true),
        ("url", "URL", false),
        ("title", "Titre", false),
        ("num_visits", "Visites", false),
    ]);
    Ok(cat("Historique Edge (WebAssistDatabase)", &cols, query(db, "navigation_history n", &cols, "ORDER BY 1 DESC")).into_iter().collect())
}

// --- Collections (Edge) ----------------------------------------------------------------

pub fn is_edge_collections(db: &ReadOnlyDb) -> bool {
    let t = db.table_names();
    t.contains("collections") && t.contains("items") && t.contains("collections_items_relationship")
}

/// Collections Edge (`Collections/collectionsSQLite`) : pages mises de côté par l'utilisateur,
/// rangées dans des collections nommées ; l'URL est dans le JSON `source` de l'élément.
pub fn edge_collections(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let ic = db.columns("items");
    let col = |n: &str| if ic.contains(n) { format!("i.\"{n}\"") } else { "NULL".into() };
    let sql = format!(
        "SELECT c.title, {}, {}, {}, {}, {} FROM items i \
         LEFT JOIN collections_items_relationship r ON r.item_id=i.id \
         LEFT JOIN collections c ON c.id=r.parent_id ORDER BY 4 DESC",
        col("title"), col("source"), col("date_created"), col("date_modified"), col("type")
    );
    let mut st = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            let text = |i: usize| -> rusqlite::Result<Option<String>> {
                Ok(match r.get::<_, rusqlite::types::Value>(i)? {
                    rusqlite::types::Value::Text(s) => Some(s),
                    rusqlite::types::Value::Blob(b) => Some(String::from_utf8_lossy(&b).into_owned()),
                    _ => None,
                })
            };
            Ok((text(0)?, text(1)?, text(2)?, r.get::<_, Option<f64>>(3)?, r.get::<_, Option<f64>>(4)?, text(5)?))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (coll, title, source, created, modified, kind) in rows.flatten() {
        let url = source
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|j| j["url"].as_str().map(str::to_string));
        let mut row = Row::new();
        row.set("Collection", Cell::opt_text(coll));
        row.set("Titre", Cell::opt_text(title));
        row.set("URL", Cell::opt_text(url));
        row.set("Ajoute", Cell::opt_time(created.and_then(|v| guess_time(v as i64))));
        row.set("Modifie", Cell::opt_time(modified.and_then(|v| guess_time(v as i64))));
        row.set("Type", Cell::opt_text(kind));
        out.push(row);
    }
    Ok(vec![Category::new("Collections Edge", &["Collection", "Titre", "URL", "Ajoute", "Modifie", "Type"], out)])
}

// --- TransportSecurity / Network Persistent State (Chromium) ---------------------------------

/// Empreinte Chromium d'un hôte : SHA-256 du nom au format DNS (étiquettes préfixées par
/// leur longueur, minuscules, octet nul final), en base64.
pub fn hsts_hash(host: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut wire = Vec::new();
    for label in host.trim_end_matches('.').to_ascii_lowercase().split('.').filter(|l| !l.is_empty()) {
        wire.push(label.len().min(63) as u8);
        wire.extend_from_slice(label.as_bytes());
    }
    wire.push(0);
    crate::views::b64_encode(&Sha256::digest(&wire))
}

/// Hôtes connus du même profil (historique, cookies, favicons, serveurs contactés) :
/// permettent de nommer les empreintes HSTS.
fn profile_hosts(profile: &Path) -> HashMap<String, String> {
    let mut map = HashMap::new();
    let sources = [
        ("History", "SELECT url FROM urls"),
        ("Favicons", "SELECT page_url FROM icon_mapping"),
        ("Cookies", "SELECT host_key FROM cookies"),
        ("Cookies-Network", "SELECT host_key FROM cookies"),
        ("Network/Cookies", "SELECT host_key FROM cookies"),
    ];
    let mut all: Vec<String> = Vec::new();
    for (file, sql) in sources {
        let Ok(db) = ReadOnlyDb::open(&profile.join(file)) else { continue };
        let Ok(mut st) = db.conn.prepare(sql) else { continue };
        let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) else { continue };
        all.extend(rows.flatten());
    }
    for f in ["Network Persistent State", "Network/Network Persistent State"] {
        if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&std::fs::read(profile.join(f)).unwrap_or_default()) {
            if let Some(list) = v["net"]["http_server_properties"]["servers"].as_array() {
                all.extend(list.iter().filter_map(|s| s["server"].as_str().map(str::to_string)));
            }
        }
    }
    {
        for v in all {
            let host = crate::views::host_of(&v);
            let host = if host.is_empty() { v.trim_start_matches('.').to_string() } else { host };
            let mut h = host.as_str();
            // Domaine et domaines parents (« includeSubdomains » est posé sur le parent).
            loop {
                map.entry(hsts_hash(h)).or_insert_with(|| h.to_string());
                match h.split_once('.') {
                    Some((_, rest)) if rest.contains('.') => h = rest,
                    _ => break,
                }
            }
        }
    }
    map
}

/// Dossier de profil d'un fichier (les fichiers réseau récents sont sous `Network/`).
fn profile_dir(path: &Path) -> &Path {
    let dir = path.parent().unwrap_or(Path::new("."));
    if dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Network")) {
        dir.parent().unwrap_or(dir)
    } else {
        dir
    }
}

/// `TransportSecurity` : sites HTTPS mémorisés (hôte haché, nommé quand le profil le connaît).
pub fn chromium_transport_security(path: &Path) -> R<Vec<Category>> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let names = profile_hosts(profile_dir(path));
    // Format 2 : liste « sts » ; format ancien : objet indexé par l'empreinte.
    let entries: Vec<(String, &serde_json::Value)> = match &v["sts"] {
        serde_json::Value::Array(a) => a.iter().map(|e| (e["host"].as_str().unwrap_or("").to_string(), e)).collect(),
        _ => v.as_object().map(|o| o.iter().filter(|(_, e)| e.is_object()).map(|(k, e)| (k.clone(), e)).collect()).unwrap_or_default(),
    };
    let rows: Vec<Row> = entries
        .into_iter()
        .map(|(hash, e)| {
            let mut r = Row::new();
            let named = names.get(&hash).cloned();
            r.set("Hote", Cell::text(named.clone().unwrap_or_else(|| format!("(empreinte) {hash}"))));
            r.set("Type", Cell::text(if named.is_some() { "HSTS (Chromium)" } else { "HSTS (Chromium, hote non retrouve)" }));
            let t = e["sts_observed"].as_f64().map(|s| (s * 1000.0) as i64).and_then(from_unix_ms);
            r.set("Dernier acces", Cell::opt_time(t));
            r.set("Expiration", Cell::opt_time(e["expiry"].as_f64().map(|s| (s * 1000.0) as i64).and_then(from_unix_ms)));
            r
        })
        .collect();
    Ok(vec![Category::new("Sites HTTPS memorises (HSTS)", &["Hote", "Type", "Score (visites)", "Dernier acces", "Expiration"], rows)])
}

/// Site d'une clé d'anonymisation récente : base64 d'un Pickle Chromium (taille u32, longueur u32,
/// texte). Vérifié sur Chromium 2026 : « GAAAABIAAABodHRwczovL2dvb2dsZS5jb20AAA== » → https://google.com.
fn pickled_site(s: &str) -> String {
    let decoded = Some(crate::views::b64_decode(s)).filter(|b| b.len() >= 8).and_then(|b| {
        let n = u32::from_le_bytes(b[4..8].try_into().unwrap()) as usize;
        String::from_utf8(b.get(8..8 + n)?.to_vec()).ok()
    });
    decoded.filter(|t| t.contains("://")).unwrap_or_else(|| s.to_string())
}

/// `Network Persistent State` : serveurs contactés (HTTP/2, QUIC), avec le site d'origine.
pub fn chromium_network_state(path: &Path) -> R<Vec<Category>> {
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let props = &v["net"]["http_server_properties"];
    let servers: Vec<(String, &serde_json::Value)> = match &props["servers"] {
        serde_json::Value::Array(a) => a
            .iter()
            .flat_map(|e| match e["server"].as_str() {
                Some(s) => vec![(s.to_string(), e)],
                // Format ancien : [{ "hote:port": { … } }]
                None => e.as_object().map(|o| o.iter().map(|(k, x)| (k.clone(), x)).collect()).unwrap_or_default(),
            })
            .collect(),
        serde_json::Value::Object(o) => o.iter().map(|(k, x)| (k.clone(), x)).collect(),
        _ => vec![],
    };
    let rows: Vec<Row> = servers
        .into_iter()
        .map(|(server, e)| {
            let alt = e["alternative_service"].as_array().cloned().unwrap_or_default();
            let protos: Vec<String> = alt.iter().filter_map(|a| a["protocol_str"].as_str().map(String::from)).collect();
            let exp = alt
                .iter()
                .filter_map(|a| a["expiration"].as_str().and_then(|s| s.parse::<i64>().ok()).and_then(from_webkit))
                .max();
            let ctx = e["anonymization"].as_array().or(e["isolation"].as_array()).map(|a| {
                a.iter().filter_map(|x| x.as_str()).map(pickled_site).collect::<Vec<_>>().join(", ")
            });
            let mut r = Row::new();
            r.set("Serveur", Cell::text(server));
            r.set("HTTP/2", Cell::text(if e["supports_spdy"].as_bool() == Some(true) { "oui" } else { "" }));
            r.set("Protocoles alternatifs", Cell::text(protos.join(", ")));
            r.set("Expiration Alt-Svc", Cell::opt_time(exp));
            r.set("Contexte (site de premier niveau)", Cell::opt_text(ctx.filter(|s| !s.is_empty())));
            r
        })
        .collect();
    Ok(vec![Category::new(
        "Serveurs contactes (Network Persistent State)",
        &["Serveur", "HTTP/2", "Protocoles alternatifs", "Expiration Alt-Svc", "Contexte (site de premier niveau)"],
        rows,
    )])
}

// --- Safari -----------------------------------------------------------------------------

fn cstr(b: &[u8], at: usize) -> String {
    let s = b.get(at..).unwrap_or(&[]);
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf8_lossy(&s[..end]).into_owned()
}

/// `Cookies.binarycookies` (Safari macOS / iOS) : pages de cookies, dates en secondes depuis 2001.
pub fn safari_binarycookies(path: &Path) -> R<Vec<Category>> {
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    if b.get(..4) != Some(b"cook") {
        return Err("Fichier binarycookies invalide".into());
    }
    let be = |o: usize| b.get(o..o + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()) as usize);
    let n = be(4).unwrap_or(0).min(100_000);
    let mut page = 8 + 4 * n;
    let mut rows = Vec::new();
    for i in 0..n {
        let Some(size) = be(8 + 4 * i) else { break };
        let Some(p) = b.get(page..page + size) else { break };
        page += size;
        let le = |o: usize| p.get(o..o + 4).map(|x| u32::from_le_bytes(x.try_into().unwrap()) as usize);
        let f64le = |o: usize| p.get(o..o + 8).map(|x| f64::from_le_bytes(x.try_into().unwrap()));
        let count = le(4).unwrap_or(0).min(size / 4);
        for k in 0..count {
            let Some(c) = le(8 + 4 * k) else { break };
            let (Some(flags), Some(u), Some(nm), Some(pa), Some(va)) = (le(c + 8), le(c + 16), le(c + 20), le(c + 24), le(c + 28)) else { continue };
            let mut r = Row::new();
            r.set("Hote", Cell::text(cstr(p, c + u)));
            r.set("Nom", Cell::text(cstr(p, c + nm)));
            r.set("Chemin", Cell::text(cstr(p, c + pa)));
            r.set("Valeur", Cell::text(cstr(p, c + va)));
            r.set("Creation", Cell::opt_time(f64le(c + 48).and_then(from_safari)));
            r.set("Expiration", Cell::opt_time(f64le(c + 40).and_then(from_safari)));
            r.set("Securise", Cell::text(if flags & 1 != 0 { "oui" } else { "" }));
            r.set("HttpOnly", Cell::text(if flags & 4 != 0 { "oui" } else { "" }));
            rows.push(r);
        }
    }
    Ok(vec![Category::new("Cookies", &["Hote", "Nom", "Chemin", "Valeur", "Creation", "Expiration", "Securise", "HttpOnly"], rows)])
}

pub fn is_cloudtabs(db: &ReadOnlyDb) -> bool {
    db.table_names().contains("cloud_tabs")
}

/// `CloudTabs.db` : onglets ouverts sur les autres appareils du même compte iCloud.
pub fn safari_cloudtabs(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let has_dev = db.table_names().contains("cloud_tab_devices");
    let mut cols = Vec::new();
    if has_dev {
        cols.extend(present(db, "cloud_tab_devices", "d", &[("device_name", "Appareil", false), ("last_modified", "Derniere synchronisation", true)]));
    }
    cols.extend(present(db, "cloud_tabs", "t", &[("title", "Titre", false), ("url", "URL", false), ("is_pinned", "Epingle", false), ("last_viewed_time", "Derniere consultation", true)]));
    let from = if has_dev { "cloud_tabs t LEFT JOIN cloud_tab_devices d ON d.device_uuid=t.device_uuid" } else { "cloud_tabs t" };
    // Dates Safari : secondes depuis 2001 (CFAbsoluteTime).
    let mut rows = query(db, from, &cols.iter().map(|c| (c.0.clone(), c.1, false)).collect::<Vec<_>>(), "");
    for r in &mut rows {
        for (_, name, is_time) in &cols {
            if *is_time {
                let v = r.get(name).and_then(|c| c.as_search().parse::<f64>().ok());
                r.set(*name, Cell::opt_time(v.and_then(from_safari)));
            }
        }
    }
    Ok(cat("Onglets d'autres appareils (iCloud)", &cols, rows).into_iter().collect())
}

/// `RecentlyClosedTabs.plist` : onglets et fenêtres fermés récemment.
pub fn safari_closed_tabs(path: &Path) -> R<Vec<Category>> {
    let v = plist::Value::from_file(path).map_err(|e| e.to_string())?;
    let list = v
        .as_dictionary()
        .and_then(|d| d.get("ClosedTabOrWindowPersistentStates"))
        .and_then(|x| x.as_array())
        .cloned()
        .unwrap_or_default();
    let date = |d: &plist::Dictionary| match d.get("DateClosed") {
        Some(plist::Value::Date(t)) => {
            let st: std::time::SystemTime = (*t).into();
            st.duration_since(std::time::UNIX_EPOCH).ok().and_then(|x| from_unix_ms(x.as_millis() as i64))
        }
        Some(plist::Value::Real(f)) => from_safari(*f),
        _ => None,
    };
    let mut rows = Vec::new();
    for e in &list {
        let Some(st) = e.as_dictionary().and_then(|d| d.get("PersistentState")).and_then(|x| x.as_dictionary()) else { continue };
        let when = date(st);
        // Fenêtre fermée : ses onglets ; onglet seul : lui-même.
        let tabs: Vec<&plist::Dictionary> = match st.get("TabStates").and_then(|x| x.as_array()) {
            Some(a) => a.iter().filter_map(|t| t.as_dictionary()).collect(),
            None => vec![st],
        };
        for t in tabs {
            let s = |k: &str| t.get(k).and_then(|x| x.as_string()).map(String::from);
            let mut r = Row::new();
            r.set("Date fermeture", Cell::opt_time(date(t).or(when)));
            r.set("Titre", Cell::opt_text(s("TabTitle")));
            r.set("URL", Cell::opt_text(s("TabURL")));
            r.set("Type", Cell::text(if st.contains_key("TabStates") { "Fenetre fermee" } else { "Onglet ferme" }));
            rows.push(r);
        }
    }
    Ok(vec![Category::new("Onglets fermes recemment", &["Date fermeture", "Titre", "URL", "Type"], rows)])
}

// --- Visited Links (Chromium) -------------------------------------------------------------------

pub const VISITED_LINKS_CATEGORY: &str = "Liens visites (Visited Links)";

/// Empreinte Chromium d'une URL : 8 premiers octets (petit-boutiste) de MD5(sel ‖ URL).
pub fn visited_fingerprint(salt: &[u8], url: &str) -> u64 {
    use md5::{Digest, Md5};
    let d = Md5::new().chain_update(salt).chain_update(url.as_bytes()).finalize();
    u64::from_le_bytes(d[..8].try_into().unwrap())
}

/// URL candidates du même profil, avec leur source : la table d'empreintes ne se lit pas,
/// elle se vérifie. Une URL trouvée hors de l'historique (favicons, cookies…) mais présente
/// dans Visited Links a été visitée, même si l'historique a été effacé.
fn candidate_urls(profile: &Path) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let sources: [(&str, &str, &'static str); 6] = [
        ("History", "SELECT url FROM urls", "Historique"),
        ("Favicons", "SELECT page_url FROM icon_mapping", "Favicons"),
        ("Shortcuts", "SELECT url FROM omni_box_shortcuts", "Raccourcis"),
        ("Top Sites", "SELECT url FROM top_sites", "Sites les plus visites"),
        ("Network Action Predictor", "SELECT url FROM network_action_predictor", "Saisie barre d'adresse"),
        ("Cookies", "SELECT DISTINCT host_key FROM cookies", "Cookies"),
    ];
    for (file, sql, label) in sources {
        let files = if file == "Cookies" { vec![profile.join(file), profile.join("Cookies-Network"), profile.join("Network").join(file)] } else { vec![profile.join(file)] };
        for f in files {
            let Ok(db) = ReadOnlyDb::open(&f) else { continue };
            let Ok(mut st) = db.conn.prepare(sql) else { continue };
            let Ok(rows) = st.query_map([], |r| r.get::<_, String>(0)) else { continue };
            for v in rows.flatten() {
                if label == "Cookies" {
                    let h = v.trim_start_matches('.');
                    for s in ["https", "http"] {
                        out.push((format!("{s}://{h}/"), label));
                        if !h.starts_with("www.") {
                            out.push((format!("{s}://www.{h}/"), label));
                        }
                    }
                } else {
                    let host = crate::views::host_of(&v);
                    if let Some((scheme, _)) = v.split_once("://").filter(|_| !host.is_empty()) {
                        out.push((format!("{scheme}://{host}/"), label));
                    }
                    out.push((v, label));
                }
            }
        }
    }
    out
}

/// Fichier « Visited Links » (en-tête « VLnk », version, taille, nombre, sel de 8 octets,
/// puis table d'empreintes 64 bits) : URL du profil dont l'empreinte figure dans la table.
pub fn chromium_visited_links(path: &Path) -> R<Vec<Category>> {
    let d = std::fs::read(path).map_err(|e| e.to_string())?;
    if d.len() < 24 || &d[..4] != b"VLnk" {
        return Err("Visited Links : en-tete VLnk absent".into());
    }
    let le = |o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap());
    let (version, used, salt) = (le(4), le(12), &d[16..24]);
    let table: std::collections::HashSet<u64> =
        d[24..].chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).filter(|v| *v != 0).collect();
    let cands = candidate_urls(profile_dir(path));
    let in_history: std::collections::HashSet<&str> = cands.iter().filter(|(_, s)| *s == "Historique").map(|(u, _)| u.as_str()).collect();
    let mut seen = std::collections::HashSet::new();
    let mut found = Vec::new();
    for (url, src) in &cands {
        if !seen.insert(url.as_str()) || !table.contains(&visited_fingerprint(salt, url)) {
            continue;
        }
        let mut r = Row::new();
        r.set("URL", Cell::text(url.as_str()));
        r.set("Trouvee dans", Cell::text(*src));
        r.set("Dans l'historique", Cell::text(if in_history.contains(url.as_str()) { "Oui" } else { "Non" }));
        found.push(r);
    }
    // URL hors historique en tête : ce sont elles qui prouvent une visite effacée.
    found.sort_by_key(|r| r.get("Dans l'historique").map(|c| c.as_search()) == Some("Oui".into()));
    let n = found.len();
    let summary = [
        ("Version du fichier", version.to_string()),
        ("Empreintes dans la table", table.len().to_string()),
        ("Empreintes declarees (en-tete)", used.to_string()),
        ("URL candidates testees", seen.len().to_string()),
        ("Empreintes identifiees", n.to_string()),
        ("Empreintes non identifiees", table.len().saturating_sub(n).to_string()),
    ]
    .into_iter()
    .map(|(k, v)| {
        let mut r = Row::new();
        r.set("Parametre", Cell::text(k));
        r.set("Valeur", Cell::text(v));
        r
    })
    .collect();
    Ok(vec![
        Category::new(VISITED_LINKS_CATEGORY, &["URL", "Trouvee dans", "Dans l'historique"], found),
        Category::new("Liens visites : bilan", &["Parametre", "Valeur"], summary),
    ])
}

/// History (Chrome 132+) : table `visited_links` des liens visités par site de premier niveau.
pub fn partitioned_visited_links(db: &ReadOnlyDb) -> Option<Category> {
    if !db.table_names().contains("visited_links") {
        return None;
    }
    let cols = present(db, "visited_links", "v", &[("top_level_url", "Site de premier niveau", false), ("frame_url", "Cadre", false), ("visit_count", "Visites", false)]);
    let mut all = vec![("u.url".to_string(), "URL", false)];
    all.extend(cols);
    cat("Liens visites (partitionnes)", &all, query(db, "visited_links v LEFT JOIN urls u ON u.id = v.link_url_id", &all, ""))
}

// --- Notifications des sites (Chromium « Platform Notifications ») -----------------------------

pub const WEB_NOTIF_CATEGORY: &str = "Notifications des sites (Chromium)";

/// Chaînes et dates plausibles d'un message protobuf (lecture générique, sans schéma).
fn proto_scan(b: &[u8], texts: &mut Vec<String>, times: &mut Vec<i64>, depth: u32) -> bool {
    let mut p = 0;
    let varint = |p: &mut usize| -> Option<u64> {
        let mut v = 0u64;
        for i in 0..10 {
            let c = *b.get(*p)?;
            *p += 1;
            v |= ((c & 0x7f) as u64) << (7 * i);
            if c & 0x80 == 0 {
                return Some(v);
            }
        }
        None
    };
    let (mut t2, mut m2) = (Vec::new(), Vec::new());
    while p < b.len() {
        let Some(tag) = varint(&mut p) else { return false };
        if tag >> 3 == 0 {
            return false;
        }
        match tag & 7 {
            0 => {
                let Some(v) = varint(&mut p) else { return false };
                if v > 1_000_000_000_000 {
                    m2.extend(guess_time(v as i64));
                }
            }
            1 => {
                let Some(x) = b.get(p..p + 8) else { return false };
                let f = f64::from_le_bytes(x.try_into().unwrap());
                if f > 1e12 && f < 1e13 {
                    m2.extend(from_unix_ms(f as i64));
                }
                p += 8;
            }
            2 => {
                let Some(n) = varint(&mut p) else { return false };
                let Some(x) = b.get(p..p + n as usize) else { return false };
                p += n as usize;
                // Texte lisible d'abord : un sous-message commence par des octets de contrôle.
                match std::str::from_utf8(x) {
                    Ok(s) if !s.is_empty() && s.chars().all(|c| !c.is_control() || c == '\n') => t2.push(s.to_string()),
                    _ if depth < 6 && !x.is_empty() => {
                        proto_scan(x, &mut t2, &mut m2, depth + 1);
                    }
                    _ => {}
                }
            }
            5 => p += 4,
            _ => return false,
        }
    }
    texts.extend(t2);
    times.extend(m2);
    p == b.len()
}

/// Dossier LevelDB « Platform Notifications » : notifications envoyées par les sites
/// (clés « DATA:<origine>\0<id> »). Lecture générique : textes et dates trouvés dans l'enregistrement.
pub fn chromium_platform_notifications(dir: &Path) -> Vec<Category> {
    let mut rows = Vec::new();
    for (k, v) in crate::leveldb::read_dir(dir) {
        let Some(rest) = k.strip_prefix(b"DATA:") else { continue };
        let origin = String::from_utf8_lossy(rest.split(|c| *c == 0).next().unwrap_or(rest)).into_owned();
        let (mut texts, mut times) = (Vec::new(), Vec::new());
        proto_scan(&v, &mut texts, &mut times, 0);
        texts.retain(|t| *t != origin && !t.starts_with("p#") && t.len() < 2000);
        texts.dedup();
        let mut r = Row::new();
        r.set("Date", Cell::opt_time(times.iter().copied().min()));
        r.set("Origine", Cell::text(origin));
        r.set("Texte", Cell::text(texts.join(" — ")));
        rows.push(r);
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms())));
    vec![Category::new(WEB_NOTIF_CATEGORY, &["Date", "Origine", "Texte"], rows)]
}

// --- Cache disque Firefox (cache2) -------------------------------------------------------------

pub const FF_CACHE_CATEGORY: &str = "Cache Firefox (cache2)";
const FF_CACHE_COLUMNS: &[&str] = &[
    "URL", "Derniere recuperation", "Derniere modification", "Expiration", "Recuperations", "Statut HTTP", "Type", "Serveur",
    "Taille", "Fichier",
];

/// Une entrée de `cache2/entries` : métadonnées à la fin du fichier (décalage en 4 derniers
/// octets, gros-boutiste), puis empreintes des blocs, en-tête, clé et éléments « nom\0valeur\0 ».
pub fn ff_cache_entry(d: &[u8], file: &str) -> Option<Row> {
    let be = |o: usize| d.get(o..o + 4).map(|x| u32::from_be_bytes(x.try_into().unwrap()));
    let end = d.len().checked_sub(4)?;
    let off = be(end)? as usize;
    let chunks = off.div_ceil(256 * 1024);
    let h = off.checked_add(4 + 2 * chunks)?;
    let version = be(h)?;
    if version == 0 || version > 3 {
        return None;
    }
    let (fetch, fetched, modified, expire, ksize) = (be(h + 4)?, be(h + 8)?, be(h + 12)?, be(h + 20)?, be(h + 24)? as usize);
    let kstart = h + if version >= 2 { 32 } else { 28 };
    let key = String::from_utf8_lossy(d.get(kstart..kstart + ksize)?).into_owned();
    let url = key.find(":http").map(|i| key[i + 1..].to_string()).or_else(|| key.rsplit_once(",:").map(|(_, u)| u.to_string())).unwrap_or(key.clone());
    let mut elems = HashMap::new();
    let mut parts = d.get(kstart + ksize + 1..end)?.split(|c| *c == 0);
    while let (Some(n), Some(v)) = (parts.next(), parts.next()) {
        elems.insert(String::from_utf8_lossy(n).into_owned(), String::from_utf8_lossy(v).into_owned());
    }
    let head = elems.get("response-head").cloned().unwrap_or_default();
    let header = |name: &str| {
        head.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim().to_string()))
    };
    let status = head.lines().next().and_then(|l| l.split_whitespace().nth(1)).unwrap_or("").to_string();
    let t = |v: u32| from_unix_s(v as i64).filter(|_| v != 0 && v != u32::MAX);
    let mut r = Row::new();
    r.set("URL", Cell::text(url));
    r.set("Derniere recuperation", Cell::opt_time(t(fetched)));
    r.set("Derniere modification", Cell::opt_time(t(modified)));
    r.set("Expiration", Cell::opt_time(t(expire)));
    r.set("Recuperations", Cell::Int(fetch as i64));
    r.set("Statut HTTP", Cell::text(status));
    r.set("Type", Cell::opt_text(header("Content-Type")));
    r.set("Serveur", Cell::opt_text(header("Server")));
    r.set("Taille", Cell::Int(off as i64));
    r.set("Fichier", Cell::text(file));
    Some(r)
}

/// `cache2/index` désigne le cache : chaque fichier du dossier voisin `entries` est une entrée.
pub fn firefox_cache2(index: &Path) -> R<Vec<Category>> {
    let dir = index.with_file_name("entries");
    let rd = std::fs::read_dir(&dir).map_err(|e| format!("{} : {e}", dir.display()))?;
    let mut rows: Vec<Row> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| ff_cache_entry(&std::fs::read(e.path()).ok()?, &e.file_name().to_string_lossy()))
        .collect();
    rows.sort_by_key(|r| std::cmp::Reverse(r.get("Derniere recuperation").and_then(|c| c.time_ms())));
    Ok(vec![Category::new(FF_CACHE_CATEGORY, FF_CACHE_COLUMNS, rows)])
}

// --- URL tapées (registre, Internet Explorer / Edge Legacy) ----------------------------------

pub const TYPED_URLS_CATEGORY: &str = "URLs saisies (registre TypedURLs)";
const TYPED_URLS_KEY: &str = r"Software\Microsoft\Internet Explorer\TypedURLs";

/// `NTUSER.DAT` : adresses tapées dans la barre d'adresse d'IE / Edge Legacy (url1 = la plus
/// récente) et date de saisie (`TypedURLsTime`, Windows 8+).
pub fn ie_typed_urls<K: crate::registry::Key>(root: &K) -> Option<Category> {
    use crate::registry::Val;
    let key = root.sub(TYPED_URLS_KEY)?;
    let times: HashMap<String, i64> = root
        .sub(r"Software\Microsoft\Internet Explorer\TypedURLsTime")
        .map(|k| k.values())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(n, v)| match v {
            Val::Bin(b) if b.len() >= 8 => crate::time::from_filetime(i64::from_le_bytes(b[..8].try_into().unwrap())).map(|t| (n.to_ascii_lowercase(), t)),
            Val::U64(x) => crate::time::from_filetime(x as i64).map(|t| (n.to_ascii_lowercase(), t)),
            _ => None,
        })
        .collect();
    let mut rows: Vec<(i64, Row)> = key
        .values()
        .into_iter()
        .filter_map(|(n, v)| {
            let rank: i64 = n.to_ascii_lowercase().strip_prefix("url")?.parse().ok()?;
            let mut r = Row::new();
            r.set("Rang", Cell::Int(rank));
            r.set("URL", Cell::text(v.as_str()?.to_string()));
            r.set("Date saisie", Cell::opt_time(times.get(&n.to_ascii_lowercase()).copied()));
            r.set("Cle", Cell::text(TYPED_URLS_KEY));
            Some((rank, r))
        })
        .collect();
    rows.sort_by_key(|(k, _)| *k);
    if rows.is_empty() {
        return None;
    }
    // Dernière écriture de la clé = date de la saisie la plus récente (url1) avant Windows 8.
    let mut rows: Vec<Row> = rows.into_iter().map(|(_, r)| r).collect();
    if rows[0].get("Date saisie").is_none_or(|c| c.time_ms().is_none()) {
        rows[0].set("Date saisie", Cell::opt_time(key.mtime()));
    }
    Some(Category::new(TYPED_URLS_CATEGORY, &["Rang", "URL", "Date saisie", "Cle"], rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clé de registre en mémoire.
    #[derive(Clone)]
    struct K(&'static str, Option<i64>, Vec<K>, Vec<(String, crate::registry::Val)>);
    impl crate::registry::Key for K {
        fn name(&self) -> String {
            self.0.into()
        }
        fn mtime(&self) -> Option<i64> {
            self.1
        }
        fn subkeys(&self) -> Vec<K> {
            self.2.clone()
        }
        fn values(&self) -> Vec<(String, crate::registry::Val)> {
            self.3.clone()
        }
    }

    #[test]
    fn typed_urls_with_times() {
        use crate::registry::Val;
        let t = 1_700_000_000_000i64;
        let ft = |ms: i64| ((ms / 1000 + 11_644_473_600) * 10_000_000).to_le_bytes().to_vec();
        let typed = K("TypedURLs", Some(t + 5), vec![], vec![
            ("url2".into(), Val::Str("http://b.fr/".into())),
            ("url1".into(), Val::Str("http://a.fr/".into())),
        ]);
        let times = K("TypedURLsTime", None, vec![], vec![("url2".into(), Val::Bin(ft(t)))]);
        let ie = K("Internet Explorer", None, vec![typed, times], vec![]);
        let root = K("ROOT", None, vec![K("Software", None, vec![K("Microsoft", None, vec![ie], vec![])], vec![])], vec![]);
        let c = ie_typed_urls(&root).unwrap();
        assert_eq!(c.rows[0].get("URL").unwrap().as_search(), "http://a.fr/");
        // url1 sans TypedURLsTime : date = dernière écriture de la clé.
        assert_eq!(c.rows[0].get("Date saisie").unwrap().time_ms(), Some(t + 5));
        assert_eq!(c.rows[1].get("Date saisie").unwrap().time_ms(), Some(t));
    }

    #[test]
    fn proto_scan_finds_texts_and_time() {
        // { 2: "https://a.fr", 4: { 1: "Titre", 4: "Corps" }, 8: 1700000000000 }
        let mut m = vec![0x12, 12];
        m.extend(b"https://a.fr");
        m.extend([0x22, 14, 0x0a, 5]);
        m.extend(b"Titre");
        m.extend([0x22, 5]);
        m.extend(b"Corps");
        m.push(0x40);
        let mut v = 1_700_000_000_000u64;
        while v >= 0x80 {
            m.push((v as u8) | 0x80);
            v >>= 7;
        }
        m.push(v as u8);
        let (mut t, mut d) = (Vec::new(), Vec::new());
        assert!(proto_scan(&m, &mut t, &mut d, 0));
        assert_eq!(t, vec!["https://a.fr", "Titre", "Corps"]);
        assert_eq!(d, vec![1_700_000_000_000]);
    }

    #[test]
    fn pickled_site_real_value() {
        assert_eq!(pickled_site("GAAAABIAAABodHRwczovL2dvb2dsZS5jb20AAA=="), "https://google.com");
        assert_eq!(pickled_site("https://site.fr"), "https://site.fr");
    }

    #[test]
    fn time_units_are_guessed() {
        let t = 1_700_000_000_000i64;
        assert_eq!(guess_time(t / 1000), Some(t)); // s Unix
        assert_eq!(guess_time(t), Some(t)); // ms Unix
        assert_eq!(guess_time(t * 1000), Some(t)); // µs Unix
        assert_eq!(guess_time((t + 11_644_473_600_000) * 1000), Some(t)); // µs WebKit
        assert_eq!(guess_time(t / 1000 + 11_644_473_600), Some(t)); // s depuis 1601
    }

    #[test]
    fn hsts_hash_is_dns_wire_sha256() {
        // SHA-256 de « \x07example\x03com\x00 », en base64.
        use sha2::{Digest, Sha256};
        let want = crate::views::b64_encode(&Sha256::digest(b"\x07example\x03com\x00"));
        assert_eq!(hsts_hash("Example.com."), want);
    }

    #[test]
    fn binarycookies_page() {
        // Un cookie : en-tête de 56 octets puis chaînes.
        let mut c = vec![0u8; 56];
        let strings = [b"a.fr\0".as_slice(), b"sid\0", b"/\0", b"42\0"];
        let mut off = 56u32;
        for (i, s) in strings.iter().enumerate() {
            c[16 + 4 * i..20 + 4 * i].copy_from_slice(&off.to_le_bytes());
            off += s.len() as u32;
        }
        c[8..12].copy_from_slice(&5u32.to_le_bytes()); // sécurisé + HttpOnly
        c[40..48].copy_from_slice(&800_000_000f64.to_le_bytes());
        c[48..56].copy_from_slice(&700_000_000f64.to_le_bytes());
        for s in strings {
            c.extend_from_slice(s);
        }
        let len = c.len() as u32;
        c[0..4].copy_from_slice(&len.to_le_bytes());
        let mut page = vec![0, 0, 1, 0];
        page.extend(1u32.to_le_bytes());
        page.extend(16u32.to_le_bytes()); // décalage du cookie dans la page
        page.extend([0u8; 4]);
        page.extend(&c);
        let mut f = b"cook".to_vec();
        f.extend(1u32.to_be_bytes());
        f.extend((page.len() as u32).to_be_bytes());
        f.extend(&page);
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("Cookies.binarycookies");
        std::fs::write(&p, f).unwrap();
        let cats = safari_binarycookies(&p).unwrap();
        let r = &cats[0].rows[0];
        assert_eq!(r.get("Hote").unwrap().as_search(), "a.fr");
        assert_eq!(r.get("Nom").unwrap().as_search(), "sid");
        assert_eq!(r.get("Valeur").unwrap().as_search(), "42");
        assert_eq!(r.get("Securise").unwrap().as_search(), "oui");
        assert_eq!(r.get("Creation").and_then(|c| c.time_ms()), Some((700_000_000 + 978_307_200) * 1000));
    }
}

/// Schéma WebBookmarks d'iOS : `Bookmarks.db` (favoris, liste de lecture) et, depuis iOS 17,
/// `SafariTabs.db` (onglets ouverts, rangés sous leur groupe d'onglets).
pub fn is_webbookmarks(db: &ReadOnlyDb) -> bool {
    let c = db.columns("bookmarks");
    c.contains("special_id") && c.contains("external_uuid") && c.contains("url")
}

pub fn safari_webbookmarks(db: &ReadOnlyDb, path: &Path) -> R<Vec<Category>> {
    let tabs = path.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("SafariTabs.db"));
    let mut st = db
        .conn
        .prepare(
            "SELECT p.title, b.title, b.url, b.deleted, b.extra_attributes, b.local_attributes \
             FROM bookmarks b LEFT JOIN bookmarks p ON p.id=b.parent \
             WHERE b.url IS NOT NULL AND b.url<>'' ORDER BY b.parent, b.order_index",
        )
        .map_err(|e| e.to_string())?;
    // Dates dans les attributs plist de la ligne : DateLastViewed (onglet) ou LastVisitTime.
    let viewed = |blobs: [Option<Vec<u8>>; 2]| {
        blobs.into_iter().flatten().find_map(|b| {
            let v = plist::Value::from_reader(std::io::Cursor::new(b)).ok()?;
            let d = v.as_dictionary()?;
            ["DateLastViewed", "LastVisitTime"].iter().find_map(|k| match d.get(*k)? {
                plist::Value::Date(t) => {
                    let st: std::time::SystemTime = (*t).into();
                    from_unix_ms(st.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as i64)
                }
                plist::Value::Real(f) => from_safari(*f),
                _ => None,
            })
        })
    };
    let rows = st
        .query_map([], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, Option<Vec<u8>>>(4)?,
                r.get::<_, Option<Vec<u8>>>(5)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for (folder, title, url, deleted, extra, local) in rows.flatten() {
        let mut row = Row::new();
        row.set("Groupe / dossier", Cell::opt_text(folder));
        row.set("Titre", Cell::opt_text(title));
        row.set("URL", Cell::opt_text(url));
        row.set("Derniere consultation", Cell::opt_time(viewed([extra, local])));
        row.set("Supprime", Cell::text(if deleted.unwrap_or(0) != 0 { "Oui" } else { "Non" }));
        out.push(row);
    }
    let name = if tabs { "Onglets Safari" } else { "Marque-pages" };
    Ok(vec![Category::new(name, &["Groupe / dossier", "Titre", "URL", "Derniere consultation", "Supprime"], out)])
}
