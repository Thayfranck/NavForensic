//! Session (messagerie chiffrée, getsession.org), application de bureau Windows.
//!
//! `%APPDATA%\Session\config.json` porte la clé brute de la base (`key`, 64 hex),
//! sauf si l'utilisateur a choisi un mot de passe (`dbHasPassword`).
//! `%APPDATA%\Session\sql\db.sqlite` : SQLCipher 4, clé brute ; tables `items`
//! (identifiant du compte), `conversations`, `messages` (dates en ms Unix).

use super::{CAT_ACCOUNTS, CAT_CONVERSATIONS, CAT_MESSAGES, SESSION};
use crate::model::{Category, Cell, Row};
use crate::sqlcipher::{decrypt_with_report, is_plain_sqlite, Key, V4};
use rusqlite::types::Value;
use std::collections::HashMap;
use std::path::Path;

type Loaded = (&'static str, String, Vec<Category>, Vec<String>);

pub(super) fn kind_of(lp: &str) -> Option<&'static str> {
    Some(match lp {
        p if p.ends_with("/session/config.json") => "comm_session_config",
        p if p.ends_with("/session/sql/db.sqlite") => "comm_session_db",
        p if p.ends_with("/session/session.exe") => "comm_session_exe",
        _ => return None,
    })
}

/// `config.json` de Session : clé de la base (64 hex) ou marqueur de mot de passe ;
/// un autre `config.json` rangé dans un dossier « Session » n'est pas retenu.
pub(super) fn is_config(path: &Path) -> bool {
    let Some(cfg) = std::fs::metadata(path)
        .ok()
        .filter(|m| m.len() <= 1 << 20)
        .and_then(|_| std::fs::read(path).ok())
        .and_then(|d| serde_json::from_slice::<serde_json::Value>(&d).ok())
    else {
        return false;
    };
    let key = cfg["key"].as_str().is_some_and(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit()));
    key || cfg["dbHasPassword"].is_boolean()
}

/// Fichiers lus avec un artefact sans en être un : journal WAL, désinstalleur (date).
pub(super) fn companion(lp: &str) -> bool {
    lp.ends_with("/session/sql/db.sqlite-wal") || lp.ends_with("/session/uninstall session.exe")
}

pub(super) fn load(kind: &str, path: &Path) -> Result<Loaded, String> {
    Ok(match kind {
        "comm_session_config" => {
            let cfg: serde_json::Value = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| format!("config.json illisible : {e}"))?;
            (SESSION, "Session : configuration (config.json)".into(), vec![config(&cfg)], vec![])
        }
        "comm_session_db" => {
            let (cats, notes) = database(path);
            (SESSION, "Session : base des messages (SQLCipher)".into(), cats, notes)
        }
        "comm_session_exe" => {
            let data = std::fs::read(path).map_err(|e| e.to_string())?;
            (SESSION, "Session : executable (installation)".into(), crate::p2p::exe_install(path, &data, SESSION), vec![])
        }
        _ => return Err(format!("type inconnu : {kind}")),
    })
}

/// Paramètres de premier niveau ; la clé de la base n'est jamais recopiée.
fn config(cfg: &serde_json::Value) -> Category {
    let mut rows = Vec::new();
    for (k, v) in cfg.as_object().into_iter().flatten() {
        let mut r = Row::new();
        r.set("Parametre", Cell::text(k.clone()));
        let shown = if k == "key" { "presente (cle de la base, non affichee)".to_string() } else { v.to_string() };
        r.set("Valeur", Cell::text(shown));
        rows.push(r);
    }
    Category::new("Configuration", &["Parametre", "Valeur"], rows)
}

/// Base des messages : déchiffrée avec la clé de `../config.json`.
fn database(path: &Path) -> (Vec<Category>, Vec<String>) {
    let db = if is_plain_sqlite(path) {
        crate::db::ReadOnlyDb::open(path).map(|d| (d, vec![]))
    } else {
        match key_of(path) {
            Ok(k) => decrypt_with_report(path, &Key::Raw(k), &[V4]),
            Err(note) => return (vec![], vec![note]),
        }
    };
    match db {
        Ok((db, mut notes)) => {
            let cats = read(&db, &mut notes);
            (cats, notes)
        }
        Err(e) => (vec![], vec![format!("Base Session non dechiffree : {e}")]),
    }
}

/// Clé brute lue dans le `config.json` du profil, ou la raison de son absence.
fn key_of(db_path: &Path) -> Result<[u8; 32], String> {
    let cfg_path = db_path.parent().and_then(Path::parent).map(|d| d.join("config.json"));
    let cfg: serde_json::Value = cfg_path
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|d| serde_json::from_slice(&d).ok())
        .ok_or("config.json introuvable a cote de la base : cle absente, base non dechiffree")?;
    if let Some(k) = cfg["key"].as_str().and_then(|h| hex::decode(h).ok()).and_then(|b| <[u8; 32]>::try_from(b).ok()) {
        return Ok(k);
    }
    Err(if cfg["dbHasPassword"].as_bool() == Some(true) {
        "Base Session protégée par mot de passe : non déchiffrée.".into()
    } else {
        "Cle absente de config.json : base non dechiffree.".into()
    })
}

