//! Export de tous les artefacts chargés dans une seule base SQLite.
//!
//! Schéma relationnel :
//! - `artefacts` (1) → `categories` (n) → `lignes` (n) : contenu brut de chaque source ;
//! - `chronologie`, `telechargements`, `domaines`, `medias_consultes` : vues unifiées
//!   tous navigateurs, liées aux sources par la colonne `navigateur` ;
//! - `bibliotheque` : requêtes prêtes à l'emploi ;
//! - `meta` : paramètres de l'export.

use crate::model::{Artifact, Cell, Row};
use rusqlite::{params, Connection, Transaction};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE meta (cle TEXT PRIMARY KEY, valeur TEXT);
CREATE TABLE artefacts (
    id INTEGER PRIMARY KEY, navigateur TEXT, preuve TEXT, chemin TEXT, sha256 TEXT, nature TEXT);
CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    artefact_id INTEGER NOT NULL REFERENCES artefacts(id),
    nom TEXT, colonnes TEXT, nb_lignes INTEGER);
CREATE TABLE lignes (
    id INTEGER PRIMARY KEY,
    categorie_id INTEGER NOT NULL REFERENCES categories(id),
    artefact_id INTEGER NOT NULL REFERENCES artefacts(id),
    valeurs TEXT);
CREATE INDEX idx_categories_artefact ON categories(artefact_id);
CREATE INDEX idx_lignes_categorie ON lignes(categorie_id);
CREATE INDEX idx_lignes_artefact ON lignes(artefact_id);
CREATE TABLE bibliotheque (
    id INTEGER PRIMARY KEY, categorie TEXT, titre TEXT, description TEXT, requete TEXT);
";

/// Requêtes prêtes à l'emploi : (catégorie, titre, description, requête).
pub const BIBLIOTHEQUE: &[(&str, &str, &str, &str)] = &[
    ("Vue d'ensemble", "Volumes par source",
     "Nombre de lignes extraites par artefact (jointure artefacts / lignes).",
     "SELECT a.navigateur, a.preuve, a.chemin, COUNT(l.id) AS lignes FROM artefacts a LEFT JOIN lignes l ON l.artefact_id = a.id GROUP BY a.id ORDER BY lignes DESC;"),
    ("Vue d'ensemble", "Activité par navigateur",
     "Nombre d'événements chronologiques par navigateur.",
     "SELECT navigateur, COUNT(*) AS evenements FROM chronologie GROUP BY navigateur ORDER BY evenements DESC;"),
    ("Vue d'ensemble", "Activité par jour (UTC)",
     "Événements par jour, tous navigateurs confondus.",
     "SELECT date(date / 1000, 'unixepoch') AS jour, COUNT(*) AS evenements FROM chronologie WHERE date IS NOT NULL GROUP BY jour ORDER BY jour;"),
    ("Navigation", "Domaines les plus visités",
     "Domaines classés par nombre de visites.",
     "SELECT domaine, visites, premier, dernier FROM domaines ORDER BY visites DESC LIMIT 100;"),
    ("Navigation", "Chronologie détaillée",
     "Tous les événements, du plus récent au plus ancien.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, type, detail, source FROM chronologie ORDER BY date DESC;"),
    ("Médias", "Images et vidéos consultées",
     "Médias dont l'URL figure dans l'historique, du plus récent au plus ancien.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, type, domaine, url FROM medias_consultes ORDER BY date DESC;"),
    ("Médias", "Médias par domaine",
     "Nombre d'images et de vidéos consultées par domaine.",
     "SELECT domaine, type, COUNT(*) AS consultations FROM medias_consultes GROUP BY domaine, type ORDER BY consultations DESC;"),
    ("Téléchargements", "Téléchargements",
     "Fichiers téléchargés, avec date, URL et taille.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, fichier, url, taille_o FROM telechargements ORDER BY date DESC;"),
    ("Recherche", "Recherche d'un mot dans toutes les lignes",
     "Remplacer MOT par le terme recherché (LIKE insensible à la casse pour l'ASCII).",
     "SELECT a.navigateur, c.nom AS categorie, l.valeurs FROM lignes l JOIN categories c ON c.id = l.categorie_id JOIN artefacts a ON a.id = l.artefact_id WHERE l.valeurs LIKE '%MOT%' LIMIT 500;"),
    ("Intégrité", "Empreintes des sources",
     "Chemin et SHA-256 de chaque source chargée.",
     "SELECT navigateur, preuve, chemin, sha256 FROM artefacts ORDER BY navigateur;"),
];

