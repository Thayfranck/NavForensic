//! Tor Browser : fichiers `state` (dernier usage, nœuds de garde) et `torrc`.

use crate::model::{Category, Cell, Row};
use std::path::Path;

/// En-tête du fichier `state` écrit par le démon Tor.
pub fn is_tor_state(head: &[u8]) -> bool {
    head.starts_with(b"# Tor state file")
}

/// Texte de configuration Tor : au moins deux directives typiques.
pub fn is_torrc_text(text: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r"(?im)^\s*(?:SocksPort|ControlPort|DataDirectory|HiddenServiceDir|ClientOnionAuthDir|UseBridges|Bridge|ClientTransportPlugin)\s+\S").unwrap()
    })
    .find_iter(text)
    .nth(1)
    .is_some()
}

/// Date UTC `YYYY-MM-DD HH:MM:SS` (ou avec `T`) → ms Unix.
fn tor_date(s: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(&s.replace('T', " "), "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|d| d.and_utc().timestamp_millis())
}

fn row(el: &str, val: &str, date: Option<i64>, line: &str) -> Row {
    let mut r = Row::new();
    r.set("Element", Cell::text(el));
    r.set("Valeur", Cell::text(val));
    r.set("Date", Cell::opt_time(date));
    r.raw("Ligne", line);
    r
}

pub fn tor_state(path: &Path) -> Result<Vec<Category>, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for line in txt.lines() {
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "LastWritten" => rows.push(row("Derniere ecriture (dernier usage de Tor)", "", tor_date(rest), line)),
            "TorVersion" => rows.push(row("Version Tor", rest, None, line)),
            "TransportProxy" => rows.push(row("Transport (pont)", rest, None, line)),
            "Guard" => {
                let kv = |k: &str| {
                    rest.split_whitespace().find_map(|t| t.strip_prefix(k).and_then(|v| v.strip_prefix('=')))
                };
                let val = format!("{} ({})", kv("nickname").unwrap_or("?"), kv("rsa_id").unwrap_or("?"));
                let date = kv("confirmed_on").or(kv("sampled_on")).and_then(tor_date);
                rows.push(row("Noeud de garde", &val, date, line));
            }
            _ => {}
        }
    }
    Ok(vec![Category::new("Activite Tor (state)", &["Element", "Valeur", "Date"], rows)])
}

pub fn tor_torrc(path: &Path) -> Result<Vec<Category>, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let rows = txt
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| {
            let (d, v) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
            let mut r = Row::new();
            r.set("Directive", Cell::text(d));
            r.set("Valeur", Cell::text(v.trim()));
            r
        })
        .collect();
    Ok(vec![Category::new("Configuration Tor (torrc)", &["Directive", "Valeur"], rows)])
}
