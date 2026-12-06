use navforensics_engine as nf;
use nf::model::{Artifact, Cell};

fn pad(v: &mut Vec<u8>) {
    while v.len() % 4 != 0 {
        v.push(0);
    }
}
fn s8(v: &mut Vec<u8>, s: &str) {
    v.extend((s.len() as i32).to_le_bytes());
    v.extend(s.as_bytes());
    pad(v);
}
fn s16(v: &mut Vec<u8>, s: &str) {
    let u: Vec<u16> = s.encode_utf16().collect();
    v.extend((u.len() as i32).to_le_bytes());
    for c in u {
        v.extend(c.to_le_bytes());
    }
    pad(v);
}

/// Commande SNSS « UpdateTabNavigation » (id 6) au format Pickle.
fn nav(tab: i32, index: i32, url: &str, title: &str, webkit_us: i64) -> Vec<u8> {
    let mut p = Vec::new();
    p.extend(tab.to_le_bytes());
    p.extend(index.to_le_bytes());
    s8(&mut p, url);
    s16(&mut p, title);
    s8(&mut p, "state");
    p.extend(0i32.to_le_bytes()); // transition
    p.extend(0i32.to_le_bytes()); // type_mask
    s8(&mut p, ""); // referrer
    p.extend(0i32.to_le_bytes()); // policy
    s8(&mut p, url); // original request url
    p.extend(0i32.to_le_bytes()); // is_overriding_user_agent
    p.extend(webkit_us.to_le_bytes());
    let mut pickle = (p.len() as u32).to_le_bytes().to_vec();
    pickle.extend(p);
    let mut cmd = ((pickle.len() + 1) as u16).to_le_bytes().to_vec();
    cmd.push(6);
    cmd.extend(pickle);
    cmd
}

// 2026-11-02 09:22:33 UTC en microsecondes depuis 1601.
const T: i64 = (1_793_611_353 + 11_644_473_600) * 1_000_000;

#[test]
fn snss_titre_date_dernier_par_onglet() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("Session_13400000000000000");
    let mut data = b"SNSS".to_vec();
    data.extend(3i32.to_le_bytes());
    data.extend(nav(1, 0, "https://a.example/", "Page A", T - 60_000_000));
    data.extend(nav(1, 1, "https://b.example/", "Page B été", T));
    data.extend(nav(2, 0, "https://c.example/", "Page C", T - 5_000_000));
    std::fs::write(&p, data).unwrap();

    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let cat = art.categories.iter().find(|c| c.name == "Onglets ouverts (session)").expect("categorie");
    assert_eq!(cat.rows.len(), 2, "un onglet = sa derniere navigation");
    let b = cat.rows.iter().find(|r| r.get("URL").map(|c| c.as_search()) == Some("https://b.example/".into())).unwrap();
    assert_eq!(b.get("Titre").unwrap().as_search(), "Page B été");
    assert_eq!(b.get("Date").unwrap().time_ms(), Some(1_793_611_353_000));

    // Vue de synthèse : navigateur, URL, titre, date.
    let rows = nf::build_open_tabs(&[art]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].get("URL").map(|c| c.as_search()), Some("https://b.example/".into()), "plus recent d'abord");
}

#[test]
fn vue_inclut_onglets_firefox() {
    let mut r = nf::model::Row::new();
    r.set("URL", Cell::text("https://f.example/"));
    r.set("Titre", Cell::text("F"));
    let art = Artifact {
        evidence: "S".into(),
        path: "x/sessionstore.jsonlz4".into(),
        sha256: "x".into(),
        browser: "Firefox".into(),
        kind: "sessionstore.jsonlz4".into(),
        categories: vec![nf::model::Category::new("Onglets ouverts (session)", &["URL", "Titre"], vec![r])],
        notes: vec![],
    };
    let rows = nf::build_open_tabs(&[art]);
    assert_eq!(rows[0].get("Navigateur").unwrap().as_search(), "Firefox");
}

fn etat(rows: &[nf::model::Row], url: &str) -> String {
    rows.iter().find(|r| r.get("URL").map(|c| c.as_search()) == Some(url.into())).unwrap().get("Etat").unwrap().as_search()
}

