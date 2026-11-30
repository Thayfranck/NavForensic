//! Fichier de cas (.nfcase) : sources déclarées, tags et empreintes attendues.

use crate::model::Artifact;
use crate::report::CaseInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SourceSpec {
    pub scelle: String,
    /// "fichiers" | "dossier" | "e01" | "cache" | "auto"
    pub kind: String,
    pub paths: Vec<String>,
    pub deep: bool,
    pub added_ms: i64,
}

#[derive(Serialize, Deserialize)]
pub struct CaseFile {
    pub format: u32,
    pub app_version: String,
    pub case: CaseInfo,
    pub sources: Vec<SourceSpec>,
    pub tags: serde_json::Value,
    /// "evidence #n" -> sha256
    pub hashes: BTreeMap<String, String>,
}

/// Clé "evidence #n" (n = rang 1.. parmi les bases de même libellé, dans l'ordre de chargement) :
/// plusieurs profils portent le même libellé (« Default / History »).
pub fn hashes_of(arts: &[Artifact]) -> BTreeMap<String, String> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    arts.iter()
        .filter(|a| a.sha256 != "—")
        .map(|a| {
            let n = count.entry(&a.evidence).or_default();
            *n += 1;
            (format!("{} #{n}", a.evidence), a.sha256.clone())
        })
        .collect()
}

pub fn compare_hashes(saved: &BTreeMap<String, String>, now: &[Artifact], missing_paths: &[String]) -> Vec<String> {
    let cur = hashes_of(now);
    let mut out: Vec<String> = missing_paths.iter().map(|p| format!("Source introuvable : {p}")).collect();
    for (ev, h) in saved {
        match cur.get(ev) {
            Some(c) if c != h => out.push(format!("Empreinte différente : {ev}")),
            Some(_) => {}
            None => out.push(format!("Base absente au rechargement : {ev}")),
        }
    }
    out.sort();
    out
}

pub fn save_case(path: &Path, file: &CaseFile) -> Result<(), String> {
    let json = serde_json::to_string_pretty(file).map_err(|e| e.to_string())?;
    // écriture atomique : un cas existant n'est jamais tronqué par un échec
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn read_case(path: &Path) -> Result<CaseFile, String> {
    let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let n = v.get("format").and_then(|f| f.as_u64()).unwrap_or(0);
    if n != 1 {
        return Err(format!("Format de cas non pris en charge : {n}"));
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(ev: &str, sha: &str) -> Artifact {
        Artifact {
            evidence: ev.into(),
            path: String::new(),
            sha256: sha.into(),
            browser: String::new(),
            kind: String::new(),
            categories: vec![],
            notes: vec![],
        }
    }

    #[test]
    fn aller_retour_fichier_de_cas() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.nfcase");
        let mut hashes = BTreeMap::new();
        hashes.insert("S1/a #1".to_string(), "h1".to_string());
        let f = CaseFile {
            format: 1,
            app_version: "2.13.0".into(),
            case: CaseInfo::default(),
            sources: vec![SourceSpec { scelle: "S1".into(), kind: "e01".into(), paths: vec!["D:/i.E01".into()], deep: true, added_ms: 5 }],
            tags: serde_json::json!([]),
            hashes,
        };
        save_case(&p, &f).unwrap();
        let g = read_case(&p).unwrap();
        assert_eq!(g.sources, f.sources);
        assert_eq!(g.hashes, f.hashes);
    }

    #[test]
    fn format_inconnu_refuse() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("c.nfcase");
        std::fs::write(&p, r#"{"format":2}"#).unwrap();
        let e = read_case(&p).err().unwrap();
        assert!(e.contains("Format de cas non pris en charge"), "{e}");
    }

    #[test]
    fn comparer_empreintes_signale_absente_et_modifiee() {
        let mut saved = BTreeMap::new();
        saved.insert("S1/a #1".to_string(), "h1".to_string());
        saved.insert("S1/b #1".to_string(), "h2".to_string());
        let now = [art("S1/a", "h1x")];
        let r = compare_hashes(&saved, &now, &["D:/img.E01".to_string()]);
        assert_eq!(
            r,
            vec![
                "Base absente au rechargement : S1/b #1".to_string(),
                "Empreinte différente : S1/a #1".to_string(),
                "Source introuvable : D:/img.E01".to_string(),
            ]
        );
    }

    #[test]
    fn libelles_identiques_gardes_separement() {
        let ev = "Default / History";
        let saved = hashes_of(&[art(ev, "h1"), art("x", "—"), art(ev, "h2")]);
        assert_eq!(saved.len(), 2);
        let r = compare_hashes(&saved, &[art(ev, "h1"), art(ev, "h2x")], &[]);
        assert_eq!(r, vec![format!("Empreinte différente : {ev} #2")]);
    }
}
