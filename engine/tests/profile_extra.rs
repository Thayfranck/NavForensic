//! DIPS, Media History, TransportSecurity, Network Persistent State, WebAssistDatabase :
//! reconnus par la détection et lus de bout en bout.
use navforensics_engine as nf;
use rusqlite::Connection;

const T: i64 = 1_700_000_000_000;
fn webkit(ms: i64) -> i64 {
    (ms + 11_644_473_600_000) * 1000
}
fn get(a: &nf::Artifact, cat: &str, i: usize, col: &str) -> String {
    let c = a.categories.iter().find(|c| c.name == cat).unwrap_or_else(|| panic!("{cat} absente"));
    c.rows[i].get(col).map(|v| v.as_search()).unwrap_or_default()
}
fn time(a: &nf::Artifact, cat: &str, i: usize, col: &str) -> Option<i64> {
    a.categories.iter().find(|c| c.name == cat)?.rows[i].get(col)?.time_ms()
}

#[test]
fn chromium_profile_extras() {
    let t = tempfile::tempdir().unwrap();
    let prof = t.path().join("Google").join("Chrome").join("User Data").join("Default");
    std::fs::create_dir_all(prof.join("Network")).unwrap();

    let dips = prof.join("DIPS");
    Connection::open(&dips)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE bounces(site TEXT PRIMARY KEY, first_site_storage_time INTEGER, last_site_storage_time INTEGER,
               first_user_interaction_time INTEGER, last_user_interaction_time INTEGER, first_stateful_bounce_time INTEGER, last_stateful_bounce_time INTEGER);
             INSERT INTO bounces VALUES ('a.fr', NULL, NULL, {f}, {l}, NULL, NULL);",
            f = webkit(T),
            l = webkit(T + 60_000)
        ))
        .unwrap();
    let a = nf::load_artifact(&dips.to_string_lossy(), None).unwrap();
    assert_eq!(a.browser, "Google Chrome");
    assert_eq!(get(&a, "Interactions par site (DIPS)", 0, "Site"), "a.fr");
    assert_eq!(time(&a, "Interactions par site (DIPS)", 0, "Derniere interaction"), Some(T + 60_000));

    let mh = prof.join("Media History");
    Connection::open(&mh)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE origin(id INTEGER PRIMARY KEY, origin TEXT, last_updated_time_s INTEGER);
             CREATE TABLE playback(id INTEGER PRIMARY KEY, origin_id INTEGER, url TEXT, watch_time_s INTEGER, has_video INTEGER, has_audio INTEGER, last_updated_time_s INTEGER);
             CREATE TABLE playbackSession(id INTEGER PRIMARY KEY, origin_id INTEGER, url TEXT, duration_ms INTEGER, position_ms INTEGER,
               last_updated_time_s INTEGER, title TEXT, artist TEXT, album TEXT, source_title TEXT);
             INSERT INTO playbackSession VALUES (1,1,'https://v.fr/x',300000,120000,{s},'Titre','Artiste','Album','Site');",
            s = T / 1000 + 11_644_473_600
        ))
        .unwrap();
    let a = nf::load_artifact(&mh.to_string_lossy(), None).unwrap();
    assert_eq!(get(&a, "Medias lus (sessions)", 0, "Artiste"), "Artiste");
    assert_eq!(get(&a, "Medias lus (sessions)", 0, "Position (s)"), "120");
    assert_eq!(time(&a, "Medias lus (sessions)", 0, "Date"), Some(T));

    // TransportSecurity : hôte haché retrouvé grâce à l'historique du même profil.
    Connection::open(prof.join("History"))
        .unwrap()
        .execute_batch("CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT); INSERT INTO urls VALUES (1,'https://www.exemple.fr/page');")
        .unwrap();
    let ts = prof.join("Network").join("TransportSecurity");
    let h = nf::profile_extra::hsts_hash("www.exemple.fr");
    std::fs::write(
        &ts,
        format!(r#"{{"sts":[{{"host":"{h}","sts_observed":1700000000.0,"expiry":1731536000.0,"mode":"force-https","sts_include_subdomains":false}},
                    {{"host":"AAAA","sts_observed":1700000000.0}}],"version":2}}"#),
    )
    .unwrap();
    let a = nf::load_artifact(&ts.to_string_lossy(), None).unwrap();
    assert_eq!(get(&a, "Sites HTTPS memorises (HSTS)", 0, "Hote"), "www.exemple.fr");
    assert_eq!(time(&a, "Sites HTTPS memorises (HSTS)", 0, "Dernier acces"), Some(T));
    assert_eq!(get(&a, "Sites HTTPS memorises (HSTS)", 1, "Hote"), "(empreinte) AAAA");

    let nps = prof.join("Network").join("Network Persistent State");
    std::fs::write(
        &nps,
        format!(r#"{{"net":{{"http_server_properties":{{"servers":[{{"server":"https://cdn.x.fr:443","supports_spdy":true,
            "anonymization":["https://site.fr",false],"alternative_service":[{{"protocol_str":"quic","expiration":"{e}","port":443}}]}}],"version":5}}}}}}"#,
            e = webkit(T)
        ),
    )
    .unwrap();
    let a = nf::load_artifact(&nps.to_string_lossy(), None).unwrap();
    let c = "Serveurs contactes (Network Persistent State)";
    assert_eq!(get(&a, c, 0, "Serveur"), "https://cdn.x.fr:443");
    assert_eq!(get(&a, c, 0, "Protocoles alternatifs"), "quic");
    assert_eq!(get(&a, c, 0, "Contexte (site de premier niveau)"), "https://site.fr");
    assert_eq!(time(&a, c, 0, "Expiration Alt-Svc"), Some(T));
}

