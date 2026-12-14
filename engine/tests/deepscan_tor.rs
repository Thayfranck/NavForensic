use navforensics_engine as nf;
use nf::deepscan::{deep_scan_artifact, deep_scan_fs, scan_tor, LocalDir};
use std::path::Path;

const STATE: &str = "# Tor state file last generated on 2026-11-02 10:22:33 local time\nTorVersion Tor 0.4.8.13\nLastWritten 2026-11-02 09:22:33\n";

fn write(root: &Path, rel: &str, data: &[u8]) {
    let p = root.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn tree(root: &Path) {
    write(root, "Users/u/Documents/compta/2019/prefs.js", b"user_pref(\"extensions.torlauncher.prompt_at_startup\", false);\n");
    let c = rusqlite::Connection::open(root.join("Users/u/Documents/compta/2019/places.sqlite")).unwrap();
    c.execute_batch("CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER); CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, place_id INT, visit_date INT, visit_type INT, from_visit INT);").unwrap();
    drop(c);
    write(root, "Users/u/AppData/Roaming/x/state", STATE.as_bytes());
    // Zone système : parcourue « noms seulement », Tor y reste détecté.
    write(root, "Windows/Temp/cache/state", STATE.as_bytes());
    write(root, "Users/u/Desktop/Tor Browser/Browser/TorBrowser/Data/Tor/torrc", b"UseBridges 1\nBridge obfs4 1.2.3.4:443 X\n");
    write(root, "Users/u/AppData/Roaming/Mozilla/Firefox/Profiles/a.default/prefs.js", b"user_pref(\"browser.startup.page\", 3);\n");
}

#[test]
fn tor_dissimule_trouve_et_extrait() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    tree(src.path());
    let (hits, files) = scan_tor(&mut LocalDir(src.path().to_path_buf()), out.path(), &|_| {});

    let prof = hits.iter().find(|h| h.signature == "Profil Tor Browser (prefs.js)").expect("profil");
    assert_eq!(prof.dir, "Users/u/Documents/compta/2019");
    assert!(prof.hidden);
    assert!(hits.iter().any(|h| h.signature == "Fichier state Tor" && h.hidden));
    assert!(hits.iter().any(|h| h.dir == "Windows/Temp/cache" && h.signature == "Fichier state Tor"), "Tor caché sous Windows");
    assert!(hits.iter().filter(|h| h.dir.contains("Desktop/Tor Browser")).all(|h| !h.hidden));
    assert!(hits.iter().any(|h| h.dir.contains("Desktop/Tor Browser")));
    assert!(!hits.iter().any(|h| h.dir.contains("Firefox")), "prefs.js Firefox ordinaire");

    let places = files.iter().find(|p| p.ends_with("places.sqlite")).expect("places extrait");
    assert_eq!(nf::load_artifact(places.to_str().unwrap(), None).unwrap().browser, "Tor Browser");
}

#[test]
fn analyse_complete_dossier() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    tree(src.path());
    let a = nf::onion::v3_from_pubkey(&[7u8; 32]);
    let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    w.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut w, format!("<w:t>lien {a}[.]onion</w:t>").as_bytes()).unwrap();
    write(src.path(), "Users/u/Documents/note.docx", &w.finish().unwrap().into_inner());
    write(src.path(), "Windows/x.txt", format!("{a}.onion").as_bytes());

    let scan = deep_scan_fs(&mut LocalDir(src.path().to_path_buf()), out.path(), &|_| {});
    let hit = scan.onions.iter().find(|(_, h)| h.address == format!("{a}.onion")).expect("onion");
    assert_eq!(hit.1.form, "Obfusque");
    assert!(hit.0.contains("note.docx"));
    assert!(scan.onions.iter().all(|(f, _)| !f.starts_with("Windows")));

    let art = deep_scan_artifact(&scan, "S1", "D:/dossier");
    let cols = |n: &str| art.categories.iter().find(|c| c.name == n).unwrap().columns.clone();
    assert_eq!(cols("Emplacements Tor"), ["Chemin", "Signature", "Dissimule"]);
    assert_eq!(cols("Liens .onion (documents)"), ["Adresse", "Forme", "v3 valide", "Fichier", "Contexte"]);
    // La vue Dark web reprend ces adresses.
    assert!(nf::build_darkweb(&[art]).iter().any(|r| r.get("Adresse").map(|c| c.as_search()) == Some(format!("{a}.onion"))));
}

