//! Vue « Partage et diffusion » : envoi constaté, demandes reçues, partage actif.
use navforensics_engine as nf;
use nf::model::{Artifact, Category, Cell, Row};

fn row(pairs: &[(&str, Cell)]) -> Row {
    let mut r = Row::new();
    for (k, v) in pairs {
        r.set(*k, v.clone());
    }
    r
}

#[test]
fn diffusion_ranks_by_bytes_sent() {
    let known = Category::new(
        "Fichiers connus (telecharges / partages)",
        &["Nom", "Hash ED2K", "Demandes", "Envois acceptes", "Octets envoyes"],
        vec![
            row(&[("Nom", Cell::text("a.avi")), ("Hash ED2K", Cell::text("AA")), ("Octets envoyes", Cell::Int(5000)), ("Envois acceptes", Cell::Int(2))]),
            row(&[("Nom", Cell::text("b.avi")), ("Demandes", Cell::Int(3))]),
            row(&[("Nom", Cell::text("c.avi"))]), // ni partage ni envoi : absent
        ],
    );
    let resume = Category::new(
        "Torrents (donnees de reprise)",
        &["Nom", "Info-hash", "Octets envoyes"],
        vec![row(&[("Nom", Cell::text("d.iso")), ("Info-hash", Cell::text("BB")), ("Octets envoyes", Cell::Int(9000))])],
    );
    let lib = Category::new("Bibliotheque partagee", &["Nom", "Partage", "SHA1"], vec![row(&[("Nom", Cell::text("e.mp4")), ("Partage", Cell::text("Oui"))])]);
    let art = |b: &str, c: Vec<Category>| Artifact { evidence: "S".into(), path: String::new(), sha256: String::new(), browser: b.into(), kind: String::new(), categories: c, notes: vec![] };
    let rows = nf::p2p::build_diffusion(&[art("eMule", vec![known]), art("qBittorrent", vec![resume]), art("Shareaza", vec![lib])]);
    let f: Vec<(String, String)> = rows.iter().map(|r| (r.get("Fichier").unwrap().as_search(), r.get("Indice").unwrap().as_search())).collect();
    assert_eq!(f, vec![
        ("d.iso".into(), "Envoi constate".into()),
        ("a.avi".into(), "Envoi constate".into()),
        ("b.avi".into(), "Demandes recues".into()),
        ("e.mp4".into(), "Partage actif".into()),
    ]);
}

#[test]
fn timesketch_csv() {
    let mut r = Row::new();
    r.set("Date", Cell::Time(1_700_000_000_123));
    r.set("Type", Cell::text("Visite"));
    r.set("Detail", Cell::text("https://a.fr/ — Titre \"cite\""));
    r.set("Navigateur", Cell::text("Firefox"));
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("ts.csv");
    assert_eq!(nf::report::export_timesketch(&p.to_string_lossy(), &[r, Row::new()]).unwrap(), 1);
    let s = std::fs::read_to_string(&p).unwrap();
    let mut lines = s.lines();
    assert!(lines.next().unwrap().starts_with("message,datetime,timestamp,timestamp_desc"));
    assert_eq!(
        lines.next().unwrap(),
        "\"Visite : https://a.fr/ — Titre \"\"cite\"\"\",2023-11-14T22:13:20.123+00:00,1700000000123000,\"Visite\",\"Firefox\",\"\",\"\",\"navforensics:timeline\""
    );
}

fn first(a: &nf::Artifact, cat: &str, col: &str) -> String {
    a.categories.iter().find(|c| c.name == cat).unwrap_or_else(|| panic!("{} {:?}", a.kind, a.categories.iter().map(|c| &c.name).collect::<Vec<_>>())).rows[0].get(col).map(|v| v.as_search()).unwrap_or_default()
}

