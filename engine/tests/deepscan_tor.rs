use navforensics_engine as nf;
use nf::deepscan::{scan_tor, LocalDir};

const STATE: &str = "# Tor state file last generated on 2026-11-02 10:22:33 local time\n# Other times below are in UTC\n\nGuard in=default rsa_id=AAAABBBB nickname=relayX sampled_on=2026-10-01T12:00:00 sampled_idx=0 listed=1 confirmed_on=2026-10-03T08:00:00 confirmed_idx=0\nGuard in=default rsa_id=CCCCDDDD nickname=relayY sampled_on=2026-10-05T09:30:00 listed=1\nTorVersion Tor 0.4.8.13\nLastWritten 2026-11-02 09:22:33\nTotalBuildTimes 120\n";

fn put(root: &std::path::Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn places(path: &std::path::Path) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let c = rusqlite::Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER, rev_host TEXT, hidden INTEGER, typed INTEGER, frecency INTEGER, description TEXT);
         CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER, visit_type INTEGER);
         INSERT INTO moz_places(id,url,title,visit_count) VALUES(1,'http://abc.onion/','x',1);",
    )
    .unwrap();
}

#[test]
fn tor_dissimule_trouve_et_extrait() {
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let out = t.path().join("out");
    let hid = "Users/u/Documents/compta/2019";
    put(&src, &format!("{hid}/prefs.js"), b"user_pref(\"extensions.torlauncher.prompt_at_startup\", false);\n");
    places(&src.join(hid).join("places.sqlite"));
    put(&src, "Users/u/AppData/Roaming/x/state", STATE.as_bytes());
    put(&src, "Users/u/Desktop/Tor Browser/Browser/TorBrowser/Data/Tor/torrc", b"SocksPort 9150\nControlPort 9151\n");
    put(&src, "Users/u/Documents/ff/prefs.js", b"user_pref(\"browser.startup.homepage\", \"x\");\n");

    let (hits, files) = scan_tor(&mut LocalDir(src.clone()), &out, &|_| {});
    let h = |sig: &str| hits.iter().filter(|h| h.signature == sig).collect::<Vec<_>>();
    let p = h("Profil Tor Browser (prefs.js)");
    assert_eq!(p.len(), 1);
    assert_eq!((p[0].dir.as_str(), p[0].hidden), (hid, true));
    assert!(h("Fichier state Tor")[0].hidden);
    assert!(hits.iter().filter(|h| h.dir.contains("Desktop")).all(|h| !h.hidden));
    assert!(!h("Configuration torrc").is_empty() && !h("Arborescence Tor Browser").is_empty());
    assert!(hits.iter().all(|h| !h.dir.contains("Documents/ff")));
    let pl = files.iter().find(|f| f.ends_with("places.sqlite")).expect("places.sqlite");
    assert_eq!(nf::load_artifact(pl.to_str().unwrap(), None).unwrap().browser, "Tor Browser");
}

fn docx(text: &str) -> Vec<u8> {
    use std::io::Write;
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    write!(z, "<w:document><w:body><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:body></w:document>").unwrap();
    z.finish().unwrap().into_inner()
}

#[test]
fn analyse_complete_dossier() {
    let a = nf::onion::v3_from_pubkey(&[7u8; 32]);
    let a = a.strip_suffix(".onion").unwrap_or(&a).to_string();
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    let out = t.path().join("out");
    put(&src, "Users/u/Documents/compta/2019/prefs.js", b"user_pref(\"extensions.torlauncher.prompt_at_startup\", false);\n");
    put(&src, "Users/u/Documents/note.docx", &docx(&format!("{a}[.]onion")));
    put(&src, "Windows/x.txt", format!("{a}.onion").as_bytes());

    let scan = nf::deepscan::deep_scan_fs(&mut LocalDir(src), &out, &|_| {});
    assert_eq!(scan.tor.len(), 1);
    let hits: Vec<_> = scan.onions.iter().filter(|(_, h)| h.address == format!("{a}.onion")).collect();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].1.form, "Obfusque");
    assert!(hits[0].0.starts_with("Users/u/Documents/note.docx"));
    assert!(scan.onions.iter().all(|(f, _)| !f.starts_with("Windows")));

    let art = nf::deepscan::deep_scan_artifact(&scan, "ev", "src");
    assert_eq!((art.browser.as_str(), art.kind.as_str(), art.sha256.as_str()), ("Analyse approfondie", "Volume complet", "—"));
    assert_eq!(art.categories[0].name, "Emplacements Tor");
    assert_eq!(art.categories[0].columns, ["Chemin", "Signature", "Dissimule"]);
    assert_eq!(art.categories[1].name, "Liens .onion (documents)");
    assert_eq!(art.categories[1].columns, ["Adresse", "Forme", "v3 valide", "Fichier", "Contexte"]);
    assert!(art.notes[0].contains("fichiers parcourus"));
}

#[test]
fn tor_dans_zone_exclue_trouve_sans_recherche_onion() {
    let a = nf::onion::v3_from_pubkey(&[9u8; 32]);
    let t = tempfile::tempdir().unwrap();
    let src = t.path().join("src");
    put(&src, "Windows/Temp/x/prefs.js", b"user_pref(\"extensions.torlauncher.prompt_at_startup\", false);\n");
    put(&src, "Windows/x.txt", a.as_bytes());
    let scan = nf::deepscan::deep_scan_fs(&mut LocalDir(src), &t.path().join("out"), &|_| {});
    assert!(scan.tor.iter().any(|h| h.dir == "Windows/Temp/x" && h.signature == "Profil Tor Browser (prefs.js)"));
    assert!(scan.onions.is_empty());
}
