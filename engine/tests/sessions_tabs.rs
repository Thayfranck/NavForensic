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
