use navforensics_engine as nf;
use nf::model::{Artifact, Category, Cell, Row};

fn arts() -> Vec<Artifact> {
    let mut v = Row::new();
    v.set("URL", Cell::text("https://wa.me/33612345678"));
    v.set("Transition", Cell::text("Saisie URL"));
    v.set("Date visite", Cell::Time(1_700_000_000_000));
    vec![Artifact { evidence: "H".into(), path: "/p/History".into(), sha256: String::new(), browser: "Chrome".into(), kind: String::new(), notes: vec![],
        categories: vec![Category::new("Visites", &["URL", "Transition", "Date visite"], vec![v])] }]
}

#[test]
fn choix_des_resultats_xlsx_et_sqlite() {
    let a = arts();
    let keys: Vec<String> = nf::report::view_choices().into_iter().map(|(k, _)| k).collect();
    assert!(keys.contains(&"merged:typed".to_string()) && keys.contains(&"social:whatsapp".to_string()));
    // Tout décoché sauf deux résultats supplémentaires.
    let mut o = nf::ReportOptions::default();
    o.include_views = vec!["merged:typed".into(), "social:whatsapp".into()];
    let secs = nf::report::export_sections(&a, &o);
    let ids: Vec<&str> = secs.iter().map(|s| s.id.as_str()).collect();
    assert!(ids.contains(&"merged_typed") && ids.contains(&"social_whatsapp"), "{ids:?}");
    let wa = secs.iter().find(|s| s.id == "social_whatsapp").unwrap();
    assert_eq!(wa.rows[0].get("Valeur").unwrap().as_search(), "+33612345678");

    let t = tempfile::tempdir().unwrap();
    let x = t.path().join("r.xlsx");
    nf::report::export_xlsx_sections(x.to_str().unwrap(), &secs, "UTC").unwrap();
    assert!(std::fs::metadata(&x).unwrap().len() > 1000);

    let db = t.path().join("r.sqlite");
    nf::export_sqlite(&a, &db, "UTC", &Default::default(), &secs, &nf::build_limits(&a, &[nf::Limit::new("S1", "History", "base verrouillée")])).unwrap();
    let c = rusqlite::Connection::open(&db).unwrap();
    let n: i64 = c.query_row("SELECT COUNT(*) FROM res_social_whatsapp", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1);
    let l: (String, String, String) = c.query_row("SELECT source, element, limite FROM limites", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    assert_eq!(l, ("S1".into(), "History".into(), "base verrouillée".into()));

    // Plafond du rapport HTML / PDF.
    let capped = nf::report::view_sections(&a, &["merged:typed".into()], Some(0));
    assert!(capped[0].rows.is_empty() && capped[0].note.contains("1 lignes"));
}

#[test]
fn sous_vues_reseaux_sociaux_apres_la_section_reseaux_sociaux() {
    let mut a = arts();
    let mut v = Row::new();
    v.set("URL", Cell::text("https://web.whatsapp.com/"));
    v.set("Date visite", Cell::Time(1_700_000_000_000));
    a[0].categories.push(Category::new("Historique (URLs)", &["URL", "Date visite"], vec![v]));
    let o = nf::ReportOptions { include_views: vec!["merged:typed".into(), "social:whatsapp".into()], ..Default::default() };
    let ids: Vec<String> = nf::report::result_sections(&a, &o).into_iter().map(|s| s.id).collect();
    let pos = |id: &str| ids.iter().position(|x| x == id).unwrap_or_else(|| panic!("{id} absent de {ids:?}"));
    assert_eq!(pos("social_whatsapp"), pos("social") + 1, "{ids:?}");
    assert!(pos("merged_typed") > pos("social_whatsapp"));
    // Le PDF se génère avec ces sections.
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("r.pdf");
    nf::pdf::build_pdf_report(p.to_str().unwrap(), &Default::default(), &a, "UTC", None, None, None, None, None, &o).unwrap();
    assert!(std::fs::metadata(&p).unwrap().len() > 1000);
}

#[test]
fn limites_toujours_dans_les_rapports() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("r.html");
    let html = |a: &[Artifact], o: &nf::ReportOptions| {
        nf::report::build_html_report(p.to_str().unwrap(), &Default::default(), a, "UTC", None, None, None, None, None, o).unwrap();
        std::fs::read_to_string(&p).unwrap()
    };
    let mut o = nf::ReportOptions { only_tagged: true, ..Default::default() };
    let h = html(&arts(), &o);
    assert!(h.contains("id='limites'") && h.contains("Aucune limite signalée par l'outil"));

    // Nom de fichier hostile, tiré du scellé.
    let mut a = arts();
    a[0].notes = vec!["3 page(s) illisible(s)".into()];
    o.extra_limits = vec![nf::Limit::new("S1", "<script>alert(1)</script>", "illisible")];
    for only_tagged in [true, false] {
        o.only_tagged = only_tagged;
        let h = html(&a, &o);
        assert!(h.contains("3 page(s) illisible(s)") && h.contains("&lt;script&gt;alert(1)"), "{only_tagged}");
        assert!(!h.contains("<script>alert(1)"));
        let pdf = t.path().join("r.pdf");
        nf::pdf::build_pdf_report(pdf.to_str().unwrap(), &Default::default(), &a, "UTC", None, None, None, None, None, &o).unwrap();
    }
}
