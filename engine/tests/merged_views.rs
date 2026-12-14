use navforensics_engine as nf;
use nf::model::{Artifact, Category, Cell, Row};

fn visit(url: &str, col: &str, t: &str) -> Row {
    let mut r = Row::new();
    r.set("URL", Cell::text(url));
    r.set(col, Cell::text(t));
    r
}

fn art(browser: &str, cat: Category) -> Artifact {
    Artifact { evidence: format!("{browser}.db"), path: format!("/x/{browser}"), sha256: String::new(), browser: browser.into(), kind: "Historique".into(), categories: vec![cat], notes: vec![] }
}

#[test]
fn urls_saisies_toutes_sources() {
    let chrome = art("Chrome", Category::new("Visites", &["URL", "Transition"], vec![visit("https://a.fr/", "Transition", "Saisie URL"), visit("https://b.fr/", "Transition", "Lien")]));
    let ff = art("Firefox", Category::new("Visites", &["URL", "Type"], vec![visit("https://c.fr/", "Type", "Saisie URL")]));
    let (cols, rows) = nf::build_merged(&[chrome, ff], "typed").unwrap();
    assert_eq!(cols, ["Navigateur", "URL", "Transition", "Type", "Source"]);
    let urls: Vec<String> = rows.iter().map(|r| r.get("URL").unwrap().as_search()).collect();
    assert_eq!(urls, ["https://a.fr/", "https://c.fr/"]);
    assert_eq!(rows[1].get("Navigateur").unwrap().as_search(), "Firefox");
    assert_eq!(rows[1].get("Source").unwrap().as_search(), "Firefox.db");
    assert!(nf::build_merged(&[], "inconnue").is_none());
}

#[test]
fn sessions_de_navigation_coupees_apres_30_min() {
    let v = |url: &str, min: i64| {
        let mut r = Row::new();
        r.set("URL", Cell::text(url));
        r.set("Date visite", Cell::Time(1_700_000_000_000 + min * 60_000));
        r
    };
    let chrome = art("Chrome", Category::new("Visites", &["Date visite", "URL"], vec![v("https://a.fr/1", 0), v("https://a.fr/2", 10), v("https://b.fr/", 200)]));
    let tor = art("Tor Browser", Category::new("Visites", &["Date visite", "URL"], vec![v("http://x.onion/", 25)]));
    let rows = nf::build_sessions(&[chrome, tor]);
    assert_eq!(rows.len(), 2);
    let g = |i: usize, k: &str| rows[i].get(k).map(|c| c.as_search()).unwrap_or_default();
    // Plus récente d'abord.
    assert_eq!(g(0, "Visites"), "1");
    assert_eq!(g(1, "Visites"), "3");
    assert_eq!(g(1, "Duree (min)"), "25");
    assert_eq!(g(1, "Navigateurs"), "Chrome, Tor Browser");
    assert_eq!(g(1, "Domaines principaux"), "a.fr (2), x.onion (1)");
    assert_eq!(rows[1].get("Debut").and_then(|c| c.time_ms()), Some(1_700_000_000_000));
    assert_eq!(nf::SESSIONS_COLUMNS, ["Debut", "Fin", "Duree (min)", "Visites", "Navigateurs", "Domaines principaux"]);
}

#[test]
fn vss_ce_qui_a_disparu_depuis_le_cliche() {
    let v = |url: &str, t: i64| {
        let mut r = Row::new();
        r.set("URL", Cell::text(url));
        r.set("Date visite", Cell::Time(t));
        r
    };
    let h = |u: &str, n: i64| {
        let mut r = Row::new();
        r.set("URL", Cell::text(u));
        r.set("Visites", Cell::Int(n));
        r
    };
    let mk = |path: &str, visits: Vec<Row>, hist: Vec<Row>| Artifact {
        evidence: "S".into(),
        path: path.into(),
        sha256: String::new(),
        browser: "Chrome".into(),
        kind: "History".into(),
        categories: vec![Category::new("Visites", &["Date visite", "URL"], visits), Category::new("Historique (URLs)", &["URL", "Visites"], hist)],
        notes: vec![],
    };
    let snap = mk(
        "C:/tmp/src_1/VSS1_2026-09-27_11h27/u/Chrome/Default/History",
        vec![v("https://garde.fr/", 1), v("https://efface.fr/", 2)],
        vec![h("https://garde.fr/", 1), h("https://efface.fr/", 1)],
    );
    let now = mk("C:/tmp/src_1/u/Chrome/Default/History", vec![v("https://garde.fr/", 1)], vec![h("https://garde.fr/", 5)]);
    let rows = nf::build_vss_vanished(&[snap, now]);
    let g = |i: usize, k: &str| rows[i].get(k).map(|c| c.as_search()).unwrap_or_default();
    assert_eq!(rows.len(), 2, "visite et URL effacées ; le compteur de visites changé n'est pas un effacement");
    assert!(rows.iter().all(|r| r.get("URL / fichier").unwrap().as_search() == "https://efface.fr/"));
    assert_eq!(g(0, "Cliche"), "VSS1_2026-09-27_11h27");
    assert_eq!(g(0, "Navigateur"), "Chrome");
    assert!(rows.iter().any(|r| r.get("Date").and_then(|c| c.time_ms()) == Some(2)));
    assert_eq!(nf::VSS_VANISHED_COLUMNS, ["Cliche", "Navigateur", "Categorie", "URL / fichier", "Date", "Base actuelle"]);
}
