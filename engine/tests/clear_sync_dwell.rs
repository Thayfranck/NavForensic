//! Réglages d'effacement, visites synchronisées (Chromium) et temps passé par page (Firefox).
use navforensics_engine as nf;
use nf::model::{Artifact, Category};
use rusqlite::Connection;

const T: i64 = 1_700_000_000_000; // 2023-11-14
fn webkit(ms: i64) -> i64 {
    (ms + 11_644_473_600_000) * 1000
}
fn text(c: &Category, i: usize, col: &str) -> String {
    c.rows[i].get(col).map(|v| v.as_search()).unwrap_or_default()
}
fn cat<'a>(cats: &'a [Category], name: &str) -> &'a Category {
    cats.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("categorie {name} absente"))
}
fn art(categories: Vec<Category>) -> Artifact {
    Artifact { evidence: "S1".into(), path: String::new(), sha256: String::new(), browser: "Chrome".into(), kind: String::new(), categories, notes: vec![] }
}

#[test]
fn chromium_visits_local_or_synced() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("History");
    let c = Connection::open(&p).unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
         CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER, from_visit INTEGER, transition INTEGER, visit_duration INTEGER, originator_cache_guid TEXT);
         CREATE TABLE visit_source(id INTEGER PRIMARY KEY, source INTEGER);
         INSERT INTO urls VALUES (1,'https://a.fr/','A',2,0,{w},0);
         INSERT INTO visits VALUES (1,1,{w},0,0,0,'');
         INSERT INTO visits VALUES (2,1,{w2},0,0,0,'');
         INSERT INTO visits VALUES (3,1,{w3},0,0,0,'Zm9vYmFy');
         INSERT INTO visit_source VALUES (2,0);",
        w = webkit(T),
        w2 = webkit(T + 1000),
        w3 = webkit(T + 2000)
    ))
    .unwrap();
    drop(c);
    let cats = nf::parsers::chromium_history(&nf::db::ReadOnlyDb::open(&p).unwrap()).unwrap();
    let v = cat(&cats, "Visites"); // ordre : date décroissante
    assert_eq!(text(v, 0, "Origine"), "Synchronisee (autre appareil)"); // GUID d'appareil seul
    assert_eq!(text(v, 0, "Appareil d'origine (GUID)"), "Zm9vYmFy");
    assert_eq!(text(v, 1, "Origine"), "Synchronisee (autre appareil)"); // visit_source = 0
    assert_eq!(text(v, 2, "Origine"), "Locale"); // absente de visit_source
    let (_, rows) = nf::build_merged(&[art(cats)], "synced").unwrap();
    assert_eq!(rows.len(), 2);
}

#[test]
fn firefox_dwell_time() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("places.sqlite");
    let c = Connection::open(&p).unwrap();
    c.execute_batch(&format!(
        "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
         CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER, visit_type INTEGER);
         CREATE TABLE moz_places_metadata(id INTEGER PRIMARY KEY, place_id INTEGER, referrer_place_id INTEGER, created_at INTEGER, updated_at INTEGER,
           total_view_time INTEGER, typing_time INTEGER, key_presses INTEGER, scrolling_time INTEGER, scrolling_distance INTEGER, document_type INTEGER, search_query_id INTEGER);
         CREATE TABLE moz_places_metadata_search_queries(id INTEGER PRIMARY KEY, terms TEXT);
         INSERT INTO moz_places VALUES (1,'https://a.fr/','A',1,{pr}),(2,'https://www.google.com/search?q=x','G',1,{pr});
         INSERT INTO moz_historyvisits VALUES (1,0,1,{pr},1);
         INSERT INTO moz_places_metadata_search_queries VALUES (1,'velo electrique');
         INSERT INTO moz_places_metadata VALUES (1,1,2,{t},{t2},95400,12000,48,7000,3200,0,1);",
        pr = T * 1000,
        t = T,
        t2 = T + 120_000
    ))
    .unwrap();
    drop(c);
    let cats = nf::parsers::firefox_places(&nf::db::ReadOnlyDb::open(&p).unwrap()).unwrap();
    let d = cat(&cats, nf::parsers::DWELL_CATEGORY);
    assert_eq!(text(d, 0, "Temps de lecture (s)"), "95");
    assert_eq!(text(d, 0, "Temps de frappe (s)"), "12");
    assert_eq!(text(d, 0, "Touches"), "48");
    assert_eq!(text(d, 0, "Recherche"), "velo electrique");
    assert_eq!(text(d, 0, "Venant de"), "https://www.google.com/search?q=x");
    assert_eq!(d.rows[0].get("Debut").and_then(|c| c.time_ms()), Some(T));
}

