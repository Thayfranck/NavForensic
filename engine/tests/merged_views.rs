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
