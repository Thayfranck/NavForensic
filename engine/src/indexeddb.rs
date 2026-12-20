//! Données des applications web (IndexedDB) : WhatsApp Web, Telegram,
//! Discord, Messenger, messageries web… Les valeurs sont des objets JavaScript
//! sérialisés (V8 pour Chromium, « structured clone » compressé Snappy pour
//! Firefox) : on en extrait les chaînes lisibles, puis on retient adresses
//! e-mail, numéros de téléphone, URL et textes (phrases), par origine.
//!
//! Chromium : dossier `IndexedDB/<origine>.indexeddb.leveldb` (chargé via son
//! fichier `CURRENT`). Firefox : `storage/default/<origine>/idb/*.sqlite`.

use crate::model::{Category, Cell, Row};
use regex::Regex;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;

pub const IDB_CATEGORY: &str = "Applications web (IndexedDB)";
pub const IDB_COLUMNS: &[&str] = &["Origine", "Type", "Valeur", "Occurrences"];
const MAX_ROWS: usize = 5000;

/// `CURRENT` d'un dossier `*.indexeddb.leveldb`.
pub fn is_chromium_idb(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "CURRENT")
        && path.parent().and_then(|d| d.file_name()).and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(".indexeddb.leveldb"))
}

/// « https_web.whatsapp.com_0.indexeddb.leveldb » → « https://web.whatsapp.com ».
pub fn chromium_origin(dir_name: &str) -> String {
    let s = dir_name.trim_end_matches(".indexeddb.leveldb");
    let s = s.rsplit_once('_').map(|(a, _)| a).unwrap_or(s);
    match s.split_once('_') {
        Some((scheme, host)) => format!("{scheme}://{host}"),
        None => s.to_string(),
    }
}

/// Chaînes lisibles : suites Latin-1 et UTF-16LE (deux alignements) d'au moins 4 caractères.
pub fn strings(d: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    // 0xFF (ÿ) exclu : c'est l'étiquette de version des sérialisations V8/Blink.
    let latin = |b: u8| (0x20..0x7f).contains(&b) || (0xc0..0xff).contains(&b) && b != 0xd7 && b != 0xf7;
    let mut cur = String::new();
    for &b in d {
        if latin(b) {
            cur.push(b as char);
        } else {
            if cur.chars().count() >= 4 {
                out.push(std::mem::take(&mut cur));
            }
            cur.clear();
        }
    }
    if cur.chars().count() >= 4 {
        out.push(cur);
    }
    for start in [0, 1] {
        let mut cur = String::new();
        for c in d.get(start..).unwrap_or(&[]).chunks_exact(2) {
            let u = u16::from_le_bytes([c[0], c[1]]);
            // Latin, grec, cyrillique, arabe et ponctuation générale : écarte les faux
            // caractères CJK que produit un texte Latin-1 lu en UTF-16.
            let ok = (0x20..0x7f).contains(&u) || (0xc0..0x700).contains(&u) || (0x2010..0x2030).contains(&u);
            match char::from_u32(u as u32).filter(|_| ok && u != 0xd7 && u != 0xf7) {
                Some(ch) => cur.push(ch),
                None => {
                    if cur.chars().count() >= 4 {
                        out.push(std::mem::take(&mut cur));
                    }
                    cur.clear();
                }
            }
        }
        if cur.chars().count() >= 4 {
            out.push(cur);
        }
    }
    out
}

fn re(cell: &'static OnceLock<Regex>, p: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(p).unwrap())
}

