//! Sessions : carving SNSS (Chromium) et sessionstore mozLz4 (Firefox).

use crate::model::{Category, Cell, Row};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;

type R<T> = Result<T, String>;

fn url_re() -> Regex {
    Regex::new(r#"https?://[^\s\x00-\x1f"'<>\\]{3,2000}"#).unwrap()
}

fn clean_token(u: &str) -> String {
    let mut out = String::new();
    for ch in u.chars() {
        let o = ch as u32;
        if !(0x21..=0x7e).contains(&o) || "\"'<>\\".contains(ch) {
            break;
        }
        out.push(ch);
    }
    out
}

/// Extrait les URLs par carving (ASCII + UTF-16LE).
pub fn carve_urls(data: &[u8]) -> BTreeSet<String> {
    let re = url_re();
    let mut found = BTreeSet::new();

    let latin1: String = data.iter().map(|&b| b as char).collect();
    for m in re.find_iter(&latin1) {
        let u = clean_token(m.as_str());
        if u.len() >= 10 {
            found.insert(u);
        }
    }
    let mut u16v: Vec<u16> = Vec::with_capacity(data.len() / 2);
    let mut i = 0;
    while i + 1 < data.len() {
        u16v.push(u16::from_le_bytes([data[i], data[i + 1]]));
        i += 2;
    }
    let utf16 = String::from_utf16_lossy(&u16v);
    for m in re.find_iter(&utf16) {
        let u = clean_token(m.as_str());
        if u.len() >= 10 {
            found.insert(u);
        }
    }
    found
}

/// Lecteur de Pickle Chromium (entiers 32 bits, chaînes alignées sur 4 octets).
struct Pickle<'a> {
    d: &'a [u8],
    i: usize,
}

impl<'a> Pickle<'a> {
    fn bytes(&mut self, n: usize) -> Option<&'a [u8]> {
        let b = self.d.get(self.i..self.i.checked_add(n)?)?;
        self.i += n.div_ceil(4) * 4;
        Some(b)
    }
    fn i32(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.bytes(4)?.try_into().ok()?))
    }
    fn i64(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.bytes(8)?.try_into().ok()?))
    }
    fn string(&mut self) -> Option<String> {
        let n = usize::try_from(self.i32()?).ok()?;
        Some(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
    fn string16(&mut self) -> Option<String> {
        let n = usize::try_from(self.i32()?).ok()?;
        let b = self.bytes(n.checked_mul(2)?)?;
        let u: Vec<u16> = b.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&u))
    }
}

/// Navigation d'onglet SNSS : (onglet, URL, titre, horodatage WebKit µs).
fn snss_nav(payload: &[u8]) -> Option<(i32, String, String, i64)> {
    // Le Pickle commence par sa taille ; sinon ce n'est pas une navigation.
    let size = u32::from_le_bytes(payload.get(0..4)?.try_into().ok()?) as usize;
    if size + 4 != payload.len() {
        return None;
    }
    let mut p = Pickle { d: &payload[4..], i: 0 };
    let tab = p.i32()?;
    let _index = p.i32()?;
    let url = p.string()?;
    let title = p.string16()?;
    p.string()?; // état de page encodé
    p.i32()?; // transition
    p.i32()?; // type_mask
    p.string()?; // referrer
    p.i32()?; // politique de referrer
    p.string()?; // URL demandée à l'origine
    p.i32()?; // user agent forcé (bool)
    let ts = p.i64()?;
    (!url.is_empty()).then_some((tab, url, title, ts))
}