#[test]
fn edge_webassist() {
    let t = tempfile::tempdir().unwrap();
    let prof = t.path().join("Microsoft").join("Edge").join("User Data").join("Default");
    std::fs::create_dir_all(&prof).unwrap();
    let p = prof.join("WebAssistDatabase");
    Connection::open(&p)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE navigation_history(id INTEGER PRIMARY KEY, last_visited_time INTEGER, title TEXT, url TEXT, num_visits INTEGER);
             INSERT INTO navigation_history VALUES (1,{s},'T','https://e.fr/',3);",
            s = T / 1000
        ))
        .unwrap();
    let a = nf::load_artifact(&p.to_string_lossy(), None).unwrap();
    assert_eq!(a.browser, "Microsoft Edge");
    assert_eq!(get(&a, "Historique Edge (WebAssistDatabase)", 0, "URL"), "https://e.fr/");
    assert_eq!(time(&a, "Historique Edge (WebAssistDatabase)", 0, "Derniere visite"), Some(T));
}

#[test]
fn navigation_paths() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("places.sqlite");
    Connection::open(&p)
        .unwrap()
        .execute_batch(
            "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, last_visit_date INTEGER);
             CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, from_visit INTEGER, place_id INTEGER, visit_date INTEGER, visit_type INTEGER);
             INSERT INTO moz_places VALUES (1,'https://www.google.com/search?q=x','G',1,0),(2,'https://site.fr/','S',1,0),(3,'https://site.fr/page','P',1,0),(4,'https://seule.fr/','O',1,0);
             INSERT INTO moz_historyvisits VALUES (10,0,1,1700000000000000,2),(11,10,2,1700000001000000,1),(12,11,3,1700000002000000,1),(13,0,4,1700000003000000,2);",
        )
        .unwrap();
    let a = nf::load_artifact(&p.to_string_lossy(), None).unwrap();
    let c = nf::parsers::NAV_PATH_CATEGORY;
    assert_eq!(a.categories.iter().find(|x| x.name == c).unwrap().rows.len(), 1);
    assert_eq!(get(&a, c, 0, "Depart"), "https://www.google.com/search?q=x");
    assert_eq!(get(&a, c, 0, "Arrivee"), "https://site.fr/page");
    assert_eq!(get(&a, c, 0, "Etapes"), "3");
    // Visites triées par date décroissante : la page (id 12) vient de site.fr/.
    let v = a.categories.iter().find(|x| x.name == "Visites").unwrap();
    let page = v.rows.iter().find(|r| r.get("URL").unwrap().as_search() == "https://site.fr/page").unwrap();
    assert_eq!(page.get("Venant de").unwrap().as_search(), "https://site.fr/");
}