#[test]
fn chromium_last_clear_and_options() {
    let prefs = serde_json::json!({
        "browser": {"last_clear_browsing_data_time": webkit(T).to_string(),
                    "clear_data": {"browsing_history": true, "cookies": false, "time_period": 4}},
        "profile": {"default_content_setting_values": {"cookies": 4}}
    });
    let c = nf::traces::chromium_clear_settings(&prefs).unwrap();
    let last = c.rows.iter().find(|r| r.get("Date").and_then(|d| d.time_ms()).is_some()).unwrap();
    // Valeur WebKit lue en f64 : précision à la milliseconde près.
    assert!((last.get("Date").unwrap().time_ms().unwrap() - T).abs() <= 1);
    let all: Vec<String> = c.rows.iter().map(|r| r.get("Signification").unwrap().as_search()).collect();
    assert!(all.iter().any(|s| s == "Fenetre d'effacement : historique de navigation coche"));
    assert!(all.iter().any(|s| s == "Fenetre d'effacement : cookies et donnees de sites non coche"));
    assert!(all.iter().any(|s| s.ends_with("Depuis toujours")));
    assert!(all.iter().any(|s| s == "Cookies et donnees de sites effaces a chaque fermeture"));
    // La date d'effacement apparaît dans la chronologie.
    let tl = nf::build_timeline(&[art(vec![c])], &nf::TIMELINE_CORE.iter().map(|s| s.to_string()).collect());
    assert_eq!(tl.len(), 1);
    assert_eq!(tl[0].get("Type").unwrap().as_search(), "Effacement");
}

#[test]
fn firefox_privacy_prefs() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("prefs.js");
    std::fs::write(
        &p,
        "// Mozilla User Preferences\n\
         user_pref(\"browser.startup.homepage\", \"about:home\");\n\
         user_pref(\"privacy.sanitize.sanitizeOnShutdown\", true);\n\
         user_pref(\"privacy.clearOnShutdown.history\", true);\n\
         user_pref(\"privacy.clearOnShutdown_v2.cookiesAndStorage\", false);\n\
         user_pref(\"browser.privatebrowsing.autostart\", true);\n\
         user_pref(\"privacy.sanitize.timeSpan\", 0);\n",
    )
    .unwrap();
    let c = nf::traces::firefox_clear_settings(&p).unwrap();
    let m: Vec<String> = c.rows.iter().map(|r| r.get("Signification").unwrap().as_search()).collect();
    assert!(m.contains(&"Effacement automatique a la fermeture de Firefox".to_string()));
    assert!(m.contains(&"A la fermeture : historique de navigation efface".to_string()));
    assert!(m.contains(&"A la fermeture : cookies et donnees de sites conserve".to_string()));
    assert!(m.contains(&"Toujours en navigation privee : aucun historique conserve".to_string()));
    assert!(m.iter().any(|s| s.ends_with(": Tout")));
    assert!(!c.rows.iter().any(|r| r.get("Reglage").unwrap().as_search() == "browser.startup.homepage"));
    // Date du fichier prefs.js à part : pas d'évènement « Effacement » dans la chronologie.
    assert!(c.rows.last().unwrap().get("Date fichier").and_then(|d| d.time_ms()).is_some());
    let tl = nf::build_timeline(&[art(vec![c])], &nf::TIMELINE_CORE.iter().map(|s| s.to_string()).collect());
    assert!(tl.is_empty());
}
