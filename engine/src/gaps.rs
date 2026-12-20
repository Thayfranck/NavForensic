//! Effacements trahis par la numérotation : les identifiants des tables
//! d'historique se suivent ; un trou, ou un compteur `sqlite_sequence` plus
//! grand que le dernier identifiant, signale des lignes supprimées. Les dates
//! des lignes qui encadrent le trou bornent le moment des visites disparues.
//! Indice à recouper : l'expiration automatique (Chromium, 90 jours) supprime
//! aussi les plus anciennes lignes.

use crate::db::ReadOnlyDb;
use crate::model::{Category, Cell, Row};

pub const GAP_CATEGORY: &str = "Effacements detectes (identifiants manquants)";
pub const GAP_COLUMNS: &[&str] = &["Table", "Position", "Premier id manquant", "Dernier id manquant", "Lignes manquantes", "Date avant", "Date apres"];
const MAX_GAPS: usize = 5000;

/// (table, colonne date, conversion vers ms Unix, taille minimale d'un trou signalé au milieu)
type Spec = (&'static str, &'static str, fn(i64) -> Option<i64>, i64);

// Tables de visites et de téléchargements seulement : les tables d'URL
// (urls, moz_places) sont élaguées en continu par le navigateur lui-même.
const CHROMIUM: &[Spec] = &[
// Chromium n'expire que les plus anciennes visites (début de table) : tout trou au
// milieu compte. Firefox retire lui-même des visites isolées : seuls les blocs comptent.
    ("visits", "visit_time", crate::time::from_webkit, 1),
    ("downloads", "start_time", crate::time::from_webkit, 1),
];
const FIREFOX: &[Spec] = &[("moz_historyvisits", "visit_date", crate::time::from_prtime, 10)];

fn row(table: &str, pos: &str, first: i64, last: i64, before: Option<i64>, after: Option<i64>) -> Row {
    let mut r = Row::new();
    r.set("Table", Cell::text(table));
    r.set("Position", Cell::text(pos));
    r.set("Premier id manquant", Cell::Int(first));
    r.set("Dernier id manquant", Cell::Int(last));
    r.set("Lignes manquantes", Cell::Int(last - first + 1));
    r.set("Date avant", Cell::opt_time(before));
    r.set("Date apres", Cell::opt_time(after));
    r
}

/// Trous d'une suite (id, date) triée par id, plus la fin signalée par `seq` ; vrai si `max` a interrompu la liste.
pub fn gaps_of(table: &str, ids: &[(i64, Option<i64>)], seq: Option<i64>, min_mid: i64, max: usize) -> (Vec<Row>, bool) {
    let mut out = Vec::new();
    let Some(&(first, first_t)) = ids.first() else { return (out, false) };
    if first > 1 {
        out.push(row(table, "Debut (expiration ou effacement)", 1, first - 1, None, first_t));
    }
    for w in ids.windows(2) {
        let ((a, ta), (b, tb)) = (w[0], w[1]);
        if b - a - 1 >= min_mid {
            if out.len() >= max {
                return (out, true);
            }
            out.push(row(table, "Milieu", a + 1, b - 1, ta, tb));
        }
    }
    let (last, last_t) = *ids.last().unwrap();
    if let Some(s) = seq.filter(|&s| s > last) {
        out.push(row(table, "Fin (dernieres lignes effacees)", last + 1, s, last_t, None));
    }
    (out, false)
}

fn table_gaps(db: &ReadOnlyDb, specs: &[Spec], notes: &mut Vec<String>) -> Vec<Row> {
    let tables = db.table_names();
    let mut out = Vec::new();
    for &(table, col, conv, min_mid) in specs {
        if !tables.contains(table) || !db.columns(table).contains(col) {
            continue;
        }
        let sql = format!("SELECT id, {col} FROM {table} ORDER BY id");
        let Ok(mut st) = db.conn.prepare(&sql) else { continue };
        let ids: Vec<(i64, Option<i64>)> = st
            .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?.and_then(conv))))
            .map(|it| it.flatten().collect())
            .unwrap_or_default();
        let seq = if tables.contains("sqlite_sequence") {
            db.conn.query_row("SELECT seq FROM sqlite_sequence WHERE name = ?1", [table], |r| r.get::<_, i64>(0)).ok()
        } else {
            None
        };
        let (rows, cut) = gaps_of(table, &ids, seq, min_mid, MAX_GAPS);
        if cut {
            notes.push(format!("Effacements détectés (table {table}) : arrêt à {MAX_GAPS} trous, liste partielle."));
        }
        out.extend(rows);
    }
    out
}

/// Catégorie d'effacements pour une base d'historique Chromium ou Firefox.
pub fn history_gaps(db: &ReadOnlyDb, firefox: bool, notes: &mut Vec<String>) -> Option<Category> {
    let rows = table_gaps(db, if firefox { FIREFOX } else { CHROMIUM }, notes);
    (!rows.is_empty()).then(|| Category::new(GAP_CATEGORY, GAP_COLUMNS, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trous_debut_milieu_fin() {
        let ids = [(3, Some(30)), (4, Some(40)), (9, Some(90)), (10, Some(100))];
        let (r, cut) = gaps_of("urls", &ids, Some(15), 1, MAX_GAPS);
        assert!(!cut);
        let v: Vec<(i64, i64, String)> = r
            .iter()
            .map(|x| {
                let g = |c| match x.get(c) {
                    Some(Cell::Int(i)) => *i,
                    _ => -1,
                };
                (g("Premier id manquant"), g("Dernier id manquant"), x.get("Position").unwrap().as_search())
            })
            .collect();
        assert_eq!(v[0], (1, 2, "Debut (expiration ou effacement)".into()));
        assert_eq!(v[1], (5, 8, "Milieu".into()));
        assert_eq!(v[2], (11, 15, "Fin (dernieres lignes effacees)".into()));
        assert_eq!(r[1].get("Date avant").and_then(|c| c.time_ms()), Some(40));
        assert_eq!(r[1].get("Date apres").and_then(|c| c.time_ms()), Some(90));
    }

    #[test]
    fn suite_continue_sans_trou() {
        assert!(gaps_of("visits", &[(1, None), (2, None), (3, None)], Some(3), 1, MAX_GAPS).0.is_empty());
        // Seuil : un trou isolé d'une ligne est ignoré quand on exige des blocs.
        assert!(gaps_of("v", &[(1, None), (3, None)], None, 10, MAX_GAPS).0.is_empty());
    }

    #[test]
    fn plafond_signale_seulement_si_des_trous_manquent() {
        let ids: Vec<(i64, Option<i64>)> = [1, 3, 5, 7].map(|i| (i, None)).to_vec(); // 3 trous
        let (r, cut) = gaps_of("visits", &ids, None, 1, 3);
        assert_eq!((r.len(), cut), (3, false));
        let (r, cut) = gaps_of("visits", &ids, None, 1, 2);
        assert_eq!((r.len(), cut), (2, true));
    }
}