#[test]
fn snss_onglet_ferme_et_onglets_encore_ouverts() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("Session_13400000000000000");
    let mut data = b"SNSS".to_vec();
    data.extend(3i32.to_le_bytes());
    data.extend(nav(1, 0, "https://a.example/", "A", T));
    data.extend(nav(2, 0, "https://b.example/", "B", T));
    // TabClosed (id 16) : {i32 onglet, i64 heure de fermeture} aligné sur 16 octets.
    let mut closed = 17u16.to_le_bytes().to_vec();
    closed.push(16);
    closed.extend(2i32.to_le_bytes());
    closed.extend([0u8; 4]);
    closed.extend(T.to_le_bytes());
    data.extend(closed);
    std::fs::write(&p, data).unwrap();

    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let rows = nf::build_open_tabs(&[art.clone()]);
    assert_eq!(etat(&rows, "https://a.example/"), "Ouvert");
    assert_eq!(etat(&rows, "https://b.example/"), "Ferme");
    let live = nf::build_still_open_tabs(&[art]);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].get("URL").unwrap().as_search(), "https://a.example/");
}

#[test]
fn firefox_onglets_fermes_distingues() {
    let tab = |u: &str| serde_json::json!({"entries": [{"url": u, "title": u}], "index": 1, "lastAccessed": 1_793_611_353_000i64});
    let json = serde_json::json!({
        "windows": [{"tabs": [tab("https://open.example/")], "_closedTabs": [{"state": tab("https://closedtab.example/")}]}],
        "_closedWindows": [{"tabs": [tab("https://closedwin.example/")]}]
    });
    let raw = serde_json::to_vec(&json).unwrap();
    let mut data = b"mozLz40\0".to_vec();
    data.extend((raw.len() as u32).to_le_bytes());
    data.extend(lz4_flex::block::compress(&raw));
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("recovery.jsonlz4");
    std::fs::write(&p, data).unwrap();

    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let rows = nf::build_open_tabs(&[art]);
    assert_eq!(rows.len(), 3);
    assert_eq!(etat(&rows, "https://open.example/"), "Ouvert");
    assert_eq!(etat(&rows, "https://closedtab.example/"), "Ferme");
    assert_eq!(etat(&rows, "https://closedwin.example/"), "Ferme");
}

#[test]
fn ancienne_session_chromium_pas_encore_ouverte() {
    let tmp = tempfile::tempdir().unwrap();
    let mk = |name: &str, url: &str| {
        let p = tmp.path().join(name);
        let mut data = b"SNSS".to_vec();
        data.extend(3i32.to_le_bytes());
        data.extend(nav(1, 0, url, "t", T));
        std::fs::write(&p, data).unwrap();
        nf::load_artifact(p.to_str().unwrap(), None).unwrap()
    };
    let old = mk("Session_13300000000000000", "https://old.example/");
    let cur = mk("Session_13400000000000000", "https://cur.example/");
    let rows = nf::build_open_tabs(&[old, cur]);
    assert_eq!(etat(&rows, "https://cur.example/"), "Ouvert");
    assert_eq!(etat(&rows, "https://old.example/"), "Session precedente");
}

#[test]
fn safari_ios_onglets_et_navigation_privee() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("BrowserState.db");
    let c = rusqlite::Connection::open(&p).unwrap();
    // last_viewed_time : secondes depuis 2001-01-01.
    c.execute_batch(
        "CREATE TABLE tabs(id INTEGER PRIMARY KEY, title TEXT, url TEXT, last_viewed_time REAL, private_browsing INTEGER);
         INSERT INTO tabs VALUES(1, 'Pub', 'https://pub.example/', 700000000.0, 0);
         INSERT INTO tabs VALUES(2, 'Priv', 'https://priv.example/', 700000100.0, 1);",
    )
    .unwrap();
    drop(c);
    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(art.browser, "Safari");
    let cat = art.categories.iter().find(|c| c.name == "Onglets ouverts (session)").unwrap();
    let priv_ = cat.rows.iter().find(|r| r.get("URL").unwrap().as_search() == "https://priv.example/").unwrap();
    assert_eq!(priv_.get("Navigation privee").unwrap().as_search(), "Oui");
    assert_eq!(priv_.get("Date").unwrap().time_ms(), Some((978_307_200 + 700_000_100) * 1000));
    assert_eq!(nf::build_still_open_tabs(&[art]).len(), 2);
}
