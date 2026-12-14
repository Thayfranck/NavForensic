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