#[test]
fn deluge_vuze_rss() {
    let t = tempfile::tempdir().unwrap();
    let put = |rel: &str, data: &[u8]| {
        let p = t.path().join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, data).unwrap();
        nf::load_artifact(&p.to_string_lossy(), None).unwrap()
    };
    let inner = b"d4:name5:a.iso9:save_path3:C:/14:total_uploadedi700ee";
    let mut d = b"d40:0123456789abcdef0123456789abcdef01234567".to_vec();
    d.extend(format!("{}:", inner.len()).as_bytes());
    d.extend(inner);
    d.push(b'e');
    let a = put("AppData/Roaming/deluge/state/torrents.fastresume", &d);
    let c = "Torrents (donnees de reprise)";
    assert_eq!(first(&a, c, "Nom"), "a.iso");
    assert_eq!(first(&a, c, "Info-hash"), "0123456789abcdef0123456789abcdef01234567");
    assert_eq!(first(&a, c, "Octets envoyes"), "700");

    let a = put("AppData/Roaming/Azureus/downloads.config", b"d9:downloadsld7:torrent17:C:\\t\\film.torrent8:save_dir4:D:/x8:uploadedi55eeee");
    assert_eq!(first(&a, c, "Nom"), "film.torrent");
    assert_eq!(first(&a, c, "Dossier"), "D:/x");
    assert_eq!(first(&a, c, "Octets envoyes"), "55");

    let a = put("AppData/Roaming/uTorrent/rss.dat", b"d5:feedsld3:url14:http://flux.fr5:itemsld4:name3:ep13:url16:http://flux.fr/1eeeee");
    let rss = a.categories.iter().find(|c| c.name == "Flux RSS").unwrap();
    assert_eq!(rss.rows.len(), 2);
    assert_eq!(rss.rows[1].get("Flux").unwrap().as_search(), "http://flux.fr");
    assert_eq!(rss.rows[1].get("Element").unwrap().as_search(), "ep1");
}

#[test]
fn vics_hash_list_matches_exactly() {
    let json = r#"{"odata.metadata":"x","value":[{"MediaID":1,"Category":2,"MD5":"31D6CFE0D16AE931B73C59D7E0C089C0","SHA1":"zz"}]}"#;
    let iocs = nf::parse_iocs(json);
    assert_eq!(iocs.len(), 1);
    assert_eq!(iocs[0].kind, "Hash MD5 (categorie 2)");
    let known = Category::new(
        "Fichiers connus (telecharges / partages)",
        &["Nom", "Hash ED2K"],
        vec![
            row(&[("Nom", Cell::text("a.avi")), ("Hash ED2K", Cell::text("31D6CFE0D16AE931B73C59D7E0C089C0"))]),
            row(&[("Nom", Cell::text("b.avi")), ("Hash ED2K", Cell::text("31D6CFE0D16AE931B73C59D7E0C089C0FF"))]),
        ],
    );
    let art = Artifact { evidence: "S".into(), path: String::new(), sha256: String::new(), browser: "eMule".into(), kind: String::new(), categories: vec![known], notes: vec![] };
    let m = nf::build_ioc_matches(&[art], &iocs);
    assert_eq!(m.len(), 1, "le hash plus long ne doit pas correspondre");
    assert_eq!(nf::parse_iocs("ab12cd34ab12cd34ab12cd34ab12cd34ab12cd34")[0].kind, "Hash SHA1 / BTH");
}

#[test]
fn browser_to_p2p_chain() {
    let art = |b: &str, c: Vec<Category>| Artifact { evidence: "S".into(), path: format!("/x/{b}"), sha256: String::new(), browser: b.into(), kind: String::new(), categories: c, notes: vec![] };
    let visits = Category::new(
        "Visites",
        &["Date visite", "URL"],
        vec![
            row(&[("Date visite", Cell::Time(1_700_000_000_000)), ("URL", Cell::text("magnet:?xt=urn:btih:AERUKZ4JVPG66AJDIVTYTK6N54ASGRLH&dn=Film"))]),
            row(&[("URL", Cell::text("ed2k://|file|a.avi|10|31D6CFE0D16AE931B73C59D7E0C089C0|/"))]),
            row(&[("URL", Cell::text("https://sans-rapport.fr/"))]),
        ],
    );
    let resume = Category::new("Torrents (donnees de reprise)", &["Nom", "Info-hash"], vec![row(&[("Nom", Cell::text("Film")), ("Info-hash", Cell::text("0123456789abcdef0123456789abcdef01234567"))])]);
    let known = Category::new("Fichiers connus (telecharges / partages)", &["Nom", "Hash ED2K"], vec![row(&[("Nom", Cell::text("a.avi")), ("Hash ED2K", Cell::text("31D6CFE0D16AE931B73C59D7E0C089C0"))])]);
    let rows = nf::p2p::build_browser_p2p(&[art("Firefox", vec![visits]), art("qBittorrent", vec![resume]), art("eMule", vec![known])]);
    let mut got: Vec<(String, String)> = rows.iter().map(|r| (r.get("Lien").unwrap().as_search(), r.get("Logiciel P2P").unwrap().as_search())).collect();
    got.sort();
    assert_eq!(got, vec![("Lien ed2k".into(), "eMule".into()), ("Lien magnet".into(), "qBittorrent".into())]);
}
