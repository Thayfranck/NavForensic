use navforensics_engine as nf;
use nf::p2p;
use std::path::Path;

// Fixtures synthétiques construites octet par octet (format eMule / bencode documenté),
// pour figer le décodage et vérifier qu'un fichier tronqué donne une erreur, pas un plantage.

const HASH: [u8; 16] = [0x31, 0xD6, 0xCF, 0xE0, 0xD1, 0x6A, 0xE9, 0x31, 0xB7, 0x3C, 0x59, 0xD7, 0xE0, 0xC0, 0x89, 0xC0];
const HASH_HEX: &str = "31D6CFE0D16AE931B73C59D7E0C089C0";

fn cat<'a>(a: &'a nf::Artifact, name: &str) -> &'a nf::Category {
    a.categories.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("categorie {name} absente : {:?}", a.categories.iter().map(|c| &c.name).collect::<Vec<_>>()))
}
fn s(r: &nf::Row, c: &str) -> String {
    r.get(c).map(|c| c.as_search()).unwrap_or_default()
}

/// Écrit `data` à `rel` sous un dossier temporaire, puis détecte et charge le fichier.
fn load(tmp: &Path, rel: &str, data: &[u8]) -> Result<nf::Artifact, String> {
    let p = tmp.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
    let kind = p2p::detect(&p).ok_or("non detecte")?;
    p2p::load(kind, p.to_str().unwrap(), "test".into(), String::new())
}

/// known.met : 1 fichier, tags nouveau format (nom, taille, demandes).
fn known_met() -> Vec<u8> {
    let mut d = vec![0x0E];
    d.extend(1u32.to_le_bytes()); // nombre de fichiers
    d.extend(1_700_000_000u32.to_le_bytes()); // date du fichier
    d.extend(HASH);
    d.extend(0u16.to_le_bytes()); // aucun hash de partie
    d.extend(3u32.to_le_bytes()); // nombre de tags
    let name = b"film vacances.avi";
    d.extend([0x82, 0x01]); // chaîne, FT_FILENAME
    d.extend((name.len() as u16).to_le_bytes());
    d.extend(name);
    d.extend([0x83, 0x02]); // u32, FT_FILESIZE
    d.extend(734_003_200u32.to_le_bytes());
    d.extend([0x88, 0x51]); // u16, FT_ATREQUESTED
    d.extend(7u16.to_le_bytes());
    d
}

#[test]
fn emule_known_met() {
    let tmp = tempfile::tempdir().unwrap();
    let a = load(tmp.path(), "eMule/config/known.met", &known_met()).unwrap();
    assert_eq!(a.browser, "eMule");
    let c = cat(&a, "Fichiers connus (telecharges / partages)");
    assert_eq!(c.rows.len(), 1);
    let r = &c.rows[0];
    assert_eq!(s(r, "Nom"), "film vacances.avi");
    assert_eq!(s(r, "Taille"), "734003200");
    assert_eq!(s(r, "Hash ED2K"), HASH_HEX);
    assert_eq!(s(r, "Demandes"), "7");
    assert_eq!(s(r, "Lien ed2k"), format!("ed2k://|file|film%20vacances.avi|734003200|{HASH_HEX}|/"));
}

#[test]
fn emule_known_met_tronque_ou_invalide() {
    let tmp = tempfile::tempdir().unwrap();
    let d = known_met();
    for cut in [5, 30, d.len() - 1] {
        assert!(load(tmp.path(), "eMule/config/known.met", &d[..cut]).is_err(), "coupure a {cut}");
    }
    let mut bad = d.clone();
    bad[0] = 0x42; // en-tête inconnu
    assert!(load(tmp.path(), "eMule/config/known.met", &bad).is_err());
}

#[test]
fn emule_downloads_txt() {
    let tmp = tempfile::tempdir().unwrap();
    let txt = format!("Date: 06/12/2026\n001.part\ted2k://|file|mon%20fichier.iso|1024|{}|/\nligne sans lien\n", HASH_HEX.to_lowercase());
    let a = load(tmp.path(), "eMule/config/downloads.txt", txt.as_bytes()).unwrap();
    let c = cat(&a, "Liste des telechargements (downloads.txt)");
    assert_eq!(c.rows.len(), 1);
    let r = &c.rows[0];
    assert_eq!(s(r, "Fichier .part"), "001.part");
    assert_eq!(s(r, "Nom"), "mon fichier.iso");
    assert_eq!(s(r, "Taille"), "1024");
    assert_eq!(s(r, "Hash ED2K"), HASH_HEX);
    assert_eq!(s(r, "Liste du"), "06/12/2026");
}

#[test]
fn torrent_info_hash_et_magnet() {
    use sha1::{Digest, Sha1};
    let info = b"d6:lengthi2048e4:name8:test.iso12:piece lengthi16384e6:pieces20:aaaaaaaaaaaaaaaaaaaae";
    let mut d = b"d8:announce20:http://tracker/annce10:created by4:test4:info".to_vec();
    d.extend(info);
    d.push(b'e');
    let ih = hex::encode(Sha1::digest(info));

    let tmp = tempfile::tempdir().unwrap();
    let a = load(tmp.path(), "Users/x/Downloads/test.torrent", &d).unwrap();
    assert_eq!(a.browser, p2p::TORRENT_FILES);
    let r = &cat(&a, "Fichiers .torrent").rows[0];
    assert_eq!(s(r, "Nom"), "test.iso");
    assert_eq!(s(r, "Info-hash"), ih);
    assert_eq!(s(r, "Taille"), "2048");
    assert_eq!(s(r, "Tracker"), "http://tracker/annce");
    assert_eq!(s(r, "Cree par"), "test");
    assert_eq!(s(r, "Lien magnet"), format!("magnet:?xt=urn:btih:{ih}&dn=test.iso"));

    // Tronqué : erreur propre.
    assert!(load(tmp.path(), "Users/x/Downloads/test.torrent", &d[..d.len() - 10]).is_err());
}

#[test]
fn detection_par_chemin_et_contenu() {
    let tmp = tempfile::tempdir().unwrap();
    let w = |rel: &str, data: &[u8]| {
        let p = tmp.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        p2p::detect(&p)
    };
    assert_eq!(w("a/known.met", &[0x0E]), Some("p2p_emule_known"));
    assert_eq!(w("a/x.torrent", b"d4:infodee"), Some("p2p_torrent"));
    assert_eq!(w("b/x.torrent", b"<html>"), None, ".torrent sans bencode");
    // downloads.txt n'est eMule que dans un dossier eMule / aMule.
    assert_eq!(w("eMule/downloads.txt", b"x"), Some("p2p_emule_downloads"));
    assert_eq!(w("Documents/downloads.txt", b"x"), None);
    assert_eq!(w("Shareaza/Data/Profile.xml", b"<gProfile/>"), Some("p2p_shareaza_profile"));
    assert_eq!(w("a/known.met.bak", b"x"), None);
    assert_eq!(w("vide/known.met", b""), None, "fichier vide ignore");
}
