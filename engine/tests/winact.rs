use navforensics_engine as nf;

fn cat<'a>(a: &'a nf::Artifact, name: &str) -> &'a nf::Category {
    a.categories.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("categorie {name}"))
}
fn s(r: &nf::Row, c: &str) -> String {
    r.get(c).map(|c| c.as_search()).unwrap_or_default()
}

// Sous-ensemble des colonnes d'ActivitiesCache.db (Windows 10 1803+).
const SCHEMA: &str = r#"
CREATE TABLE Activity (Id GUID PRIMARY KEY, AppId TEXT, ActivityType INT, Payload BLOB, ClipboardPayload TEXT,
  StartTime DATETIME, EndTime DATETIME, LastModifiedTime DATETIME, ExpirationTime DATETIME);
CREATE TABLE ActivityOperation (OperationOrder INTEGER PRIMARY KEY, Id GUID, AppId TEXT, ActivityType INT, Payload BLOB,
  ClipboardPayload TEXT, StartTime DATETIME, EndTime DATETIME, LastModifiedTime DATETIME, ExpirationTime DATETIME, OperationType INT);
INSERT INTO Activity VALUES (x'01', '[{"application":"C:\\Windows\\notepad.exe","platform":"x_exe_path"},{"application":"{1AC14E77}\\notepad.exe","platform":"windows_win32"}]',
  5, CAST('{"displayText":"plan.txt","description":"C:\\Users\\x\\plan.txt","appDisplayName":"Bloc-notes","contentUri":"file:///C:/Users/x/plan.txt"}' AS BLOB), NULL,
  1790000000, 0, 1790000100, 1792592000);
INSERT INTO Activity VALUES (x'02', '[{"application":"Microsoft.Office.WINWORD.EXE.15","platform":"windows_win32"}]',
  6, '{"activeDurationSeconds":125,"type":"UserEngaged"}', NULL, 1790000200, 1790000325, 1790000325, 1792592000);
INSERT INTO ActivityOperation VALUES (1, x'03', '[{"application":"explorer.exe","platform":"windows_win32"}]', 10, NULL,
  '[{"content":"Y29kZSAxMjM0","formatName":"Text"}]', 1790000400, 0, 1790000400, 1790043600, 1);
"#;

#[test]
fn windows_timeline() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Users/x/AppData/Local/ConnectedDevicesPlatform/L.x");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("ActivitiesCache.db");
    rusqlite::Connection::open(&p).unwrap().execute_batch(SCHEMA).unwrap();

    let a = nf::load_artifact(p.to_str().unwrap(), Some("test".into())).unwrap();
    assert_eq!(a.browser, nf::winact::WINDOWS);

    let t = cat(&a, nf::winact::CAT_TIMELINE);
    assert_eq!(t.rows.len(), 3);
    let open = t.rows.iter().find(|r| s(r, "Element") == "plan.txt").unwrap();
    assert_eq!(s(open, "Application"), "{1AC14E77}\\notepad.exe");
    assert_eq!(s(open, "Type"), "Ouverture (application, fichier ou page)");
    assert_eq!(s(open, "Contenu"), "file:///C:/Users/x/plan.txt");
    assert_eq!(open.get("Debut").and_then(|c| c.time_ms()), Some(1_790_000_000_000));
    assert_eq!(open.get("Fin").and_then(|c| c.time_ms()), None, "EndTime 0 = absent");

    let used = t.rows.iter().find(|r| s(r, "Application") == "Microsoft.Office.WINWORD.EXE.15").unwrap();
    assert_eq!(s(used, "Duree active (s)"), "125");
    assert_eq!(s(used, "Table"), "Activity");

    let c = cat(&a, nf::winact::CAT_CLIPBOARD);
    assert_eq!(c.rows.len(), 1);
    assert_eq!(s(&c.rows[0], "Texte copie"), "code 1234");
    assert_eq!(s(&c.rows[0], "Table"), "ActivityOperation");

    // Collecte depuis un volume : la base et son -wal sont copiés, seule la base est à charger.
    std::fs::write(dir.join("ActivitiesCache.db-wal"), b"").unwrap();
    let out = tempfile::tempdir().unwrap();
    let mut found = Vec::new();
    nf::winact::collect(&mut nf::deepscan::LocalDir(tmp.path().into()), out.path(), &mut found);
    assert_eq!(found.len(), 1);
    assert!(found[0].with_file_name("ActivitiesCache.db-wal").exists());
    assert_eq!(nf::detect(&found[0]), Some("win_timeline"));
}

/// Contrôle manuel sur une vraie image : `NF_IMAGE=chemin cargo test --test winact image_reelle -- --ignored --nocapture`.
#[test]
#[ignore]
fn image_reelle() {
    let path = std::env::var("NF_IMAGE").expect("NF_IMAGE");
    let arts = nf::e01::load_e01(&path).unwrap();
    for a in arts.iter().filter(|a| a.browser == nf::winact::WINDOWS) {
        println!("{} | {} | notes {:?}", a.kind, a.evidence, a.notes);
        for c in &a.categories {
            println!("   {} : {} ligne(s)", c.name, c.rows.len());
            if let Some(r) = c.rows.first() {
                let cells: Vec<String> = c.columns.iter().take(4).map(|k| format!("{k}={}", s(r, k))).collect();
                println!("      ex. {}", cells.join(" ; "));
            }
        }
    }
}
