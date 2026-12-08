//! Messagerie Session : base SQLCipher produite par l'outil de référence
//! (tests/data/sqlcipher/make_fixtures.py), schéma d'après la documentation publique.

use navforensics_engine::comms::{self, CAT_ACCOUNTS, CAT_CONVERSATIONS, CAT_MESSAGES, SESSION};
use navforensics_engine::model::Artifact;
use std::path::{Path, PathBuf};

fn profile(case: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/session").join(case).join("AppData/Roaming/Session")
}

fn load_db(case: &str) -> Artifact {
    let db = profile(case).join("sql/db.sqlite");
    assert_eq!(comms::detect(&db), Some("comm_session_db"));
    comms::load("comm_session_db", db.to_str().unwrap(), "SC-1".into(), "x".into()).unwrap()
}

fn cat<'a>(a: &'a Artifact, name: &str) -> &'a navforensics_engine::model::Category {
    a.categories.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("catégorie {name} absente : {:?}", a.notes))
}

fn text(r: &navforensics_engine::model::Row, k: &str) -> String {
    r.get(k).map(|c| c.as_search()).unwrap_or_default()
}

#[test]
fn session_comptes_conversations_messages() {
    let a = load_db("ok");
    assert_eq!(a.browser, SESSION);
    let acc = cat(&a, CAT_ACCOUNTS);
    assert_eq!(text(&acc.rows[0], "Identifiant Session"), format!("05{}", "aa".repeat(32)));
    let conv = cat(&a, CAT_CONVERSATIONS);
    assert_eq!(conv.rows.len(), 2);
    let bob = conv.rows.iter().find(|r| text(r, "Nom affiché") == "Bob").unwrap();
    assert_eq!(bob.get("Dernière activité").and_then(|c| c.time_ms()), Some(1_765_200_000_000));
    let msgs = cat(&a, CAT_MESSAGES);
    assert_eq!(msgs.rows.len(), 3);
    assert_eq!(msgs.rows.iter().filter(|r| text(r, "Sens") == "outgoing").count(), 1);
}

#[test]
fn session_mot_de_passe() {
    let a = load_db("mdp");
    assert!(a.categories.is_empty());
    assert!(a.notes.iter().any(|n| n.contains("protégée par mot de passe")), "{:?}", a.notes);
}

#[test]
fn session_cle_fausse() {
    let a = load_db("cle");
    assert!(a.categories.is_empty());
    assert!(a.notes.iter().any(|n| n.contains("clé incorrecte")), "{:?}", a.notes);
}

#[test]
fn session_configuration_sans_la_cle() {
    let cfg = profile("ok").join("config.json");
    assert_eq!(comms::detect(&cfg), Some("comm_session_config"));
    let a = comms::load("comm_session_config", cfg.to_str().unwrap(), "SC-1".into(), "x".into()).unwrap();
    let all: String = a.categories.iter().flat_map(|c| c.rows.iter()).map(|r| format!("{r:?}")).collect();
    assert!(all.contains("window"));
    assert!(!all.contains("00112233445566778899"), "la clé ne doit pas apparaître en clair");
}

#[test]
fn pas_de_faux_positif() {
    for p in [
        "C:/Users/u/AppData/Local/Google/Chrome/User Data/Default/Sessions/Session_13300000000000000",
        "C:/Users/u/AppData/Roaming/Mozilla/Firefox/Profiles/x.default/sessionstore.jsonlz4",
        "C:/Users/u/AppData/Roaming/Session/logs/app.log",
    ] {
        assert!(!comms::wanted(p), "{p}");
        assert_eq!(comms::detect(Path::new(p)), None, "{p}");
    }
    assert!(comms::wanted("C:/Users/u/AppData/Roaming/Session/sql/db.sqlite"));
    assert!(comms::wanted("C:/Users/u/AppData/Local/Programs/Session/Session.exe"));
}

/// Arborescence d'utilisateur : profil Session, exécutable, et un dossier Sessions de Chrome.
fn user_tree(root: &Path, db: &[u8]) {
    let s = root.join("Users/u/AppData/Roaming/Session");
    std::fs::create_dir_all(s.join("sql")).unwrap();
    std::fs::copy(profile("ok").join("config.json"), s.join("config.json")).unwrap();
    std::fs::write(s.join("sql/db.sqlite"), db).unwrap();
    let p = root.join("Users/u/AppData/Local/Programs/Session");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("Session.exe"), b"MZ\x90\0pas un vrai PE").unwrap();
    let c = root.join("Users/u/AppData/Local/Google/Chrome/User Data/Default/Sessions");
    std::fs::create_dir_all(&c).unwrap();
    std::fs::write(c.join("Session_13300000000000000"), b"SNSS").unwrap();
}

