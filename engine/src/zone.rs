//! Origine des fichiers téléchargés : flux NTFS `Zone.Identifier` (zone de
//! sécurité, page d'origine, URL du fichier). Survit à l'effacement de
//! l'historique du navigateur. Les flux relevés (image E01 ou poste local) sont
//! consignés dans un fichier `*.nfzone.tsv`, chargé comme une base ordinaire.

use crate::model::{Category, Cell, Row};
use std::path::Path;

pub const ZONE_SUFFIX: &str = ".nfzone.tsv";
pub const ZONE_BROWSER: &str = "Windows (Zone.Identifier)";
pub const ZONE_CATEGORY: &str = "Fichiers telecharges (Zone.Identifier)";
const HEADER: &str = "#NavForensics Zone.Identifier v1";

/// (zone, page d'origine, URL du fichier) d'un flux Zone.Identifier.
pub fn parse_zone(text: &str) -> (Option<i64>, String, String) {
    let (mut zone, mut referrer, mut host) = (None, String::new(), String::new());
    for line in text.lines() {
        if let Some((k, v)) = line.split_once('=') {
            match k.trim().to_ascii_lowercase().as_str() {
                "zoneid" => zone = v.trim().parse().ok(),
                "referrerurl" => referrer = v.trim().to_string(),
                "hosturl" => host = v.trim().to_string(),
                _ => {}
            }
        }
    }
    (zone, referrer, host)
}

fn zone_label(z: Option<i64>) -> String {
    match z {
        Some(0) => "0 - Ordinateur local".into(),
        Some(1) => "1 - Intranet".into(),
        Some(2) => "2 - Sites de confiance".into(),
        Some(3) => "3 - Internet".into(),
        Some(4) => "4 - Sites restreints".into(),
        Some(n) => n.to_string(),
        None => "?".into(),
    }
}

fn clean(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

/// Écrit les flux relevés : (chemin du fichier, taille, contenu du flux).
pub fn write_tsv(path: &Path, found: &[(String, u64, String)]) -> std::io::Result<()> {
    let mut s = String::from(HEADER);
    s.push('\n');
    for (file, size, ads) in found {
        let (z, r, h) = parse_zone(ads);
        s.push_str(&format!("{}\t{size}\t{}\t{}\t{}\n", clean(file), z.map(|z| z.to_string()).unwrap_or_default(), clean(&r), clean(&h)));
    }
    std::fs::write(path, s)
}

pub fn is_zone_file(path: &Path) -> bool {
    path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.to_ascii_lowercase().ends_with(ZONE_SUFFIX))
}

pub fn zone_categories(path: &Path) -> Result<Vec<Category>, String> {
    let txt = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let rows = txt
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            let g = |i: usize| f.get(i).copied().unwrap_or("").to_string();
            let mut r = Row::new();
            r.set("Fichier", Cell::text(g(0)));
            r.set("Taille", Cell::opt_int(g(1).parse().ok()));
            r.set("Zone", Cell::text(zone_label(g(2).parse().ok())));
            r.set("URL", Cell::text(g(4)));
            r.set("Page d'origine", Cell::text(g(3)));
            r
        })
        .collect();
    Ok(vec![Category::new(ZONE_CATEGORY, &["Fichier", "Taille", "Zone", "URL", "Page d'origine"], rows)])
}

/// Flux Zone.Identifier des fichiers d'un dossier local (Windows), hors AppData.
pub fn collect_local(root: &Path, max_files: usize) -> Vec<(String, u64, String)> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    let mut seen = 0usize;
    while let Some((d, depth)) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(ft) = e.file_type() else { continue };
            let p = e.path();
            if ft.is_dir() {
                if depth < 16 && !e.file_name().to_string_lossy().eq_ignore_ascii_case("AppData") {
                    stack.push((p, depth + 1));
                }
            } else if ft.is_file() {
                seen += 1;
                if seen > max_files {
                    return out;
                }
                if let Ok(ads) = std::fs::read_to_string(format!("{}:Zone.Identifier", p.display())) {
                    out.push((p.display().to_string(), e.metadata().map(|m| m.len()).unwrap_or(0), ads));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aller_retour_tsv() {
        let ads = "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://site.fr/page\r\nHostUrl=https://cdn.site.fr/x.zip\r\n";
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("vol".to_string() + ZONE_SUFFIX);
        write_tsv(&p, &[("Users/u/Downloads/x.zip".into(), 42, ads.into())]).unwrap();
        assert!(is_zone_file(&p));
        let c = zone_categories(&p).unwrap();
        let r = &c[0].rows[0];
        assert_eq!(r.get("Zone").unwrap().as_search(), "3 - Internet");
        assert_eq!(r.get("URL").unwrap().as_search(), "https://cdn.site.fr/x.zip");
        assert_eq!(r.get("Page d'origine").unwrap().as_search(), "https://site.fr/page");
        assert_eq!(r.get("Fichier").unwrap().as_search(), "Users/u/Downloads/x.zip");
    }

    #[cfg(windows)]
    #[test]
    fn flux_local_lu() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("x.zip");
        std::fs::write(&f, b"x").unwrap();
        std::fs::write(format!("{}:Zone.Identifier", f.display()), "[ZoneTransfer]\nZoneId=3\nHostUrl=https://a.fr/x.zip\n").unwrap();
        std::fs::create_dir_all(t.path().join("AppData")).unwrap();
        let g = t.path().join("AppData").join("y.zip");
        std::fs::write(&g, b"y").unwrap();
        std::fs::write(format!("{}:Zone.Identifier", g.display()), "ZoneId=3\n").unwrap();
        let found = collect_local(t.path(), 1000);
        assert_eq!(found.len(), 1, "AppData exclu");
        assert_eq!(parse_zone(&found[0].2).2, "https://a.fr/x.zip");
    }
}
