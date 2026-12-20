//! Import d'une liste de surveillance (IOC) et recherche des correspondances.
//!
//! L'enquêteur fournit une liste d'indicateurs (un par ligne) : domaines,
//! URLs, courriels, adresses de cryptomonnaie, numéros, mots-clés. Le module
//! en déduit le type (ou le prend tel quel), puis recherche chaque indicateur
//! dans toutes les sources chargées et rassemble les correspondances.

use crate::model::{Artifact, Cell, Row};
use std::collections::HashSet;

pub const IOC_COLUMNS: &[&str] =
    &["Indicateur", "Type", "Navigateur", "Catégorie", "Colonne", "Valeur"];

/// Nombre maximal de correspondances (garde-fou).
pub const MAX_MATCHES: usize = 100_000;

#[derive(Clone, Debug)]
pub struct Ioc {
    pub value: String,
    pub kind: String,
}

/// Analyse le texte d'une liste de surveillance (un indicateur par ligne).
/// Les lignes vides et celles commençant par `#` sont ignorées. Une ligne
/// peut s'écrire `valeur` (type déduit) ou `valeur | type` (type imposé).
pub fn parse_iocs(text: &str) -> Vec<Ioc> {
    let t = text.trim_start_matches('\u{feff}').trim_start();
    if t.starts_with('{') || t.starts_with('[') {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(t) {
            let mut out = Vec::new();
            json_hashes(&v, "", &mut out, 0);
            return out;
        }
    }
    let mut out = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if l.is_empty() || l.starts_with('#') {
            continue;
        }
        let (value, kind) = match l.split_once('|') {
            Some((v, k)) => (v.trim().to_string(), k.trim().to_string()),
            None => (l.to_string(), String::new()),
        };
        if value.is_empty() {
            continue;
        }
        let kind = if kind.is_empty() {
            detect_kind(&value)
        } else {
            kind
        };
        out.push(Ioc { value, kind });
    }
    out
}

/// Liste d'empreintes JSON (Project VIC / VICS, CAID, export maison) : toute valeur hexadécimale
/// rangée sous une clé MD5, SHA1, SHA256, ED2K ou BTH, avec la catégorie de l'objet s'il en a une.
fn json_hashes(v: &serde_json::Value, cat: &str, out: &mut Vec<Ioc>, depth: u32) {
    use serde_json::Value;
    match v {
        Value::Array(a) if depth < 16 => a.iter().for_each(|x| json_hashes(x, cat, out, depth + 1)),
        Value::Object(m) if depth < 16 => {
            let own = m.iter().find(|(k, _)| k.eq_ignore_ascii_case("category")).map(|(_, c)| match c {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            });
            let cat = own.as_deref().unwrap_or(cat);
            for (k, x) in m {
                let ku = k.to_ascii_uppercase();
                match x {
                    Value::String(s) if ["MD5", "SHA1", "SHA256", "ED2K", "BTH"].contains(&ku.as_str()) && hash_len(s) => {
                        let kind = if cat.is_empty() { format!("Hash {ku}") } else { format!("Hash {ku} (categorie {cat})") };
                        out.push(Ioc { value: s.to_ascii_lowercase(), kind });
                    }
                    _ => json_hashes(x, cat, out, depth + 1),
                }
            }
        }
        _ => {}
    }
}