#[test]
fn visited_links_prove_deleted_visits() {
    let t = tempfile::tempdir().unwrap();
    let prof = t.path().join("Google").join("Chrome").join("User Data").join("Default");
    std::fs::create_dir_all(&prof).unwrap();
    // Historique vidé, mais le favicon de la page reste.
    Connection::open(prof.join("History")).unwrap().execute_batch("CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT);").unwrap();
    Connection::open(prof.join("Favicons"))
        .unwrap()
        .execute_batch("CREATE TABLE icon_mapping(id INTEGER PRIMARY KEY, page_url TEXT); INSERT INTO icon_mapping VALUES (1,'https://cache.fr/page');")
        .unwrap();
    let salt = [1u8, 2, 3, 4, 5, 6, 7, 8];
    let mut d = b"VLnk".to_vec();
    for v in [3u32, 4, 1] {
        d.extend(v.to_le_bytes());
    }
    d.extend(salt);
    for fp in [0, nf::profile_extra::visited_fingerprint(&salt, "https://cache.fr/page"), 0, 12345] {
        d.extend(fp.to_le_bytes());
    }
    let p = prof.join("Visited Links");
    std::fs::write(&p, d).unwrap();
    let a = nf::load_artifact(&p.to_string_lossy(), None).unwrap();
    let c = nf::profile_extra::VISITED_LINKS_CATEGORY;
    assert_eq!(get(&a, c, 0, "URL"), "https://cache.fr/page");
    assert_eq!(get(&a, c, 0, "Dans l'historique"), "Non");
    assert_eq!(a.categories.iter().find(|x| x.name == c).unwrap().rows.len(), 1);
    assert_eq!(get(&a, "Liens visites : bilan", 5, "Valeur"), "1");
}

#[test]
fn firefox_cache2_entry() {
    let t = tempfile::tempdir().unwrap();
    let c2 = t.path().join("Profiles").join("x.default").join("cache2");
    std::fs::create_dir_all(c2.join("entries")).unwrap();
    std::fs::write(c2.join("index"), [0u8; 12]).unwrap();
    let body = b"<html>";
    let key = b"a,:https://site.fr/p";
    let mut d = body.to_vec();
    d.extend(0x1234_5678u32.to_be_bytes()); // empreinte de la clé
    d.extend(0xabcdu16.to_be_bytes()); // un bloc
    for v in [3u32, 7, 1_700_000_000, 1_690_000_000, 0, 1_800_000_000, key.len() as u32, 0] {
        d.extend(v.to_be_bytes());
    }
    d.extend(key);
    d.push(0);
    d.extend(b"request-method\0GET\0response-head\0HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nServer: nginx\r\n\0");
    d.extend((body.len() as u32).to_be_bytes());
    std::fs::write(c2.join("entries").join("ABCDEF"), d).unwrap();
    let a = nf::load_artifact(&c2.join("index").to_string_lossy(), None).unwrap();
    let c = nf::profile_extra::FF_CACHE_CATEGORY;
    assert_eq!(get(&a, c, 0, "URL"), "https://site.fr/p");
    assert_eq!(get(&a, c, 0, "Statut HTTP"), "200");
    assert_eq!(get(&a, c, 0, "Type"), "text/html");
    assert_eq!(get(&a, c, 0, "Recuperations"), "7");
    assert_eq!(time(&a, c, 0, "Derniere recuperation"), Some(1_700_000_000_000));
}

#[test]
fn windows_notifications() {
    let t = tempfile::tempdir().unwrap();
    let dir = t.path().join("Notifications");
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("wpndatabase.db");
    let ft = (1_700_000_000i64 + 11_644_473_600) * 10_000_000;
    Connection::open(&p)
        .unwrap()
        .execute_batch(&format!(
            "CREATE TABLE NotificationHandler(RecordId INTEGER PRIMARY KEY, PrimaryId TEXT);
             CREATE TABLE Notification(Id INTEGER PRIMARY KEY, HandlerId INTEGER, Type TEXT, Payload BLOB, Tag TEXT, \"Group\" TEXT, ExpiryTime INTEGER, ArrivalTime INTEGER);
             INSERT INTO NotificationHandler VALUES (5,'MSEdge');
             INSERT INTO Notification VALUES (1,5,'toast',CAST('<toast><visual><binding><text>Nouveau message</text><text>A &amp; B</text></binding></visual></toast>' AS BLOB),'t','g',0,{ft});"
        ))
        .unwrap();
    let a = nf::load_artifact(&p.to_string_lossy(), None).unwrap();
    let c = "Notifications Windows";
    assert_eq!(get(&a, c, 0, "Texte"), "Nouveau message — A & B");
    assert_eq!(get(&a, c, 0, "Navigateur"), "Microsoft Edge");
    assert_eq!(time(&a, c, 0, "Date"), Some(1_700_000_000_000));
}

#[test]
fn edge_collections_et_cookies_extensions() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("collectionsSQLite");
    let c = Connection::open(&p).unwrap();
    c.execute_batch(
        "CREATE TABLE collections(id TEXT PRIMARY KEY, date_created INTEGER, date_modified INTEGER, title TEXT, position INTEGER);\
         CREATE TABLE items(id TEXT PRIMARY KEY, date_created INTEGER, date_modified INTEGER, title TEXT, source BLOB, type TEXT, text_content TEXT);\
         CREATE TABLE collections_items_relationship(item_id TEXT, parent_id TEXT, position INTEGER);",
    )
    .unwrap();
    c.execute("INSERT INTO collections VALUES('c1',?1,?1,'Achats',0)", [T]).unwrap();
    c.execute(
        "INSERT INTO items VALUES('i1',?1,?1,'Boutique',CAST(?2 AS BLOB),'website',NULL)",
        rusqlite::params![T, r#"{"websiteName":"x","url":"http://boutique.local/p"}"#],
    )
    .unwrap();
    c.execute("INSERT INTO collections_items_relationship VALUES('i1','c1',0)", []).unwrap();
    drop(c);
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.kind, "Collections (Edge)");
    assert_eq!(get(&a, "Collections Edge", 0, "Collection"), "Achats");
    assert_eq!(get(&a, "Collections Edge", 0, "URL"), "http://boutique.local/p");
    assert_eq!(get(&a, "Collections Edge", 0, "Titre"), "Boutique");
    assert_eq!(time(&a, "Collections Edge", 0, "Ajoute"), Some(T));

    let k = d.path().join("Extension Cookies");
    let c = Connection::open(&k).unwrap();
    c.execute_batch("CREATE TABLE cookies(creation_utc INTEGER, host_key TEXT, name TEXT, value TEXT, path TEXT, expires_utc INTEGER, last_access_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, encrypted_value BLOB);\
                     INSERT INTO cookies VALUES(13300000000000000,'chrome-extension://abc','k','v','/',0,0,1,1,x'');").unwrap();
    drop(c);
    assert_eq!(nf::load_artifact(k.to_str().unwrap(), None).unwrap().kind, "Extension Cookies");
}

