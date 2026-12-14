//! Fichier de cas `.nfcase` (JSON) : informations du cas, sources nommées comme
//! des scellés, marquages et empreintes SHA-256 pour contrôler la réouverture.

use crate::model::Artifact;
use crate::report::CaseInfo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SourceSpec {
    pub scelle: String,
    /// "fichiers" | "dossier" | "e01" | "cache" | "auto"
    pub kind: String,
    pub paths: Vec<String>,
    pub deep: bool,
    pub added_ms: i64,
    /// Recherche .onion dans pagefile.sys / swapfile.sys (images). Absent des anciens dossiers d'affaire.
    #[serde(default)]
    pub swap: bool,
}

#[derive(Serialize, Deserialize)]
pub struct CaseFile {
    pub format: u32,
    pub app_version: String,
    pub case: CaseInfo,
    pub sources: Vec<SourceSpec>,
    pub tags: serde_json::Value,
    /// évidence -> sha256
    pub hashes: BTreeMap<String, String>,
}

/// Clé « évidence #n » (n = rang parmi les bases de même libellé, dans l'ordre de
/// chargement) : plusieurs profils portent le même libellé (« Default / History »).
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

/// Écarts entre les empreintes enregistrées et les bases rechargées, triés.
pub fn compare_hashes(saved: &BTreeMap<String, String>, now: &[Artifact], missing_paths: &[String]) -> Vec<String> {
    let cur = hashes_of(now);
    let mut out: Vec<String> = missing_paths.iter().map(|p| format!("Source introuvable : {p}")).collect();
    for (ev, h) in saved {
        match cur.get(ev) {
            Some(x) if x != h => out.push(format!("Empreinte différente : {ev}")),
            None => out.push(format!("Base absente au rechargement : {ev}")),
            _ => {}
        }
    }
    out.sort();
    out
}

/// Écriture atomique : fichier temporaire puis renommage.
pub fn save_case(path: &Path, file: &CaseFile) -> Result<(), String> {
    let json = serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("nfcase.tmp");
    std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

pub fn read_case(path: &Path) -> Result<CaseFile, String> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    let format = v.get("format").and_then(|f| f.as_u64()).unwrap_or(0);
    if format != 1 {
        return Err(format!("Format de cas non pris en charge : {format}"));
    }
    serde_json::from_value(v).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn art(ev: &str, sha: &str) -> Artifact {
        Artifact {
            evidence: ev.into(),
            path: "x".into(),
            sha256: sha.into(),
            browser: "b".into(),
            kind: "k".into(),
            categories: vec![],
            notes: vec![],
        }
    }

    #[test]
    fn aller_retour_fichier_de_cas() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("c.nfcase");
        let src = SourceSpec { scelle: "S1".into(), kind: "e01".into(), paths: vec!["D:/a.E01".into()], deep: true, added_ms: 5, swap: true };
        let f = CaseFile {
            format: 1,
            app_version: "x".into(),
            case: CaseInfo { numero: "2026/1".into(), ..Default::default() },
            sources: vec![src.clone()],
            tags: serde_json::json!([]),
            hashes: hashes_of(&[art("S1/a", "h1")]),
        };
        save_case(&p, &f).unwrap();
        let r = read_case(&p).unwrap();
        assert_eq!(r.sources, vec![src]);
        assert_eq!(r.hashes, f.hashes);
        assert_eq!(r.case.numero, "2026/1");
    }

    #[test]
    fn libelles_identiques_gardes_separement() {
        let ev = "Default / History";
        let saved = hashes_of(&[art(ev, "h1"), art("x", "—"), art(ev, "h2")]);
        assert_eq!(saved.len(), 2);
        let r = compare_hashes(&saved, &[art(ev, "h1"), art(ev, "h2x")], &[]);
        assert_eq!(r, vec![format!("Empreinte différente : {ev} #2")]);
    }

    #[test]
    fn format_inconnu_refuse() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("c.nfcase");
        std::fs::write(&p, r#"{"format":2}"#).unwrap();
        assert!(read_case(&p).err().unwrap().contains("Format de cas non pris en charge"));
    }

    #[test]
    fn comparer_empreintes_signale_absente_et_modifiee() {
        let saved: BTreeMap<String, String> = [("S1/a #1".into(), "h1".into()), ("S1/b #1".into(), "h2".into())].into();
        let msgs = compare_hashes(&saved, &[art("S1/a", "h1x")], &["D:/img.E01".into()]);
        assert_eq!(
            msgs,
            ["Base absente au rechargement : S1/b #1", "Empreinte différente : S1/a #1", "Source introuvable : D:/img.E01"]
        );
    }
}
