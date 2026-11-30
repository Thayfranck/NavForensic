//! Tor Browser : fichiers `state` (activite du client Tor) et `torrc` (configuration).
use crate::model::{Category, Cell, Row};
use regex::Regex;
use std::path::Path;

const TORRC_RE: &str = r"(?im)^\s*(?:SocksPort|ControlPort|DataDirectory|HiddenServiceDir|ClientOnionAuthDir|UseBridges|Bridge|ClientTransportPlugin)\s+\S";

pub fn is_tor_state(head: &[u8]) -> bool {
    head.starts_with(b"# Tor state file")
}

/// Au moins 2 directives torrc reconnaissables (evite les faux positifs sur un fichier texte quelconque).
pub fn is_torrc_text(text: &str) -> bool {
    static RE: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| Regex::new(TORRC_RE).unwrap()).find_iter(text).count() >= 2
}

/// Date UTC `YYYY-MM-DD HH:MM:SS` ou `YYYY-MM-DDTHH:MM:SS` -> ms epoch.
fn parse_date(s: &str) -> Option<i64> {
    let s = s.trim().replace('T', " ");
    chrono::NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S")
        .ok()
        .map(|d| d.and_utc().timestamp_millis())
}

fn state_row(element: &str, valeur: &str, date: Option<i64>) -> Row {
    let mut r = Row::new();
    r.set("Element", Cell::text(element));
    r.set("Valeur", Cell::text(valeur));
    r.set("Date", Cell::opt_time(date));
    r
}

pub fn tor_state(path: &Path) -> Result<Vec<Category>, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for line in txt.lines() {
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        let rest = rest.trim();
        match key {
            "LastWritten" => rows.push(state_row("Derniere ecriture (dernier usage de Tor)", "", parse_date(rest))),
            "TorVersion" => rows.push(state_row("Version Tor", rest, None)),
            "Guard" => {
                let f = |k: &str| {
                    rest.split_whitespace().find_map(|t| t.strip_prefix(k).and_then(|v| v.strip_prefix('=')))
                };
                let date = f("confirmed_on").or(f("sampled_on")).and_then(parse_date);
                let val = format!("{} ({})", f("nickname").unwrap_or(""), f("rsa_id").unwrap_or(""));
                rows.push(state_row("Noeud de garde", &val, date));
            }
            "TransportProxy" => rows.push(state_row("Transport (pont)", rest, None)),
            _ => {}
        }
    }
    Ok(vec![Category::new("Activite Tor (state)", &["Element", "Valeur", "Date"], rows)])
}

pub fn tor_torrc(path: &Path) -> Result<Vec<Category>, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut rows = Vec::new();
    for line in txt.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let (d, v) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let mut r = Row::new();
        r.set("Directive", Cell::text(d));
        r.set("Valeur", Cell::text(v.trim()));
        rows.push(r);
    }
    Ok(vec![Category::new("Configuration Tor (torrc)", &["Directive", "Valeur"], rows)])
}