/// Lignes d'une table, colonne → valeur. Table absente : aucune ligne, sans note
/// (le schéma varie selon les versions) ; erreur de lecture : note, jamais tue.
fn table(db: &crate::db::ReadOnlyDb, name: &str, notes: &mut Vec<String>) -> Vec<HashMap<String, Value>> {
    if !db.table_names().contains(name) {
        return vec![];
    }
    let mut fail = |e: rusqlite::Error| notes.push(format!("Table {name} : lecture incomplete ({e})."));
    let mut st = match db.conn.prepare(&format!("SELECT * FROM \"{name}\"")) {
        Ok(st) => st,
        Err(e) => {
            fail(e);
            return vec![];
        }
    };
    let cols: Vec<String> = st.column_names().into_iter().map(String::from).collect();
    let rows = match st.query_map([], |r| (0..cols.len()).map(|i| r.get::<_, Value>(i)).collect::<Result<Vec<_>, _>>()) {
        Ok(rows) => rows,
        Err(e) => {
            fail(e);
            return vec![];
        }
    };
    let mut out = Vec::new();
    for r in rows {
        match r {
            Ok(vals) => out.push(cols.iter().cloned().zip(vals).collect()),
            Err(e) => {
                fail(e);
                break;
            }
        }
    }
    out
}

/// Champ d'une ligne : colonne, sinon clé du même nom dans la colonne `json`.
fn field(r: &HashMap<String, Value>, k: &str) -> Option<Value> {
    match r.get(k) {
        Some(Value::Null) | None => {
            let Some(Value::Text(j)) = r.get("json") else { return None };
            match serde_json::from_str::<serde_json::Value>(j).ok()?.get(k)? {
                serde_json::Value::String(s) => Some(Value::Text(s.clone())),
                serde_json::Value::Number(n) => n.as_i64().map(Value::Integer),
                _ => None,
            }
        }
        v => v.cloned(),
    }
}

fn text(r: &HashMap<String, Value>, k: &str) -> Cell {
    match field(r, k) {
        Some(Value::Text(s)) if !s.is_empty() => Cell::text(s),
        Some(Value::Integer(i)) => Cell::text(i.to_string()),
        _ => Cell::Null,
    }
}

fn time(r: &HashMap<String, Value>, k: &str) -> Cell {
    match field(r, k) {
        Some(Value::Integer(ms)) if ms > 0 => Cell::Time(ms),
        _ => Cell::Null,
    }
}

fn read(db: &crate::db::ReadOnlyDb, notes: &mut Vec<String>) -> Vec<Category> {
    let items = table(db, "items", notes);
    let own = items.iter().find(|r| matches!(r.get("id"), Some(Value::Text(id)) if id == "number_id"));
    // « 05<64 hex>.1 » : identifiant public suivi du numéro d'appareil.
    let own_id = own.and_then(|r| match field(r, "value") {
        Some(Value::Text(v)) => Some(v.split('.').next().unwrap_or(&v).to_string()),
        _ => None,
    });
    let convs = table(db, "conversations", notes);
    let name_of = |id: &str| {
        convs
            .iter()
            .find(|c| matches!(c.get("id"), Some(Value::Text(x)) if x == id))
            .map(|c| text(c, "displayNameInProfile"))
            .unwrap_or(Cell::Null)
    };

    let mut acc = Row::new();
    acc.set("Identifiant Session", Cell::opt_text(own_id.clone()));
    acc.set("Nom affiché", own_id.as_deref().map(name_of).unwrap_or(Cell::Null));
    acc.set("Source", Cell::text("items.number_id"));
    let accounts = if own_id.is_some() { vec![acc] } else { vec![] };

    let settings: Vec<Row> = items
        .iter()
        .map(|r| {
            let id = text(r, "id").as_search();
            let mut x = Row::new();
            let value = if id.to_lowercase().contains("key") {
                Cell::text("presente (cle privee, non affichee)")
            } else {
                field(r, "json").map_or(Cell::Null, |v| match v {
                    Value::Text(j) => Cell::text(serde_json::from_str::<serde_json::Value>(&j).ok().map(|o| o["value"].as_str().map_or_else(|| o["value"].to_string(), String::from)).unwrap_or(j)),
                    _ => Cell::Null,
                })
            };
            x.set("Cle", Cell::text(id));
            x.set("Valeur", value);
            x
        })
        .collect();

    let conversations: Vec<Row> = convs
        .iter()
        .map(|c| {
            let mut x = Row::new();
            x.set("Identifiant", text(c, "id"));
            x.set("Type", text(c, "type"));
            x.set("Nom affiché", match text(c, "displayNameInProfile") {
                Cell::Null => match text(c, "name") {
                    Cell::Null => text(c, "profileName"),
                    n => n,
                },
                n => n,
            });
            x.set("Surnom", text(c, "nickname"));
            x.set("Dernière activité", time(c, "active_at"));
            x
        })
        .collect();

    let messages: Vec<Row> = table(db, "messages", notes)
        .iter()
        .map(|m| {
            let mut x = Row::new();
            x.set("Conversation", text(m, "conversationId"));
            x.set("Expéditeur", text(m, "source"));
            x.set("Sens", text(m, "type"));
            x.set("Envoyé", time(m, "sent_at"));
            x.set("Reçu", time(m, "received_at"));
            x.set("Texte", text(m, "body"));
            x
        })
        .collect();

    vec![
        Category::new(CAT_ACCOUNTS, &["Identifiant Session", "Nom affiché", "Source"], accounts),
        Category::new(CAT_CONVERSATIONS, &["Identifiant", "Type", "Nom affiché", "Surnom", "Dernière activité"], conversations),
        Category::new(CAT_MESSAGES, &["Conversation", "Expéditeur", "Sens", "Envoyé", "Reçu", "Texte"], messages),
        Category::new("Parametres du compte", &["Cle", "Valeur"], settings),
    ]
}