/// Empreinte hexadécimale MD5 / MD4 (ED2K), SHA-1 ou SHA-256.
fn hash_len(s: &str) -> bool {
    matches!(s.len(), 32 | 40 | 64) && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Déduit le type d'un indicateur à partir de sa forme.
fn detect_kind(v: &str) -> String {
    let low = v.to_ascii_lowercase();
    if hash_len(v) {
        match v.len() {
            32 => "Hash MD5 / ED2K",
            40 => "Hash SHA1 / BTH",
            _ => "Hash SHA256",
        }
        .into()
    } else if low.contains("://") {
        "URL".into()
    } else if v.contains('@') && v.contains('.') && !v.contains(' ') {
        "Email".into()
    } else if looks_crypto(v) {
        "Adresse crypto".into()
    } else if is_mostly_digits(v) && v.chars().filter(|c| c.is_ascii_digit()).count() >= 7 {
        "Numéro".into()
    } else if v.contains('.') && !v.contains(' ') && !v.contains('/') {
        "Domaine".into()
    } else {
        "Mot-clé".into()
    }
}

fn looks_crypto(v: &str) -> bool {
    // Heuristique légère (le typage précis relève du module crypto).
    if let Some(rest) = v.strip_prefix("0x") {
        return rest.len() == 40 && rest.chars().all(|c| c.is_ascii_hexdigit());
    }
    (v.starts_with("bc1") || v.starts_with("ltc1")) && v.len() >= 20
        || (matches!(v.chars().next(), Some('1' | '3' | 'T' | 'L' | 'M' | 'D'))
            && v.len() >= 26
            && v.len() <= 95
            && v.chars().all(|c| c.is_ascii_alphanumeric()))
}

fn is_mostly_digits(v: &str) -> bool {
    let digits = v.chars().filter(|c| c.is_ascii_digit()).count();
    let others = v
        .chars()
        .filter(|c| !c.is_ascii_digit() && !matches!(c, ' ' | '+' | '-' | '.' | '(' | ')'))
        .count();
    digits >= 1 && others == 0
}

/// Recherche toutes les correspondances des indicateurs dans les sources.
pub fn build_ioc_matches(arts: &[Artifact], iocs: &[Ioc]) -> Vec<Row> {
    build_ioc_matches_capped(arts, iocs, MAX_MATCHES).0
}

/// Comme `build_ioc_matches`, limité à `max` lignes ; vrai si des correspondances manquent.
pub fn build_ioc_matches_capped(arts: &[Artifact], iocs: &[Ioc], max: usize) -> (Vec<Row>, bool) {
    let mut out: Vec<Row> = Vec::new();
    let mut seen: HashSet<(String, String, String, String)> = HashSet::new();
    // Empreintes : recherche exacte (une liste VIC compte des millions d'entrées) ;
    // autres indicateurs : recherche de sous-chaîne, pré-normalisés en minuscules.
    let hashes: std::collections::HashMap<String, &Ioc> =
        iocs.iter().filter(|i| hash_len(&i.value)).map(|i| (i.value.to_ascii_lowercase(), i)).collect();
    let needles: Vec<(String, &Ioc)> = iocs
        .iter()
        .filter(|i| !hash_len(&i.value))
        .map(|i| (i.value.to_ascii_lowercase(), i))
        .filter(|(n, _)| !n.is_empty())
        .collect();

    for art in arts {
        for cat in &art.categories {
            for r in &cat.rows {
                for (col, cell) in r.values.iter() {
                    let text = match cell {
                        Cell::Text(s) => s,
                        _ => continue,
                    };
                    let low = text.to_ascii_lowercase();
                    let hits = low
                        .split(|c: char| !c.is_ascii_hexdigit())
                        .filter(|w| hash_len(w))
                        .filter_map(|w| hashes.get(w).map(|i| (w, *i)));
                    let subs = needles.iter().filter(|(n, _)| low.contains(n.as_str())).map(|(n, i)| (n.as_str(), *i));
                    for (_, ioc) in hits.chain(subs) {
                        {
                            let key = (
                                ioc.value.clone(),
                                art.browser.clone(),
                                col.clone(),
                                text.clone(),
                            );
                            if seen.insert(key) {
                                if out.len() >= max {
                                    return (out, true);
                                }
                                let mut row = Row::new();
                                row.set("Indicateur", Cell::text(ioc.value.clone()));
                                row.set("Type", Cell::text(ioc.kind.clone()));
                                row.set("Navigateur", Cell::text(art.browser.clone()));
                                row.set("_chemin", Cell::text(art.path.clone()));
                                row.set("Catégorie", Cell::text(cat.name.clone()));
                                row.set("Colonne", Cell::text(col.clone()));
                                row.set("Valeur", Cell::text(text.clone()));
                                out.push(row);
                            }
                        }
                    }
                }
            }
        }
    }
    (out, false)
}
