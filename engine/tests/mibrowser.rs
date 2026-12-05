use navforensics_engine as nf;

// Schéma relevé dans l'APK com.mi.globalbrowser 14.68.1 (CREATE TABLE du code).
const SCHEMA: &str = "
CREATE TABLE history2(_id INTEGER PRIMARY KEY,title TEXT,url TEXT NOT NULL,created INTEGER,date INTEGER,visits INTEGER NOT NULL DEFAULT 0,dirty INTEGER NOT NULL DEFAULT 0,user_entered INTEGER);
CREATE TABLE bookmarks2(_id INTEGER PRIMARY KEY,title TEXT,url TEXT,folder INTEGER NOT NULL DEFAULT 0,parent INTEGER,position INTEGER NOT NULL,insert_after INTEGER,deleted INTEGER NOT NULL DEFAULT 0,account_name TEXT,account_type TEXT,sourceid TEXT,version INTEGER NOT NULL DEFAULT 1,created INTEGER,modified INTEGER,dirty INTEGER NOT NULL DEFAULT 0,sync1 TEXT,sync2 TEXT,sync3 TEXT,sync4 TEXT,sync5 TEXT);
CREATE TABLE history_delete(_id INTEGER PRIMARY KEY AUTOINCREMENT,delete_id INTEGER,modified INTEGER);
CREATE TABLE mostvisited (_id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT, sub_title TEXT, type TEXT, doc_type TEXT, ads_info TEXT, url TEXT, web_url TEXT, date LONG );
CREATE TABLE most_visited_deleted (_id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT, url TEXT, deleted_time INTEGER );
INSERT INTO history2 VALUES(1,'Exemple','https://exemple.fr/',1793600000000,1793611353000,3,0,1);
INSERT INTO bookmarks2(_id,title,url,folder,position,deleted,created,modified) VALUES(1,'Favori','https://fav.fr/',0,0,1,1793000000000,1793100000000);
INSERT INTO history_delete VALUES(1,42,1793700000000);
INSERT INTO mostvisited(title,url,date) VALUES('Top','https://top.fr/',1793500000000);
INSERT INTO most_visited_deleted(title,url,deleted_time) VALUES('Retire','https://retire.fr/',1793400000000);
";

fn cat<'a>(a: &'a nf::Artifact, name: &str) -> &'a nf::Category {
    a.categories.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("categorie {name}"))
}
fn s(r: &nf::Row, c: &str) -> String {
    r.get(c).map(|c| c.as_search()).unwrap_or_default()
}

#[test]
fn browser2_db_global() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("data/data/com.mi.globalbrowser/databases");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("browser2.db");
    rusqlite::Connection::open(&p).unwrap().execute_batch(SCHEMA).unwrap();

    assert_eq!(nf::detect(&p), Some("mibrowser"));
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.browser, "Mi Browser");

    let v = &cat(&a, "Visites").rows[0];
    assert_eq!(s(v, "URL"), "https://exemple.fr/");
    assert_eq!(v.get("Date visite").unwrap().time_ms(), Some(1_793_611_353_000));
    assert_eq!(v.get("Premiere visite").unwrap().time_ms(), Some(1_793_600_000_000));
    assert_eq!(s(v, "Visites"), "3");
    assert_eq!(s(v, "Saisie manuelle"), "Oui");

    let b = &cat(&a, "Marque-pages").rows[0];
    assert_eq!(s(b, "Supprime"), "Oui");
    let d = &cat(&a, "Historique supprime (journal)").rows[0];
    assert_eq!(s(d, "Entree supprimee (_id)"), "42");
    assert_eq!(d.get("Date suppression").unwrap().time_ms(), Some(1_793_700_000_000));
    let m = &cat(&a, "Sites les plus visites").rows;
    assert_eq!(m.len(), 2);
    assert!(m.iter().any(|r| s(r, "Retire") == "Oui" && s(r, "URL") == "https://retire.fr/"));

    // La chronologie reprend les visites.
    let core: std::collections::BTreeSet<String> = nf::TIMELINE_CORE.iter().map(|s| s.to_string()).collect();
    assert!(!nf::build_timeline(&[a], &core).is_empty());
}

#[test]
fn browser2_db_ancienne_table_history() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("browser2.db");
    rusqlite::Connection::open(&p)
        .unwrap()
        .execute_batch("CREATE TABLE history(_id INTEGER PRIMARY KEY,title TEXT,url TEXT,created INTEGER,date INTEGER,visits INTEGER,user_entered INTEGER,default_color INTEGER); INSERT INTO history VALUES(1,'G','https://g.fr/',1,1793611353000,2,0,-1);")
        .unwrap();
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.browser, "Mi Browser");
    assert_eq!(cat(&a, "Visites").rows.len(), 1);
}
