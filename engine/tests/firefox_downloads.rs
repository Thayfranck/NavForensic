use navforensics_engine as nf;
use rusqlite::Connection;

#[test]
fn telechargements_firefox_depuis_moz_annos() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("places.sqlite");
    let c = Connection::open(&p).unwrap();
    c.execute_batch(
        "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);\
         CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER, visit_type INTEGER);\
         CREATE TABLE moz_anno_attributes(id INTEGER PRIMARY KEY, name TEXT);\
         CREATE TABLE moz_annos(id INTEGER PRIMARY KEY, place_id INTEGER, anno_attribute_id INTEGER, content TEXT, flags INTEGER, expiration INTEGER, type INTEGER, dateAdded INTEGER, lastModified INTEGER);\
         INSERT INTO moz_places VALUES(1,'http://abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion/f.zip','f',1,1700000000000000);\
         INSERT INTO moz_anno_attributes VALUES(1,'downloads/destinationFileURI'),(2,'downloads/metaData');\
         INSERT INTO moz_annos VALUES(1,1,1,'file:///C:/Users/u/Downloads/archive%20secr%C3%A8te.zip',0,4,3,1700000000000000,1700000000000000);\
         INSERT INTO moz_annos VALUES(2,1,2,'{\"state\":1,\"deleted\":true,\"endTime\":1700000005000,\"fileSize\":1234}',0,4,3,1700000000000000,1700000000000000);",
    )
    .unwrap();
    drop(c);

    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let dl = art.categories.iter().find(|c| c.name == "Telechargements").expect("catégorie");
    assert_eq!(dl.rows.len(), 1);
    let r = &dl.rows[0];
    let g = |k: &str| r.get(k).map(|c| c.as_search()).unwrap_or_default();
    assert_eq!(g("Fichier"), "C:/Users/u/Downloads/archive secrète.zip");
    assert!(g("URL").contains(".onion/f.zip"));
    assert_eq!(g("Total (o)"), "1234");
    assert_eq!(g("Etat"), "Termine");
    assert_eq!(g("Fichier supprime"), "Oui");
    assert_eq!(r.get("Debut").and_then(|c| c.time_ms()), Some(1_700_000_000_000));
    assert_eq!(r.get("Fin").and_then(|c| c.time_ms()), Some(1_700_000_005_000));
    // Vue Téléchargements commune.
    let all = nf::build_downloads(&[art]);
    assert!(all.iter().any(|r| r.get("Fichier").map(|c| c.as_search()).unwrap_or_default().ends_with("secrète.zip")));
}

#[test]
fn historique_firefox_android_fenix() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("places.sqlite");
    let c = Connection::open(&p).unwrap();
    c.execute_batch(
        "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count_local INTEGER, visit_count_remote INTEGER, last_visit_date_local INTEGER, last_visit_date_remote INTEGER);\
         CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, is_local INTEGER, from_visit INTEGER, place_id INTEGER, visit_date INTEGER, visit_type INTEGER);\
         CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, fk INTEGER, type INTEGER, parent INTEGER, position INTEGER, title TEXT, dateAdded INTEGER, lastModified INTEGER);\
         INSERT INTO moz_places VALUES(1,'https://exemple.fr/','Ex',2,1,1700000000000,NULL);\
         INSERT INTO moz_historyvisits VALUES(1,1,0,1,1700000000000,1);\
         INSERT INTO moz_bookmarks VALUES(1,1,1,0,0,'Ex',1700000000000,1700000000000);",
    )
    .unwrap();
    drop(c);
    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let cat = |n: &str| art.categories.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("{n}"));
    let h = &cat("Historique (URLs)").rows[0];
    assert_eq!(h.get("Visites").map(|c| c.as_search()), Some("3".into()));
    for (c, col) in [("Historique (URLs)", "Derniere visite"), ("Visites", "Date visite"), ("Marque-pages", "Ajoute")] {
        assert_eq!(cat(c).rows[0].get(col).and_then(|c| c.time_ms()), Some(1_700_000_000_000), "{c}/{col}");
    }
}