fn le_i32(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Commandes SNSS (u16 taille, u8 id, charge) ; ids 6 (Session_) et 1 (Tabs_)
/// = navigation d'onglet. Garde la dernière navigation de chaque onglet.
/// Session_ : 0 = onglet→fenêtre, 16 = onglet fermé, 17 = fenêtre fermée ;
/// Tabs_ (id 1) ne contient que des onglets fermés restaurables.
fn snss_tabs(data: &[u8]) -> Vec<Row> {
    use std::collections::{BTreeMap, HashMap, HashSet};
    let mut last: BTreeMap<i32, (String, String, i64, bool)> = Default::default();
    let mut window_of: HashMap<i32, i32> = HashMap::new();
    let (mut closed_tabs, mut closed_wins) = (HashSet::new(), HashSet::new());
    let mut i = 8;
    while i + 3 <= data.len() {
        let size = u16::from_le_bytes([data[i], data[i + 1]]) as usize;
        let Some(cmd) = data.get(i + 2..i + 2 + size).filter(|_| size >= 1) else { break };
        let p = &cmd[1..];
        match cmd[0] {
            1 | 6 => {
                if let Some((tab, url, title, ts)) = snss_nav(p) {
                    last.insert(tab, (url, title, ts, cmd[0] == 1));
                }
            }
            0 if p.len() == 8 => {
                if let (Some(w), Some(t)) = (le_i32(p, 0), le_i32(p, 4)) {
                    window_of.insert(t, w);
                }
            }
            16 if p.len() == 16 => closed_tabs.extend(le_i32(p, 0)),
            17 if p.len() == 16 => closed_wins.extend(le_i32(p, 0)),
            _ => {}
        }
        i += 2 + size;
    }
    last.into_iter()
        .map(|(tab, (url, title, ts, restore))| {
            let closed = restore
                || closed_tabs.contains(&tab)
                || window_of.get(&tab).is_some_and(|w| closed_wins.contains(w));
            let mut r = Row::new();
            r.set("URL", Cell::text(url));
            r.set("Titre", Cell::text(title));
            r.set("Date", Cell::opt_time(crate::time::from_webkit(ts)));
            r.set("Etat", Cell::text(if closed { "Ferme" } else { "Ouvert" }));
            r
        })
        .collect()
}

pub fn chromium_session(path: &Path) -> R<Vec<Category>> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let tabs = snss_tabs(&data);
    if !tabs.is_empty() {
        return Ok(vec![Category::new("Onglets ouverts (session)", &["URL", "Titre", "Date", "Etat"], tabs)]);
    }
    // Format inconnu : URLs retrouvées par carving.
    let mut out = Vec::new();
    for u in carve_urls(&data) {
        let mut rr = Row::new();
        rr.set("URL", Cell::text(u));
        out.push(rr);
    }
    Ok(vec![Category::new("Session / onglets (URLs reconstruites)", &["URL"], out)])
}

pub fn firefox_session(path: &Path) -> R<Vec<Category>> {
    let raw = std::fs::read(path).map_err(|e| e.to_string())?;
    if raw.len() < 12 || (&raw[0..8] != b"mozLz4a\0" && &raw[0..8] != b"mozLz40\0") {
        return Err("En-tete mozLz4 absent".into());
    }
    let size = u32::from_le_bytes([raw[8], raw[9], raw[10], raw[11]]) as usize;
    let data = lz4_flex::block::decompress(&raw[12..], size)
        .map_err(|e| format!("decompression lz4 : {e}"))?;
    let json: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let arr = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_array()).cloned().unwrap_or_default();
    let mut push = |tab: &serde_json::Value, etat: &str| {
        let entries = arr(tab, "entries");
        let idx = tab.get("index").and_then(|v| v.as_i64()).unwrap_or(entries.len() as i64) - 1;
        if idx >= 0 && (idx as usize) < entries.len() {
            let e = &entries[idx as usize];
            let mut rr = Row::new();
            rr.set("URL", Cell::opt_text(e.get("url").and_then(|v| v.as_str()).map(String::from)));
            rr.set("Titre", Cell::opt_text(e.get("title").and_then(|v| v.as_str()).map(String::from)));
            rr.set("Date", Cell::opt_time(tab.get("lastAccessed").and_then(|v| v.as_i64()).and_then(crate::time::from_unix_ms)));
            rr.set("Etat", Cell::text(etat));
            out.push(rr);
        }
    };
    for win in arr(&json, "windows") {
        arr(&win, "tabs").iter().for_each(|t| push(t, "Ouvert"));
        arr(&win, "_closedTabs").iter().filter_map(|c| c.get("state")).for_each(|t| push(t, "Ferme"));
    }
    for win in arr(&json, "_closedWindows") {
        arr(&win, "tabs").iter().for_each(|t| push(t, "Ferme"));
    }
    Ok(vec![Category::new("Onglets ouverts (session)", &["URL", "Titre", "Date", "Etat"], out)])
}

/// Safari iOS `BrowserState.db` : onglets ouverts, dont navigation privée.
pub fn safari_tabs(db: &crate::db::ReadOnlyDb) -> R<Vec<Category>> {
    let private = if db.columns("tabs").contains("private_browsing") { "private_browsing" } else { "0" };
    let sql = format!("SELECT url, title, last_viewed_time, {private} FROM tabs ORDER BY last_viewed_time DESC");
    let mut st = db.conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            let mut x = Row::new();
            x.set("URL", Cell::opt_text(r.get(0)?));
            x.set("Titre", Cell::opt_text(r.get(1)?));
            x.set("Date", Cell::opt_time(r.get::<_, Option<f64>>(2)?.and_then(crate::time::from_safari)));
            x.set("Etat", Cell::text("Ouvert"));
            x.set("Navigation privee", Cell::text(if r.get::<_, Option<i64>>(3)?.unwrap_or(0) != 0 { "Oui" } else { "Non" }));
            Ok(x)
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    Ok(vec![Category::new("Onglets ouverts (session)", &["URL", "Titre", "Date", "Etat", "Navigation privee"], rows)])
}
