//! Déchiffreur SQLCipher contre des bases produites par l'outil de référence
//! (tests/data/sqlcipher/make_fixtures.py, SQLCipher 4.12).

use navforensics_engine::db::ReadOnlyDb;
use navforensics_engine::sqlcipher::{decrypt_to_temp, decrypt_with_report, is_plain_sqlite, Key, V3, V4};
use std::path::PathBuf;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/sqlcipher").join(name)
}

fn raw_key() -> [u8; 32] {
    let hex = std::fs::read_to_string(data("keys.txt")).unwrap();
    hex::decode(hex.trim()).unwrap().try_into().unwrap()
}

fn rows(db: &ReadOnlyDb) -> Vec<(i64, String)> {
    let mut st = db.conn.prepare("SELECT id, nom FROM t WHERE id <= 3 ORDER BY id").unwrap();
    st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

fn attendu() -> Vec<(i64, String)> {
    vec![(1, "alpha".into()), (2, "bêta".into()), (3, "gamma".into())]
}

#[test]
fn v4_cle_brute() {
    let db = decrypt_to_temp(&data("v4_raw.db"), &Key::Raw(raw_key()), &[V4]).unwrap();
    assert_eq!(rows(&db), attendu());
}

#[test]
fn v4_mot_de_passe() {
    let db = decrypt_to_temp(&data("v4_pass.db"), &Key::Passphrase(b"motdepasse".to_vec()), &[V3, V4]).unwrap();
    assert_eq!(rows(&db), attendu());
}

#[test]
fn v3_mot_de_passe() {
    let db = decrypt_to_temp(&data("v3_pass.db"), &Key::Passphrase(b"motdepasse".to_vec()), &[V4, V3]).unwrap();
    assert_eq!(rows(&db), attendu());
}

#[test]
fn mauvaise_cle() {
    let e = decrypt_to_temp(&data("v4_raw.db"), &Key::Raw([0u8; 32]), &[V4]).err().unwrap();
    assert!(e.contains("clé incorrecte"), "{e}");
}

#[test]
fn base_en_clair_ou_tronquee() {
    let t = tempfile::tempdir().unwrap();
    let court = t.path().join("court.db");
    std::fs::write(&court, &std::fs::read(data("v4_raw.db")).unwrap()[..100]).unwrap();
    assert!(decrypt_to_temp(&court, &Key::Raw(raw_key()), &[V4]).is_err());
    let clair = t.path().join("clair.db");
    rusqlite::Connection::open(&clair).unwrap().execute_batch("CREATE TABLE a(x)").unwrap();
    assert!(is_plain_sqlite(&clair));
    assert!(!is_plain_sqlite(&data("v4_raw.db")));
}

/// Journal WAL non fusionné (chiffré lui aussi) : la ligne 4 n'existe que là.
#[test]
fn v4_wal_non_fusionne() {
    let db = decrypt_to_temp(&data("v4_wal.db"), &Key::Raw(raw_key()), &[V4]).unwrap();
    let n: i64 = db.conn.query_row("SELECT count(*) FROM t", [], |r| r.get(0)).unwrap();
    let d: String = db.conn.query_row("SELECT nom FROM t WHERE id = 4", [], |r| r.get(0)).unwrap();
    assert_eq!((n, d.as_str()), (4, "delta"));
}

/// Revue finale : rien n'est écarté sans le dire.
#[test]
fn page_illisible_signalee() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("abime.db");
    let mut d = std::fs::read(data("v4_raw.db")).unwrap();
    d[4096 * 2 + 100] ^= 0xff; // page 3
    std::fs::write(&p, d).unwrap();
    let (_, notes) = decrypt_with_report(&p, &Key::Raw(raw_key()), &[V4]).unwrap();
    assert!(notes.iter().any(|n| n.contains("1 page(s) illisible(s)")), "{notes:?}");
}

#[test]
fn journal_wal_signale() {
    let (_, notes) = decrypt_with_report(&data("v4_wal.db"), &Key::Raw(raw_key()), &[V4]).unwrap();
    assert!(notes.iter().any(|n| n.contains("1 trame(s) appliquee(s)")), "{notes:?}");
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("w.db");
    std::fs::copy(data("v4_wal.db"), &p).unwrap();
    let mut w = std::fs::read(data("v4_wal.db-wal")).unwrap();
    w[24 + 200] ^= 0xff; // contenu de la première trame
    std::fs::write(t.path().join("w.db-wal"), w).unwrap();
    let (_, notes) = decrypt_with_report(&p, &Key::Raw(raw_key()), &[V4]).unwrap();
    assert!(notes.iter().any(|n| n.contains("trame 1 illisible")), "{notes:?}");
}
