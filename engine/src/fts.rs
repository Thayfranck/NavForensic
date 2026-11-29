//! Index plein texte FTS5 en mémoire sur toutes les cellules des artefacts.
//! Construit à la demande ; la base est en mémoire et jetée après la requête.

use crate::model::{Artifact, Cell, Row};
use rusqlite::{params, Connection};

pub const FTS_COLUMNS: &[&str] = &["Navigateur", "Catégorie", "Extrait"];

fn row_text(r: &Row) -> String {
    let mut parts: Vec<String> = r
        .values
        .values()
        .filter(|c| !matches!(c, Cell::Null))
        .map(|c| c.as_search())
        .filter(|s| !s.is_empty())
        .collect();
    parts.sort();
    parts.join(" | ")
}

/// Recherche FTS5 (syntaxe native : mots, "expression exacte", AND/OR/NOT, préfixe*).
/// Les accents et la casse sont ignorés (unicode61 remove_diacritics 2).
pub fn fts_search(arts: &[Artifact], query: &str, max: usize) -> Result<Vec<Row>, String> {
    let q = query.trim();
    if q.is_empty() {
        return Ok(Vec::new());
    }
    let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
    conn.execute_batch(
        "CREATE VIRTUAL TABLE docs USING fts5(\
            browser UNINDEXED, categorie UNINDEXED, corps, \
            tokenize = 'unicode61 remove_diacritics 2');",
    )
    .map_err(|e| format!("FTS5 indisponible : {e}"))?;
    {
        let tx = conn.unchecked_transaction().map_err(|e| e.to_string())?;
        {
            let mut ins = tx
                .prepare("INSERT INTO docs(browser, categorie, corps) VALUES (?1, ?2, ?3)")
                .map_err(|e| e.to_string())?;
            for art in arts {
                for cat in &art.categories {
                    for r in &cat.rows {
                        let body = row_text(r);
                        if body.is_empty() {
                            continue;
                        }
                        ins.execute(params![art.browser, cat.name, body])
                            .map_err(|e| e.to_string())?;
                    }
                }
            }
        }
        tx.commit().map_err(|e| e.to_string())?;
    }
    let mut stmt = conn
        .prepare(
            "SELECT browser, categorie, snippet(docs, 2, '[', ']', '…', 12) \
             FROM docs WHERE docs MATCH ?1 ORDER BY rank LIMIT ?2",
        )
        .map_err(|e| format!("Requête invalide : {e}"))?;
    let rows = stmt
        .query_map(params![q, max as i64], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| format!("Requête invalide : {e}"))?;
    let mut out = Vec::new();
    for r in rows {
        let (b, c, s) = r.map_err(|e| format!("Requête invalide : {e}"))?;
        let mut rr = Row::new();
        rr.set("Navigateur", Cell::text(b));
        rr.set("Catégorie", Cell::text(c));
        rr.set("Extrait", Cell::text(s));
        out.push(rr);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;

    fn art() -> Artifact {
        let mut r = Row::new();
        r.set("URL", Cell::text("https://www.exemple.fr/Crème-brûlée"));
        r.set("Titre", Cell::text("Recette de crème brûlée"));
        Artifact {
            evidence: "e".into(),
            path: "p".into(),
            sha256: "0".into(),
            browser: "Chrome".into(),
            kind: "history".into(),
            categories: vec![Category { name: "Historique".into(), columns: vec![], rows: vec![r] }],
            notes: vec![],
        }
    }

    #[test]
    fn recherche_sans_accent_ni_casse() {
        let hits = fts_search(&[art()], "creme", 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].get("Extrait").is_some());
        assert!(fts_search(&[art()], "absent", 10).unwrap().is_empty());
    }
}