fn collect(root: &Path, out: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    navforensics_engine::p2p::collect(&mut navforensics_engine::deepscan::LocalDir(root.to_path_buf()), out, &mut found);
    found
}

#[test]
fn collecte_dossier_utilisateur() {
    let (t, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    user_tree(t.path(), &std::fs::read(profile("ok").join("sql/db.sqlite")).unwrap());
    let names: Vec<String> = collect(t.path(), out.path()).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_lowercase()).collect();
    for n in ["config.json", "db.sqlite", "session.exe"] {
        assert!(names.contains(&n.to_string()), "{n} absent de {names:?}");
    }
    assert!(!names.iter().any(|n| n.starts_with("session_")), "{names:?}");
}

#[test]
fn chargement_par_load_artifacts() {
    let (t, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    user_tree(t.path(), &std::fs::read(profile("ok").join("sql/db.sqlite")).unwrap());
    let db = collect(t.path(), out.path()).into_iter().find(|p| p.ends_with("db.sqlite")).unwrap();
    let arts = navforensics_engine::load_artifacts(db.to_str().unwrap(), None).unwrap();
    assert_eq!(arts.len(), 1);
    assert_eq!(arts[0].browser, SESSION);
    assert_eq!(cat(&arts[0], CAT_MESSAGES).rows.len(), 3);
}

#[test]
fn base_tronquee_isolee() {
    let t = tempfile::tempdir().unwrap();
    user_tree(t.path(), &std::fs::read(profile("ok").join("sql/db.sqlite")).unwrap()[..100]);
    let db = t.path().join("Users/u/AppData/Roaming/Session/sql/db.sqlite");
    let arts = navforensics_engine::load_artifacts(db.to_str().unwrap(), None).unwrap();
    assert!(arts[0].categories.is_empty());
    assert!(!arts[0].notes.is_empty());
}

#[test]
fn synthese_session() {
    let a = load_db("ok");
    let cfg = profile("ok").join("config.json");
    let c = comms::load("comm_session_config", cfg.to_str().unwrap(), "SC-1".into(), "x".into()).unwrap();
    let rows = comms::build_comms(&[a, c]);
    assert_eq!(rows.len(), 1, "{rows:?}");
    let r = &rows[0];
    assert_eq!(text(r, "Logiciel"), SESSION);
    assert_eq!(text(r, "Compte"), format!("05{}", "aa".repeat(32)));
    assert_eq!((text(r, "Conversations"), text(r, "Messages")), ("2".into(), "3".into()));
    assert_eq!(r.get("Premiere activite").and_then(|c| c.time_ms()), Some(1_765_100_000_000));
    assert_eq!(r.get("Derniere activite").and_then(|c| c.time_ms()), Some(1_765_200_000_000));
    assert_eq!(comms::COMMS_COLUMNS.len(), 9);
}

/// Revue finale : un config.json d'une autre application rangée dans un dossier « Session »
/// ne doit pas faire conclure à l'usage de la messagerie.
#[test]
fn config_d_une_autre_application() {
    let t = tempfile::tempdir().unwrap();
    let d = t.path().join("Session");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("config.json"), br#"{"theme":"dark","lang":"fr"}"#).unwrap();
    assert_eq!(comms::detect(&d.join("config.json")), None);
    std::fs::write(d.join("config.json"), br#"{"dbHasPassword":true}"#).unwrap();
    assert_eq!(comms::detect(&d.join("config.json")), Some("comm_session_config"));
}

#[test]
fn base_abimee_signalee_dans_l_artefact() {
    let t = tempfile::tempdir().unwrap();
    let s = t.path().join("Session");
    std::fs::create_dir_all(s.join("sql")).unwrap();
    std::fs::copy(profile("ok").join("config.json"), s.join("config.json")).unwrap();
    let mut d = std::fs::read(profile("ok").join("sql/db.sqlite")).unwrap();
    for pg in 1..d.len() / 4096 {
        d[pg * 4096 + 50] ^= 0xff; // toutes les pages sauf la première
    }
    std::fs::write(s.join("sql/db.sqlite"), d).unwrap();
    let a = comms::load("comm_session_db", s.join("sql/db.sqlite").to_str().unwrap(), "SC".into(), "x".into()).unwrap();
    assert!(a.notes.iter().any(|n| n.contains("illisible")), "{:?}", a.notes);
}
