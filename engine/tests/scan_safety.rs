//! Le parcours d'un dossier ne sort pas du scellé ; une copie extraite n'invente pas de date.
use navforensics_engine as nf;

#[test]
fn scan_folder_skips_junctions() {
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("SiteSecurityServiceState.txt"), "x").unwrap();
    assert_eq!(nf::scan_folder(&outside.path().to_string_lossy()).len(), 1);

    let root = tempfile::tempdir().unwrap();
    let link = root.path().join("Application Data");
    // Jonction (pas de droits administrateur requis, contrairement à un lien symbolique).
    let ok = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(outside.path())
        .output()
        .is_ok_and(|o| o.status.success());
    if !ok {
        eprintln!("jonction impossible ici : test ignoré");
        return;
    }
    assert!(nf::scan_folder(&root.path().to_string_lossy()).is_empty());
    let _ = std::fs::remove_dir(&link);
}

#[test]
fn extracted_copy_has_no_folder_based_install_date() {
    let t = tempfile::tempdir().unwrap();
    let f = t.path().join("Default").join("History");
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, "x").unwrap();
    assert_eq!(nf::browser_version_install(&f.to_string_lossy()).1, None);
}

#[test]
fn dossier_illisible_signale() {
    let t = tempfile::tempdir().unwrap();
    assert!(nf::scan_folder_noting(&t.path().to_string_lossy()).1.is_empty());
    let (found, denied) = nf::scan_folder_noting(&t.path().join("absent").to_string_lossy());
    assert!(found.is_empty());
    assert!(denied.len() == 1 && denied[0].contains("absent"), "{denied:?}");
}
