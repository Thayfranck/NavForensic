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
