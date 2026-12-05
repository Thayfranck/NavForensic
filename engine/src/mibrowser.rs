//! Mi Browser (Xiaomi) : base `browser2.db` (paquets com.mi.globalbrowser,
//! com.android.browser…). Schéma relevé dans l'APK 14.68.1 : `history2`,
//! `bookmarks2`, `history_delete`, `mostvisited`, `most_visited_deleted` ;
//! les versions anciennes (MIUI) ont `history`. Dates en millisecondes Unix.

use crate::db::ReadOnlyDb;
use crate::model::{Category, Cell, Row};
use crate::time::from_unix_ms;

type R<T> = Result<T, String>;

pub const MI_BROWSER: &str = "Mi Browser";

/// Table d'historique Mi Browser présente dans la base, s'il y en a une.
pub fn history_table(db: &ReadOnlyDb) -> Option<&'static str> {
    if db.table_names().contains("history2") {
        Some("history2")
    } else if db.columns("history").contains("user_entered") {
        Some("history")
    } else {
        None
    }
}

fn ms(v: Option<i64>) -> Cell {
    Cell::opt_time(v.and_then(from_unix_ms))
}

fn oui(v: Option<i64>) -> Cell {
    Cell::text(if v.unwrap_or(0) != 0 { "Oui" } else { "Non" })
}

/// Lignes d'une requête : chaque colonne lue en texte ou en entier selon `f`.
fn rows<F>(db: &ReadOnlyDb, sql: &str, f: F) -> R<Vec<Row>>
where
    F: Fn(&rusqlite::Row) -> rusqlite::Result<Row>,
{
    let mut stmt = db.conn.prepare(sql).map_err(|e| e.to_string())?;
    let it = stmt.query_map([], |r| f(r)).map_err(|e| e.to_string())?;
    it.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())
}

pub fn mi_browser(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let tables = db.table_names();
    let mut cats = Vec::new();

    if let Some(t) = history_table(db) {
        let sql = format!("SELECT url, title, date, created, visits, user_entered FROM {t} ORDER BY date DESC");
        let out = rows(db, &sql, |r| {
            let mut rr = Row::new();
            rr.set("URL", Cell::opt_text(r.get(0)?));
            rr.set("Titre", Cell::opt_text(r.get(1)?));
            rr.set("Date visite", ms(r.get(2)?));
            rr.set("Premiere visite", ms(r.get(3)?));
            rr.set("Visites", Cell::opt_int(r.get(4)?));
            rr.set("Saisie manuelle", oui(r.get(5)?));
            Ok(rr)
        })?;
        cats.push(Category::new(
            "Visites",
            &["URL", "Titre", "Date visite", "Premiere visite", "Visites", "Saisie manuelle"],
            out,
        ));
    }

    if tables.contains("bookmarks2") {
        let out = rows(
            db,
            "SELECT title, url, created, modified, deleted FROM bookmarks2 WHERE folder = 0 ORDER BY created DESC",
            |r| {
                let mut rr = Row::new();
                rr.set("Titre", Cell::opt_text(r.get(0)?));
                rr.set("URL", Cell::opt_text(r.get(1)?));
                rr.set("Ajoute", ms(r.get(2)?));
                rr.set("Modifie", ms(r.get(3)?));
                rr.set("Supprime", oui(r.get(4)?));
                Ok(rr)
            },
        )?;
        cats.push(Category::new("Marque-pages", &["Titre", "URL", "Ajoute", "Modifie", "Supprime"], out));
    }

    // Journal des effacements : l'entrée d'historique a disparu, sa trace reste.
    if tables.contains("history_delete") {
        let out = rows(db, "SELECT delete_id, modified FROM history_delete ORDER BY modified DESC", |r| {
            let mut rr = Row::new();
            rr.set("Entree supprimee (_id)", Cell::opt_int(r.get(0)?));
            rr.set("Date suppression", ms(r.get(1)?));
            Ok(rr)
        })?;
        cats.push(Category::new("Historique supprime (journal)", &["Entree supprimee (_id)", "Date suppression"], out));
    }

    let mut top = Vec::new();
    if tables.contains("mostvisited") {
        top.extend(rows(db, "SELECT title, url, date FROM mostvisited", |r| {
            let mut rr = Row::new();
            rr.set("Titre", Cell::opt_text(r.get(0)?));
            rr.set("URL", Cell::opt_text(r.get(1)?));
            rr.set("Date", ms(r.get(2)?));
            rr.set("Retire", Cell::text("Non"));
            Ok(rr)
        })?);
    }
    if tables.contains("most_visited_deleted") {
        top.extend(rows(db, "SELECT title, url, deleted_time FROM most_visited_deleted", |r| {
            let mut rr = Row::new();
            rr.set("Titre", Cell::opt_text(r.get(0)?));
            rr.set("URL", Cell::opt_text(r.get(1)?));
            rr.set("Date", ms(r.get(2)?));
            rr.set("Retire", Cell::text("Oui"));
            Ok(rr)
        })?);
    }
    if !top.is_empty() {
        cats.push(Category::new("Sites les plus visites", &["Titre", "URL", "Date", "Retire"], top));
    }
    Ok(cats)
}