/// Schéma WebBookmarks d'iOS : `SafariTabs.db` (onglets, iOS 17+) et `Bookmarks.db` (favoris).
fn webbookmarks(path: &std::path::Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.execute_batch(
        "CREATE TABLE bookmarks(id INTEGER PRIMARY KEY, special_id INTEGER, parent INTEGER, type INTEGER, title TEXT, url TEXT, \
         num_children INTEGER, editable INTEGER, deletable INTEGER, hidden INTEGER, hidden_ancestor_count INTEGER, order_index INTEGER, \
         external_uuid TEXT, read INTEGER, last_modified REAL, server_id TEXT, sync_key TEXT, sync_data BLOB, added INTEGER, deleted INTEGER, \
         extra_attributes BLOB, local_attributes BLOB, fetched_icon INTEGER, icon BLOB, dav_generation INTEGER);",
    )
    .unwrap();
    c
}

#[test]
fn safari_ios_onglets_et_favoris() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("SafariTabs.db");
    let c = webbookmarks(&p);
    let mut d = plist::Dictionary::new();
    // 2023-11-14T22:13:20Z
    d.insert("DateLastViewed".into(), plist::Value::Date(std::time::SystemTime::UNIX_EPOCH.checked_add(std::time::Duration::from_secs(1_700_000_000)).unwrap().into()));
    let mut extra = Vec::new();
    plist::Value::Dictionary(d).to_writer_binary(&mut extra).unwrap();
    c.execute("INSERT INTO bookmarks(id,parent,type,title,url,deleted) VALUES(1,0,1,'Groupe A','',0)", []).unwrap();
    c.execute("INSERT INTO bookmarks(id,parent,type,title,url,deleted,extra_attributes) VALUES(2,1,0,'Page','https://exemple.fr/',0,?1)", [extra]).unwrap();
    drop(c);
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.browser, "Safari");
    assert_eq!(a.kind, "SafariTabs.db");
    assert_eq!(get(&a, "Onglets Safari", 0, "Groupe / dossier"), "Groupe A");
    assert_eq!(get(&a, "Onglets Safari", 0, "URL"), "https://exemple.fr/");
    assert_eq!(time(&a, "Onglets Safari", 0, "Derniere consultation"), Some(1_700_000_000_000));
    assert_eq!(a.categories[0].rows.len(), 1, "le groupe lui-même n'est pas une ligne");

    let p = dir.path().join("Bookmarks.db");
    let c = webbookmarks(&p);
    c.execute("INSERT INTO bookmarks(id,parent,type,title,url,deleted) VALUES(3,0,0,'Fav','https://fav.fr/',1)", []).unwrap();
    drop(c);
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(get(&a, "Marque-pages", 0, "URL"), "https://fav.fr/");
    assert_eq!(get(&a, "Marque-pages", 0, "Supprime"), "Oui");
}