#[derive(Debug, Clone, Serialize)]
pub struct SqliteStats {
    pub artefacts: usize,
    pub categories: usize,
    pub lignes: usize,
    pub bibliotheque: usize,
}

/// Nom de colonne SQL : minuscules sans accents, séparateurs remplacés par `_`.
pub fn snake_col(s: &str) -> String {
    let mut out = String::new();
    let mut pending_sep = false;
    for ch in s.to_lowercase().chars().map(deaccent) {
        if ch.is_ascii_alphanumeric() {
            if pending_sep && !out.is_empty() {
                out.push('_');
            }
            out.push(ch);
            pending_sep = false;
        } else {
            pending_sep = true;
        }
    }
    if out.is_empty() { "colonne".into() } else { out }
}

fn deaccent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

/// Crée une table à partir de colonnes et de lignes. Une colonne est INTEGER si sa
/// première valeur non vide est une date ou un entier, TEXT sinon.
fn write_rows(tx: &Transaction, table: &str, columns: &[&str], rows: &[Row]) -> Result<(), String> {
    let names: Vec<String> = columns.iter().map(|c| snake_col(c)).collect();
    let types: Vec<&str> = columns
        .iter()
        .map(|c| {
            let first = rows.iter().filter_map(|r| r.get(c)).find(|v| !matches!(v, Cell::Null));
            match first {
                Some(Cell::Time(_)) | Some(Cell::Int(_)) => "INTEGER",
                _ => "TEXT",
            }
        })
        .collect();
    let defs: Vec<String> = names.iter().zip(&types).map(|(n, t)| format!("\"{n}\" {t}")).collect();
    tx.execute_batch(&format!("CREATE TABLE \"{table}\" ({});", defs.join(", ")))
        .map_err(|e| e.to_string())?;
    let placeholders = (1..=names.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    let sql = format!("INSERT INTO \"{table}\" ({}) VALUES ({placeholders})", quoted.join(", "));
    let mut ins = tx.prepare(&sql).map_err(|e| e.to_string())?;
    for r in rows {
        let vals: Vec<rusqlite::types::Value> = columns
            .iter()
            .map(|c| match r.get(c) {
                None | Some(Cell::Null) => rusqlite::types::Value::Null,
                Some(cell) => match cell {
                    Cell::Time(_) | Cell::Int(_) => match cell.time_ms().or(cell.int_val()) {
                        Some(i) => rusqlite::types::Value::Integer(i),
                        None => rusqlite::types::Value::Text(cell.as_search()),
                    },
                    _ => rusqlite::types::Value::Text(cell.as_search()),
                },
            })
            .collect();
        ins.execute(rusqlite::params_from_iter(vals)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn row_json(r: &Row, columns: &[String]) -> String {
    let mut map = serde_json::Map::new();
    for c in columns {
        let v = match r.get(c) {
            None | Some(Cell::Null) => serde_json::Value::Null,
            Some(cell) => serde_json::Value::String(cell.as_search()),
        };
        map.insert(c.clone(), v);
    }
    serde_json::Value::Object(map).to_string()
}

/// Écrit `dest` (remplacé s'il existe). Retourne les compteurs produits.
pub fn export_sqlite(
    arts: &[Artifact],
    dest: &Path,
    tz: &str,
    noisy: &BTreeSet<String>,
    results: &[crate::report::Section],
) -> Result<SqliteStats, String> {
    let _ = noisy; // l'inclusion des colonnes bruitées suit le réglage de la chronologie
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| e.to_string())?;
    }
    let mut conn = Connection::open(dest).map_err(|e| e.to_string())?;
    conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let (mut n_cat, mut n_lig) = (0usize, 0usize);
    for art in arts {
        tx.execute(
            "INSERT INTO artefacts (navigateur, preuve, chemin, sha256, nature) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![art.browser, art.evidence, art.path, art.sha256, art.kind],
        )
        .map_err(|e| e.to_string())?;
        let aid = tx.last_insert_rowid();
        for cat in &art.categories {
            tx.execute(
                "INSERT INTO categories (artefact_id, nom, colonnes, nb_lignes) VALUES (?1, ?2, ?3, ?4)",
                params![aid, cat.name, cat.columns.join(", "), cat.rows.len() as i64],
            )
            .map_err(|e| e.to_string())?;
            let cid = tx.last_insert_rowid();
            n_cat += 1;
            for r in &cat.rows {
                tx.execute(
                    "INSERT INTO lignes (categorie_id, artefact_id, valeurs) VALUES (?1, ?2, ?3)",
                    params![cid, aid, row_json(r, &cat.columns)],
                )
                .map_err(|e| e.to_string())?;
                n_lig += 1;
            }
        }
    }
    // Vues unifiées tous navigateurs.
    let tl = crate::build_timeline(arts, noisy);
    write_rows(&tx, "chronologie", crate::TIMELINE_COLUMNS, &tl)?;
    let dl = crate::build_downloads(arts);
    write_rows(&tx, "telechargements", crate::DOWNLOADS_COLUMNS, &dl)?;
    let dom = crate::build_domain_summary(arts, noisy);
    write_rows(&tx, "domaines", crate::DOMAIN_COLUMNS, &dom)?;
    let med = crate::build_viewed_media(arts);
    write_rows(&tx, "medias_consultes", crate::MEDIA_VIEW_COLUMNS, &med)?;
    // Résultats cochés à l'export : une table « res_<id> » chacun.
    for sec in results {
        let cols: Vec<&str> = sec.columns.iter().map(String::as_str).collect();
        write_rows(&tx, &format!("res_{}", snake_col(&sec.id)), &cols, &sec.rows)?;
    }
    // Bibliothèque de requêtes.
    for (cat, titre, desc, req) in BIBLIOTHEQUE {
        tx.execute(
            "INSERT INTO bibliotheque (categorie, titre, description, requete) VALUES (?1, ?2, ?3, ?4)",
            params![cat, titre, desc, req],
        )
        .map_err(|e| e.to_string())?;
    }
    let meta = [
        ("outil", format!("NavForensics {}", env!("CARGO_PKG_VERSION"))),
        ("fuseau", tz.to_string()),
        ("date_export_utc", chrono::Utc::now().to_rfc3339()),
        ("nb_artefacts", arts.len().to_string()),
        ("nb_lignes", n_lig.to_string()),
    ];
    for (k, v) in meta {
        tx.execute("INSERT INTO meta (cle, valeur) VALUES (?1, ?2)", params![k, v])
            .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(SqliteStats {
        artefacts: arts.len(),
        categories: n_cat,
        lignes: n_lig,
        bibliotheque: BIBLIOTHEQUE.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;

    fn sample() -> Vec<Artifact> {
        let mut h = Row::new();
        h.set("URL", Cell::text("https://www.exemple.fr/img/photo.jpg"));
        h.set("Titre", Cell::text("Photo"));
        h.set("Date", Cell::Time(1_700_000_000_000));
        Vec::from([Artifact {
            evidence: "E1".into(),
            path: "C:/copie/History".into(),
            sha256: "ab".into(),
            browser: "Chrome".into(),
            kind: "history".into(),
            categories: vec![Category::new("Historique", &["Date", "URL", "Titre"], vec![h])],
            notes: vec![],
        }])
    }

    #[test]
    fn export_relations_et_bibliotheque() {
        let dir = std::env::temp_dir().join(format!("nf_sqlite_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("export.sqlite");
        let st = export_sqlite(&sample(), &p, "Europe/Paris", &BTreeSet::new(), &[]).unwrap();
        assert_eq!((st.artefacts, st.categories, st.lignes), (1, 1, 1));
        let c = Connection::open(&p).unwrap();
        let jointure: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM lignes l JOIN categories c ON c.id = l.categorie_id JOIN artefacts a ON a.id = c.artefact_id",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(jointure, 1);
        let med: i64 = c.query_row("SELECT COUNT(*) FROM medias_consultes", [], |r| r.get(0)).unwrap();
        assert_eq!(med, 1);
        for (_, _, _, req) in BIBLIOTHEQUE {
            c.prepare(req).unwrap_or_else(|e| panic!("requête invalide {req} : {e}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noms_de_colonnes() {
        assert_eq!(snake_col("Dernière utilisation"), "derniere_utilisation");
        assert_eq!(snake_col("Taille (o)"), "taille_o");
    }
}