/// (type, valeur) retenus dans une chaîne.
fn classify(s: &str, out: &mut Vec<(&'static str, String)>) {
    static EMAIL: OnceLock<Regex> = OnceLock::new();
    static PHONE: OnceLock<Regex> = OnceLock::new();
    static URL: OnceLock<Regex> = OnceLock::new();
    for m in re(&EMAIL, r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}").find_iter(s) {
        let e = m.as_str().to_lowercase();
        // Identifiants WhatsApp (…@c.us, @g.us, @s.whatsapp.net) : classés comme comptes.
        if !(e.ends_with("@c.us") || e.ends_with("@g.us") || e.ends_with("@s.whatsapp.net")) {
            out.push(("Email", e));
        }
    }
    // Identifiants de messagerie (WhatsApp « 33612345678@c.us ») et numéros internationaux.
    for m in re(&PHONE, r"(?:\+|\b00)?\b[1-9]\d{9,13}@(?:c|s)\.(?:us|whatsapp\.net)|\+\d[\d .-]{8,16}\d").find_iter(s) {
        out.push(("Telephone / compte", m.as_str().to_string()));
    }
    for m in re(&URL, r"https?://[^\s\x22'<>]{4,}").find_iter(s) {
        out.push(("URL", m.as_str().to_string()));
    }
    // Phrase : plusieurs mots, surtout des lettres (exclut identifiants et jetons).
    let letters = s.chars().filter(|c| c.is_alphabetic()).count();
    let words = s.split_whitespace().filter(|w| w.chars().any(char::is_alphabetic)).count();
    let code = s.chars().filter(|c| r#"{}[]":\<>=;|"#.contains(*c)).count();
    if s.chars().count() >= 20 && words >= 4 && letters * 10 >= s.chars().count() * 6 && !s.contains("://") && code * 20 <= s.chars().count() {
        out.push(("Texte", s.trim().to_string()));
    }
}

fn category(origin: &str, values: impl Iterator<Item = Vec<u8>>, max: usize, notes: &mut Vec<String>) -> Vec<Category> {
    let mut cut = false;
    let mut count: BTreeMap<(&'static str, String), i64> = BTreeMap::new();
    for v in values {
        let mut found = Vec::new();
        for s in strings(&v) {
            classify(&s, &mut found);
        }
        for k in found {
            if count.len() < max || count.contains_key(&k) {
                *count.entry(k).or_default() += 1;
            } else {
                cut = true;
            }
        }
    }
    if cut {
        notes.push(format!("Applications web (IndexedDB) : arrêt à {max} valeurs distinctes pour {origin}, résultat partiel."));
    }
    let rows: Vec<Row> = count
        .into_iter()
        .map(|((t, v), n)| {
            let mut r = Row::new();
            r.set("Origine", Cell::text(origin));
            r.set("Type", Cell::text(t));
            r.set("Valeur", Cell::text(v));
            r.set("Occurrences", Cell::Int(n));
            r
        })
        .collect();
    if rows.is_empty() {
        vec![]
    } else {
        vec![Category::new(IDB_CATEGORY, IDB_COLUMNS, rows)]
    }
}

/// IndexedDB Chromium, désigné par le fichier `CURRENT` de son dossier LevelDB.
pub fn chromium_indexeddb(current: &Path, notes: &mut Vec<String>) -> Vec<Category> {
    let Some(dir) = current.parent() else { return vec![] };
    let origin = chromium_origin(&dir.file_name().unwrap_or_default().to_string_lossy());
    category(&origin, crate::leveldb::read_dir(dir).into_iter().map(|(_, v)| v), MAX_ROWS, notes)
}

pub fn is_firefox_idb(db: &crate::db::ReadOnlyDb) -> bool {
    let t = db.table_names();
    t.contains("object_data") && t.contains("object_store")
}

/// IndexedDB Firefox (`idb/*.sqlite`) : valeurs Snappy brutes ou non compressées.
pub fn firefox_indexeddb(db: &crate::db::ReadOnlyDb, notes: &mut Vec<String>) -> Result<Vec<Category>, String> {
    let origin: String = db.conn.query_row("SELECT origin FROM database", [], |r| r.get(0)).unwrap_or_default();
    let origin = origin.split('^').next().unwrap_or("").to_string();
    let mut st = db.conn.prepare("SELECT data FROM object_data").map_err(|e| e.to_string())?;
    let vals: Vec<Vec<u8>> = st
        .query_map([], |r| r.get::<_, Vec<u8>>(0))
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|d| crate::leveldb::snappy_raw(&d).unwrap_or(d))
        .collect();
    Ok(category(&origin, vals.into_iter(), MAX_ROWS, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origine_chromium() {
        assert_eq!(chromium_origin("https_web.whatsapp.com_0.indexeddb.leveldb"), "https://web.whatsapp.com");
        assert!(is_chromium_idb(Path::new("/p/IndexedDB/https_a.fr_0.indexeddb.leveldb/CURRENT")));
        assert!(!is_chromium_idb(Path::new("/p/Local Storage/leveldb/CURRENT")));
    }

    #[test]
    fn extraction_et_classement() {
        // V8 : chaîne Latin-1 (« " » + longueur) et chaîne UTF-16 (« c » + longueur).
        let mut v = b"\xff\x0f\"\x0fjean@exemple.fr\x00".to_vec();
        let msg = "Rendez-vous demain à la gare de Lyon";
        v.push(b'c');
        v.push((msg.encode_utf16().count() * 2) as u8);
        v.extend(msg.encode_utf16().flat_map(|u| u.to_le_bytes()));
        v.extend(b"\x00\"\x1233612345678@c.us\x00\"\x0aab12cd34ef");
        let mut notes = Vec::new();
        let c = category("https://web.whatsapp.com", std::iter::once(v.clone()), MAX_ROWS, &mut notes);
        let n = c[0].rows.len();
        category("o", std::iter::once(v.clone()), n, &mut notes);
        assert!(notes.is_empty(), "plafond juste suffisant : rien ne manque");
        assert_eq!(category("o", std::iter::once(v), n - 1, &mut notes)[0].rows.len(), n - 1);
        assert_eq!(notes.len(), 1);
        let got: Vec<(String, String)> = c[0]
            .rows
            .iter()
            .map(|r| (r.get("Type").unwrap().as_search(), r.get("Valeur").unwrap().as_search()))
            .collect();
        assert!(got.contains(&("Email".into(), "jean@exemple.fr".into())), "{got:?}");
        assert!(got.contains(&("Texte".into(), msg.into())), "{got:?}");
        assert!(got.iter().any(|(t, v)| t == "Telephone / compte" && v.contains("33612345678@c.us")), "{got:?}");
        assert!(!got.iter().any(|(_, v)| v.contains("ab12cd34ef")), "jeton ignoré");
    }
}