#[test]
fn couverture_compte_chaque_motif() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    write(src.path(), "Users/u/Documents/a.txt", b"texte");
    write(src.path(), "Users/u/Pictures/b.jpg", b"jpeg");
    write(src.path(), "Windows/c.txt", b"systeme");
    let big = src.path().join("Users/u/Documents/gros.txt");
    std::fs::File::create(&big).unwrap().set_len(nf::deepscan::DEEP_MAX_BYTES + 1).unwrap();

    let scan = deep_scan_fs(&mut LocalDir(src.path().to_path_buf()), out.path(), &|_| {});
    assert_eq!(scan.files_seen, 4);
    assert_eq!(scan.read_full, 1);
    assert_eq!(scan.ext_skipped, 1);
    assert_eq!(scan.system_zone, 1);
    assert_eq!(scan.large, vec![("Users/u/Documents/gros.txt".to_string(), nf::deepscan::DEEP_MAX_BYTES + 1)]);
    assert_eq!(scan.interrupted, None);

    let art = deep_scan_artifact(&scan, "S1", "src");
    let cov = art.categories.iter().find(|c| c.name == "Couverture de l'analyse").expect("couverture");
    assert_eq!(cov.rows.len(), 5);
    let big_cat = art.categories.iter().find(|c| c.name == "Fichiers non examinés (taille)").expect("taille");
    assert_eq!(big_cat.rows.len(), 1);
}

#[test]
fn tor_dissimule_copie_sous_dossiers_du_profil() {
    let src = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    tree(src.path());
    let p = "Users/u/Documents/compta/2019";
    write(src.path(), &format!("{p}/sessionstore-backups/recovery.jsonlz4"), b"mozLz40\0x");
    write(src.path(), &format!("{p}/cache2/index"), b"idx");
    write(src.path(), &format!("{p}/bookmarkbackups/bookmarks-2025-01-02.jsonlz4"), b"mozLz40\0y");
    write(src.path(), &format!("{p}/cache2/entries/ABCD"), b"entree");
    write(src.path(), &format!("{p}/storage/default/https+++x.onion/idb/1.sqlite"), b"db");
    let (_, files) = scan_tor(&mut LocalDir(src.path().to_path_buf()), out.path(), &|_| {});
    let has = |end: &str| files.iter().any(|f| f.to_string_lossy().replace('\\', "/").ends_with(end));
    assert!(has("2019/sessionstore-backups/recovery.jsonlz4"), "{files:?}");
    assert!(has("2019/cache2/index"), "{files:?}");
    assert!(has("2019/bookmarkbackups/bookmarks-2025-01-02.jsonlz4"), "{files:?}");
    assert!(out.path().join("deep/Users/u/Documents/compta/2019/cache2/entries/ABCD").exists());
    assert!(has("2019/storage/https+++x.onion/1.sqlite"), "{files:?}");
}

#[test]
fn fichier_echange_onion_a_cheval_sur_deux_blocs() {
    let src = tempfile::tempdir().unwrap();
    let a = nf::onion::v3_from_pubkey(&[9u8; 32]);
    let mut data = vec![0u8; 5000];
    let txt = format!("GET http://{a}.onion/page HTTP/1.1");
    data[990..990 + txt.len()].copy_from_slice(txt.as_bytes()); // franchit la limite de 1000 octets
    let u16: Vec<u8> = format!("{a}.onion").encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
    data[3000..3000 + u16.len()].copy_from_slice(&u16);
    std::fs::write(src.path().join("pagefile.sys"), &data).unwrap();

    let s = nf::deepscan::swap_scan_with(&mut LocalDir(src.path().to_path_buf()), 1000, &|_| {});
    assert_eq!(s.files, vec![("pagefile.sys".to_string(), 5000)]);
    let hit = s.onions.iter().find(|(_, h)| h.address == format!("{a}.onion")).expect("onion");
    assert!(hit.0.starts_with("pagefile.sys @ "), "{}", hit.0);
    assert_eq!(s.onions.len(), 1, "même adresse (UTF-8 et UTF-16) comptée une fois");

    let art = nf::deepscan::swap_artifact(&s, "S1", "img");
    assert!(nf::build_darkweb(&[art]).iter().any(|r| r.get("Adresse").map(|c| c.as_search()) == Some(format!("{a}.onion"))));
}
