//! NavForensics — coeur d'analyse forensique des bases de navigateurs.
//!
//! Lecture seule sur copie (sidecars -wal/-shm inclus), empreinte SHA-256,
//! conversions d'horodatage par navigateur, aucun secret dechiffre.

pub mod sqlite_export;
pub use sqlite_export::{export_sqlite, SqliteStats, BIBLIOTHEQUE};
pub mod db;
pub mod ese;
pub mod model;
pub mod carve;
pub mod chromium_crypt;
pub mod chromium_login;
pub mod crypto;
pub mod e01;
pub mod vhd;
pub mod ad1;
pub mod cancel;
pub mod fat;
pub mod firefox_login;
pub mod ioc;
pub mod limits;
pub mod leveldb;
pub mod parsers;
pub mod profiles;
pub mod pdf;
pub mod report;
pub mod sessions;
pub mod taxonomy;
pub mod time;
pub mod tor;
pub mod mibrowser;
pub mod onion;
pub mod doctext;
pub mod deepscan;
pub mod gaps;
pub mod traces;
pub mod zone;
pub mod cache;
pub mod comms;
pub mod sqlcipher;
pub mod indexeddb;
pub mod social;
pub mod uploads;
pub mod p2p;
pub mod winact;
pub mod vss;
pub mod registry;
pub mod case;
pub mod views;
pub mod profile_extra;
pub mod mobile;

pub use model::{Artifact, Category, Cell, Row};
pub use report::{CaseInfo, ReportOptions};
pub use taxonomy::{
    build_flagged, classify_url, sub_category, FLAGGED_COLUMNS, FLAGGED_SUB, SUBCATEGORY_ORDER,
};
pub use crypto::{build_crypto, CRYPTO_COLUMNS};
pub use firefox_login::{decrypt_profile, decrypt_profiles, FxLogin};
pub use chromium_login::{read_logins as read_chromium_logins, ChrLogin};
pub use chromium_crypt::{app_bound_active, decrypt_value as chromium_decrypt_value, is_app_bound, master_key as chromium_master_key};
pub use limits::{build_limits, Limit, LIMITS_COLUMNS};
pub use ioc::{build_ioc_matches, build_ioc_matches_capped, MAX_MATCHES as IOC_MAX_MATCHES, parse_iocs, Ioc, IOC_COLUMNS};
pub use profiles::{
    build_cast_devices, build_extensions, build_sync_accounts, build_sync_devices, CAST_COLUMNS,
    EXT_COLUMNS, SYNC_COLUMNS, SYNC_DEVICE_COLUMNS,
};
pub use views::{
    b64_decode, build_darkweb, build_open_tabs, build_still_open_tabs, build_merged, MERGED_VIEWS, OPEN_TABS_COLUMNS, build_domain_summary, build_top_domains, DARKWEB_COLUMNS,
    TOP_DOMAIN_COLUMNS, build_sessions, SESSIONS_COLUMNS, build_vss_vanished, VSS_VANISHED_COLUMNS, build_downloads, build_ga_cookies, build_geolocation,
    build_geopoints, build_heatmap, build_histogram, build_identity, build_online_services,
    build_recovered, build_search_terms, build_stats, build_timeline, build_vpn, carve_cache_html,
    carve_cache_media, carve_cache_urls, last_visit, row_site, search_all, search_keywords, HtmlItem, HtmlResource,
    MediaItem, DOMAIN_COLUMNS, DOWNLOADS_COLUMNS, GA_COLUMNS, GEOPOINT_COLUMNS, GEO_COLUMNS,
    build_viewed_media, carve_cache_thumbs, media_kind, MEDIA_VIEW_COLUMNS, ThumbItem,
    HEATMAP_COLUMNS, HISTO_COLUMNS, HTML_MAX_ITEMS, IDENTITY_COLUMNS, MEDIA_MAX_BYTES,
    MEDIA_MAX_ITEMS, ONLINE_COLUMNS, RECOVERED_COLUMNS, SEARCH_COLUMNS, SEARCH_KW_COLUMNS,
    SEARCH_TERMS_COLUMNS, STATS_COLUMNS, TAG_COLUMNS, TIMELINE_COLUMNS, TIMELINE_CORE,
    TIMELINE_NOISY, VPN_COLUMNS,
};

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Version et date d'installation du navigateur, déduites au mieux des fichiers
/// voisins du profil (Chromium « Last Version », Firefox compatibility.ini /
/// times.json, date de création du dossier de profil). Best-effort : renvoie
/// None quand l'information n'est pas disponible.
pub fn browser_version_install(path: &str) -> (Option<String>, Option<i64>) {
    let p = Path::new(path);
    let profile = match p.parent() {
        Some(d) => d,
        None => return (None, None),
    };
    let mut version: Option<String> = None;
    let mut installed: Option<i64> = None;

    // Firefox : compatibility.ini (LastVersion=...)
    if let Ok(txt) = std::fs::read_to_string(profile.join("compatibility.ini")) {
        for line in txt.lines() {
            if let Some(v) = line.strip_prefix("LastVersion=") {
                let v = v.split(['_', ' ']).next().unwrap_or(v).trim();
                if !v.is_empty() {
                    version = Some(v.to_string());
                }
            }
        }
    }
    // Tor Browser : tbb_version.json dans un dossier parent (prime sur compatibility.ini).
    for dir in profile.ancestors().take(6) {
        for f in [dir.join("tbb_version.json"), dir.join("Browser").join("tbb_version.json")] {
            let v = std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
            if let Some(v) = v.as_ref().and_then(|v| v["version"].as_str()) {
                version = Some(v.to_string());
            }
        }
    }
    // Firefox : times.json ("created": <ms>)
    if let Ok(txt) = std::fs::read_to_string(profile.join("times.json")) {
        if let Some(idx) = txt.find("\"created\"") {
            let digits: String = txt[idx..]
                .chars()
                .skip_while(|c| !c.is_ascii_digit())
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(ms) = digits.parse::<i64>() {
                installed = Some(ms);
            }
        }
    }
    // Chromium : <User Data>/Last Version (parent du dossier de profil)
    if version.is_none() {
        if let Some(userdata) = profile.parent() {
            if let Ok(txt) = std::fs::read_to_string(userdata.join("Last Version")) {
                let v = txt.trim().to_string();
                if !v.is_empty() {
                    version = Some(v);
                }
            }
        }
    }
    // Installation ≈ création du dossier de profil, sauf pour une copie extraite d'une
    // image (dossier temporaire créé à l'extraction : ce serait la date du jour).
    if installed.is_none() && !profile.starts_with(std::env::temp_dir()) {
        if let Ok(meta) = std::fs::metadata(profile) {
            if let Ok(ct) = meta.created() {
                if let Ok(d) = ct.duration_since(std::time::UNIX_EPOCH) {
                    installed = Some(d.as_millis() as i64);
                }
            }
        }
    }
    (version, installed)
}

/// Version et installation de la source `a` : celles du logiciel P2P, sinon du navigateur.
pub fn source_version_install(arts: &[Artifact], a: &Artifact) -> (Option<String>, Option<i64>) {
    if p2p::is_p2p(&a.browser) {
        p2p::version_install(arts, &a.browser)
    } else if winact::is_winact(&a.browser) {
        (None, None)
    } else {
        browser_version_install(&a.path)
    }
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn json_kind(path: &Path) -> Option<&'static str> {
    let data: serde_json::Value = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let obj = data.as_object()?;
    if obj.contains_key("roots") {
        return Some("chromium_bookmarks");
    }
    if data.get("logins").map(|v| v.is_array()).unwrap_or(false) {
        return Some("firefox_logins");
    }
    if ["account_info", "extensions", "profile", "session"]
        .iter()
        .any(|k| obj.contains_key(*k))
    {
        return Some("chromium_preferences");
    }
    None
}

fn plist_kind(path: &Path) -> Option<&'static str> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_lowercase();
    if name.contains("download") {
        return Some("safari_downloads");
    }
    if name.contains("bookmark") {
        return Some("safari_bookmarks");
    }
    let v = plist::Value::from_file(path).ok()?;
    let d = v.as_dictionary()?;
    if d.contains_key("ClosedTabOrWindowPersistentStates") {
        return Some("safari_closedtabs");
    }
    if d.contains_key("DownloadHistory") {
        return Some("safari_downloads");
    }
    if d.get("WebBookmarkType").and_then(|x| x.as_string()) == Some("WebBookmarkTypeList")
        || d.contains_key("Children")
    {
        return Some("safari_bookmarks");
    }
    None
}

pub fn detect(path: &Path) -> Option<&'static str> {
    detect_open(path).map(|(k, _)| k)
}

/// Comme `detect`, mais rend aussi la copie SQLite ouverte pour la détection :
/// le chargement la réutilise au lieu de recopier la base.
fn detect_open(path: &Path) -> Option<(&'static str, Option<db::ReadOnlyDb>)> {
    match detect_head(path)? {
        SQLITE_HEAD => {
            let dbh = db::ReadOnlyDb::open(path).ok()?;
            Some((sqlite_kind(&dbh)?, Some(dbh)))
        }
        k => Some((k, None)),
    }
}

/// Marqueur interne : en-tête SQLite, type à préciser par les tables.
const SQLITE_HEAD: &str = "\0sqlite";

fn detect_head(path: &Path) -> Option<&'static str> {
    if let Some(k) = p2p::detect(path).or_else(|| comms::detect(path)).or_else(|| winact::detect(path)) {
        return Some(k);
    }
    // Reconnaissance par nom : WebCacheV*.dat (base ESE IE/Edge Legacy), souvent
    // verrouillee en live donc parfois illisible — on la reconnait quand meme.
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        let n = name.to_ascii_lowercase();
        if indexeddb::is_chromium_idb(path) {
            return Some("chromium_indexeddb");
        }
        if n.ends_with(zone::ZONE_SUFFIX) {
            return Some("zone_identifiers");
        }
        if n.starts_with("webcachev") && n.ends_with(".dat") {
            return Some("ie_webcache");
        }
        if n == "sitesecurityservicestate.txt" || n == "sitesecurityservicestate.bin" {
            return Some("firefox_hsts");
        }
        if n == "visited links" {
            return Some("chromium_visitedlinks");
        }
        let parent = path.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if n == "current" && parent == "platform notifications" {
            return Some("chromium_notifications");
        }
        if n == "index" && parent == "cache2" && path.with_file_name("entries").is_dir() {
            return Some("firefox_cache2");
        }
        if n == "transportsecurity" {
            return Some("chromium_transportsecurity");
        }
        if n == "network persistent state" {
            return Some("chromium_netstate");
        }
        if n.ends_with(".binarycookies") {
            return Some("safari_cookies");
        }
        if n.starts_with("torrc") {
            let txt = std::fs::read_to_string(path).ok()?;
            return tor::is_torrc_text(&txt).then_some("tor_torrc");
        }
    }
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 16];
    let n = f.read(&mut head).ok()?;
    let head = &head[..n];
    if tor::is_tor_state(head) {
        return Some("tor_state");
    }
    if head.starts_with(b"SNSS") {
        return Some("chromium_session");
    }
    if head.starts_with(b"mozLz4a\0") || head.starts_with(b"mozLz40\0") {
        return Some("firefox_session");
    }
    if head.len() >= 8 && head[4..8] == [0xef, 0xcd, 0xab, 0x89] {
        return Some("ie_webcache");
    }
    let trimmed: &[u8] = {
        let mut i = 0;
        while i < head.len() && head[i].is_ascii_whitespace() {
            i += 1;
        }
        &head[i..]
    };
    if trimmed.first() == Some(&b'{') {
        return json_kind(path);
    }
    if head.starts_with(b"bplist00") || trimmed.starts_with(b"<?xml") || trimmed.starts_with(b"<plist")
    {
        return plist_kind(path);
    }

    // n'essaie d'ouvrir en SQLite (ce qui copie le fichier) que si l'en-tete
    // est bien celle d'une base SQLite : evite de copier caches/images lors d'un
    // scan de dossier.
    head.starts_with(b"SQLite format 3\0").then_some(SQLITE_HEAD)
}

fn sqlite_kind(dbh: &db::ReadOnlyDb) -> Option<&'static str> {
    let t = dbh.table_names();
    let has = |n: &str| t.contains(n);
    if mibrowser::history_table(&dbh).is_some() {
        Some("mibrowser")
    } else if profile_extra::is_dips(&dbh) {
        Some("chromium_dips")
    } else if profile_extra::is_media_history(&dbh) {
        Some("chromium_mediahistory")
    } else if profile_extra::is_edge_collections(&dbh) {
        Some("chromium_collections")
    } else if profile_extra::is_webassist(&dbh) {
        Some("chromium_webassist")
    } else if profile_extra::is_webbookmarks(&dbh) {
        Some("safari_webbookmarks")
    } else if profile_extra::is_cloudtabs(&dbh) {
        Some("safari_cloudtabs")
    } else if has("tabs") && dbh.columns("tabs").contains("last_viewed_time") {
        Some("safari_tabs")
    } else if indexeddb::is_firefox_idb(&dbh) {
        Some("firefox_indexeddb")
    } else if traces::is_predictor(&dbh) {
        Some("chromium_predictor")
    } else if traces::is_permissions(&dbh) {
        Some("firefox_permissions")
    } else if uploads::is_content_prefs(&dbh) {
        Some("firefox_contentprefs")
    } else if has("moz_places") {
        Some("firefox_places")
    } else if has("moz_cookies") {
        Some("firefox_cookies")
    } else if has("moz_formhistory") {
        Some("firefox_formhistory")
    } else if has("moz_icons") && has("moz_pages_w_icons") {
        Some("firefox_favicons")
    } else if has("favicons") && has("icon_mapping") {
        Some("chromium_favicons")
    } else if has("history_items") && has("history_visits") {
        Some("safari_history")
    } else if has("omni_box_shortcuts") {
        Some("chromium_shortcuts")
    } else if has("top_sites") {
        Some("chromium_topsites")
    } else if has("urls") && has("visits") {
        Some("chromium_history")
    } else if has("logins") {
        Some("chromium_logins")
    } else if has("autofill") {
        Some("chromium_webdata")
    } else if has("cookies") {
        Some("chromium_cookies")
    } else {
        None
    }
}

const CHROMIUM: &str = "Chromium (Chrome/Edge/Brave/Opera/Vivaldi)";
pub const TOR_BROWSER: &str = "Tor Browser";

/// Firefox et ses dérivés (Tor Browser) : mêmes fichiers de profil.
pub fn is_firefox_family(browser: &str) -> bool {
    browser == "Firefox" || browser == TOR_BROWSER || FIREFOX_FORKS.iter().any(|(_, n)| *n == browser)
}

/// Dérivés de Firefox reconnus par leur chemin (mêmes fichiers de profil).
const FIREFOX_FORKS: &[(&str, &str)] = &[
    ("mullvadbrowser", "Mullvad Browser"),
    ("mullvad browser", "Mullvad Browser"),
    ("librewolf", "LibreWolf"),
    ("waterfox", "Waterfox"),
    ("floorp", "Floorp"),
    ("/zen/", "Zen Browser"),
];

/// `prefs.js` d'un Tor Browser : reconnaît un dossier Tor renommé.
pub fn is_tor_prefs(text: &str) -> bool {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| {
        regex::Regex::new(r#"(?i)user_pref\("(?:extensions\.torlauncher|extensions\.torbutton|torbrowser\.)"#).unwrap()
    })
    .is_match(text)
}

/// Signatures de chemin (desktop + conteneurs/paquets mobiles) → navigateur.
/// Reconnaît les éditeurs Chromium au-delà des cinq de bureau : Samsung
/// Internet, UC Browser, Arc, Yandex, Opera GX, ainsi que les paquets Android
/// (`com.*`) et les conteneurs iOS. Les signatures les plus spécifiques
/// passent avant les plus génériques.
const BROWSER_PATH_SIGS: &[(&[&str], &str)] = &[
    // Google Chrome (desktop, Android com.android.chrome, iOS com.google.chrome.ios)
    (&["/google/chrome", "com.android.chrome", "com.google.chrome", "chrome.ios"], "Google Chrome"),
    // Microsoft Edge (desktop ; Android com.microsoft.emmx ; iOS com.microsoft.msedge)
    (&["/microsoft/edge", "com.microsoft.emmx", "com.microsoft.msedge"], "Microsoft Edge"),
    // Brave (desktop ; Android com.brave.browser ; iOS com.brave.ios.browser)
    (&["/bravesoftware", "/brave-browser", "com.brave"], "Brave"),
    // Opera GX (avant Opera générique)
    (&["/opera gx", "com.opera.gx"], "Opera GX"),
    // Opera (desktop ; Android com.opera.browser ; Opera Mini com.opera.mini.native)
    (&["/opera software", "/opera stable", "com.opera.browser", "com.opera.mini", "/com.opera"], "Opera"),
    // Vivaldi (desktop ; Android com.vivaldi.browser)
    (&["/vivaldi", "com.vivaldi"], "Vivaldi"),
    // Samsung Internet (Android com.sec.android.app.sbrowser)
    (&["com.sec.android.app.sbrowser", "/sbrowser", "samsung internet"], "Samsung Internet"),
    // UC Browser (Android com.ucmobile / com.uc.browser)
    (&["com.ucmobile", "com.uc.browser", "ucbrowser", "/ucmobile"], "UC Browser"),
    // Yandex (desktop /yandex ; Android com.yandex.browser)
    (&["yandexbrowser", "com.yandex.browser", "/yandex"], "Yandex"),
    // Arc (The Browser Company ; desktop + iOS company.thebrowser.*)
    (&["/thebrowsercompany", "company.thebrowser", "/arc/user data", "/arc.app"], "Arc"),
    // Chromium générique (en dernier)
    (&["/chromium", "org.chromium"], "Chromium"),
];

/// Précise le vrai navigateur d'après le chemin (dossier éditeur desktop ou
/// paquet/conteneur mobile). S'applique quand la détection par contenu a rendu
/// l'étiquette Chromium générique.
fn refine_browser(browser: &str, path: &str) -> String {
    if browser == "Firefox" {
        let p = path.to_ascii_lowercase().replace('\\', "/");
        if ["torbrowser", "tor browser", "tor-browser"].iter().any(|s| p.contains(s)) {
            return TOR_BROWSER.to_string();
        }
        if let Some((_, name)) = FIREFOX_FORKS.iter().find(|(s, _)| p.contains(s)) {
            return (*name).to_string();
        }
    }
    if browser == CHROMIUM {
        let p = path.to_ascii_lowercase().replace('\\', "/");
        for (sigs, name) in BROWSER_PATH_SIGS {
            if sigs.iter().any(|s| p.contains(s)) {
                return (*name).to_string();
            }
        }
    }
    browser.to_string()
}

fn labels(kind: &str) -> (&'static str, String) {
    let browser = match kind {
        k if k.starts_with("chromium_") => CHROMIUM,
        k if k.starts_with("firefox_") => "Firefox",
        k if k.starts_with("safari_") => "Safari",
        "ie_webcache" => "Internet Explorer / Edge Legacy",
        "tor_state" | "tor_torrc" => TOR_BROWSER,
        "mibrowser" => mibrowser::MI_BROWSER,
        "zone_identifiers" => zone::ZONE_BROWSER,
        _ => "?",
    };
    let kindlbl = match kind {
        "chromium_history" => "History",
        "chromium_cookies" => "Cookies",
        "chromium_logins" => "Login Data",
        "chromium_webdata" => "Web Data",
        "chromium_bookmarks" => "Bookmarks",
        "chromium_shortcuts" => "Shortcuts",
        "chromium_topsites" => "Top Sites",
        "chromium_favicons" => "Favicons",
        "chromium_preferences" => "Preferences",
        "chromium_session" => "Session (SNSS)",
        "chromium_predictor" => "Network Action Predictor",
        "chromium_dips" => "DIPS",
        "chromium_mediahistory" => "Media History",
        "chromium_webassist" => "WebAssistDatabase",
        "chromium_collections" => "Collections (Edge)",
        "chromium_transportsecurity" => "TransportSecurity",
        "chromium_netstate" => "Network Persistent State",
        "chromium_visitedlinks" => "Visited Links",
        "chromium_notifications" => "Platform Notifications",
        "firefox_cache2" => "cache2",
        "safari_cookies" => "Cookies.binarycookies",
        "safari_cloudtabs" => "CloudTabs.db",
        "safari_webbookmarks" => "Bookmarks.db",
        "safari_closedtabs" => "RecentlyClosedTabs.plist",
        "firefox_permissions" => "permissions.sqlite",
        "firefox_contentprefs" => "content-prefs.sqlite",
        "firefox_hsts" => "SiteSecurityServiceState",
        "zone_identifiers" => "Zone.Identifier",
        "chromium_indexeddb" | "firefox_indexeddb" => "IndexedDB",
        "firefox_places" => "places.sqlite",
        "firefox_cookies" => "cookies.sqlite",
        "firefox_formhistory" => "formhistory.sqlite",
        "firefox_favicons" => "favicons.sqlite",
        "firefox_logins" => "logins.json",
        "firefox_session" => "sessionstore.jsonlz4",
        "safari_history" => "History.db",
        "safari_tabs" => "BrowserState.db",
        "safari_downloads" => "Downloads.plist",
        "safari_bookmarks" => "Bookmarks.plist",
        "ie_webcache" => "WebCacheV01.dat (ESE)",
        "tor_state" => "Tor state",
        "mibrowser" => "browser2.db",
        "tor_torrc" => "torrc",
        other => other,
    };
    (browser, kindlbl.to_string())
}

/// Comme `load_artifact`, mais une ruche du registre donne un artefact par
/// logiciel P2P (aucun si elle n'en mentionne pas).
pub fn load_artifacts(path_str: &str, evidence: Option<String>) -> Result<Vec<Artifact>, String> {
    let path = Path::new(path_str);
    let (kind, dbh) = detect_open(path)
        .ok_or_else(|| format!("Type de base non reconnu : {}", path.display()))?;
    if kind == "p2p_reg" {
        let evidence = evidence.unwrap_or_else(|| path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string());
        return p2p::load_registry(path_str, evidence, sha256_file(path)?);
    }
    load_detected(path_str, kind, dbh, evidence).map(|a| vec![a])
}

pub fn load_artifact(path_str: &str, evidence: Option<String>) -> Result<Artifact, String> {
    let path = Path::new(path_str);
    let (kind, dbh) = detect_open(path)
        .ok_or_else(|| format!("Type de base non reconnu : {}", path.display()))?;
    load_detected(path_str, kind, dbh, evidence)
}

/// `dbh` : copie SQLite déjà ouverte par `detect_open` (None hors SQLite).
fn load_detected(path_str: &str, kind: &'static str, dbh: Option<db::ReadOnlyDb>, evidence: Option<String>) -> Result<Artifact, String> {
    let path = Path::new(path_str);
    if kind.starts_with("p2p_") {
        let evidence = evidence.unwrap_or_else(|| path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string());
        if kind == "p2p_reg" {
            return p2p::load_registry(path_str, evidence, sha256_file(path)?)?
                .into_iter()
                .next()
                .ok_or_else(|| "Aucune trace de logiciel P2P dans cette ruche.".to_string());
        }
        return p2p::load(kind, path_str, evidence, sha256_file(path)?);
    }
    if kind.starts_with("comm_") {
        let evidence = evidence.unwrap_or_else(|| path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string());
        return comms::load(kind, path_str, evidence, sha256_file(path)?);
    }
    if kind.starts_with("win_") {
        let evidence = evidence.unwrap_or_else(|| path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string());
        // Dossiers chargés en bloc (Recent, Prefetch…) : empreinte par fichier dans les lignes.
        let sha = if path.is_dir() { String::new() } else { sha256_file(path)? };
        return winact::load(kind, path_str, evidence, sha);
    }
    let (browser, mut kindlbl) = labels(kind);
    // Mots de passe du compte Google (Chrome 2023+) : même schéma que Login Data.
    // Cookies des extensions : même schéma que Cookies.
    for (k, f) in [("chromium_logins", "Login Data For Account"), ("chromium_cookies", "Extension Cookies"), ("safari_webbookmarks", "SafariTabs.db")] {
        if kind == k && path.file_name().is_some_and(|n| n.eq_ignore_ascii_case(f)) {
            kindlbl = f.into();
        }
    }
    let mut browser = refine_browser(browser, path_str);
    if browser == "Firefox" {
        let prefs = path.with_file_name("prefs.js");
        if std::fs::read_to_string(prefs).is_ok_and(|t| is_tor_prefs(&t)) {
            browser = TOR_BROWSER.to_string();
        }
    }
    let sha = sha256_file(path)?;
    let evidence = evidence.unwrap_or_else(|| {
        path.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_string()
    });

    let mut notes = Vec::new();
    let categories: Vec<Category> = match kind {
        "chromium_bookmarks" => parsers::chromium_bookmarks(path)?,
        "chromium_preferences" => parsers::chromium_preferences(path)?,
        "chromium_session" => sessions::chromium_session(path)?,
        "firefox_logins" => parsers::firefox_logins(path)?,
        "firefox_session" => sessions::firefox_session(path)?,
        "safari_downloads" => parsers::safari_downloads(path)?,
        "safari_bookmarks" => parsers::safari_bookmarks(path)?,
        "ie_webcache" => ese::parse_ie_webcache(path)?,
        "tor_state" => tor::tor_state(path)?,
        "tor_torrc" => tor::tor_torrc(path)?,
        "firefox_hsts" => traces::firefox_hsts(path)?,
        "zone_identifiers" => zone::zone_categories(path)?,
        "chromium_indexeddb" => indexeddb::chromium_indexeddb(path, &mut notes),
        "chromium_transportsecurity" => profile_extra::chromium_transport_security(path)?,
        "chromium_netstate" => profile_extra::chromium_network_state(path)?,
        "chromium_visitedlinks" => profile_extra::chromium_visited_links(path)?,
        "chromium_notifications" => profile_extra::chromium_platform_notifications(path.parent().unwrap_or(path)),
        "firefox_cache2" => profile_extra::firefox_cache2(path)?,
        "safari_cookies" => profile_extra::safari_binarycookies(path)?,
        "safari_closedtabs" => profile_extra::safari_closed_tabs(path)?,
        _ => {
            let dbh = match dbh {
                Some(d) => d,
                None => db::ReadOnlyDb::open(path)?,
            };
            let mut cats = match kind {
                "chromium_history" => {
                    let mut c = parsers::chromium_history(&dbh)?;
                    c.extend(profile_extra::partitioned_visited_links(&dbh));
                    if let Some(dir) = path.parent() {
                        profiles::resolve_origin_devices(&mut c, dir);
                    }
                    c
                }
                "chromium_cookies" => parsers::chromium_cookies(&dbh)?,
                "chromium_webdata" => parsers::chromium_webdata(&dbh)?,
                "chromium_logins" => parsers::chromium_logins(&dbh)?,
                "chromium_shortcuts" => parsers::chromium_shortcuts(&dbh)?,
                "chromium_topsites" => parsers::chromium_topsites(&dbh)?,
                "chromium_favicons" => parsers::chromium_favicons(&dbh)?,
                "firefox_places" => parsers::firefox_places(&dbh)?,
                "firefox_cookies" => parsers::firefox_cookies(&dbh)?,
                "firefox_formhistory" => parsers::firefox_formhistory(&dbh)?,
                "firefox_favicons" => parsers::firefox_favicons(&dbh)?,
                "safari_history" => parsers::safari_history(&dbh)?,
                "mibrowser" => mibrowser::mi_browser(&dbh)?,
                "chromium_predictor" => traces::chromium_predictor(&dbh)?,
                "safari_tabs" => sessions::safari_tabs(&dbh)?,
                "firefox_indexeddb" => indexeddb::firefox_indexeddb(&dbh, &mut notes)?,
                "firefox_permissions" => traces::firefox_permissions(&dbh)?,
                "firefox_contentprefs" => uploads::firefox_content_prefs(&dbh)?,
                "chromium_dips" => profile_extra::chromium_dips(&dbh)?,
                "chromium_mediahistory" => profile_extra::chromium_media_history(&dbh)?,
                "chromium_webassist" => profile_extra::edge_webassist(&dbh)?,
                "chromium_collections" => profile_extra::edge_collections(&dbh)?,
                "safari_cloudtabs" => profile_extra::safari_cloudtabs(&dbh)?,
                "safari_webbookmarks" => profile_extra::safari_webbookmarks(&dbh, path)?,
                _ => vec![],
            };
            if kind == "firefox_places" {
                cats.extend(traces::firefox_inputhistory(&dbh));
                cats.extend(traces::firefox_clear_settings(&path.with_file_name("prefs.js")));
            }
            if kind == "chromium_history" || kind == "firefox_places" {
                cats.extend(gaps::history_gaps(&dbh, kind == "firefox_places", &mut notes));
            }
            cats
        }
    };

    let mut categories: Vec<Category> =
        categories.into_iter().filter(|c| !c.rows.is_empty()).collect();

    // Carving des enregistrements supprimes (freelist, freeblocks, zone non
    // allouee, versions anciennes du -wal) pour les bases SQLite porteuses d'URL.
    if carve_target(kind) {
        let (c, n) = carve::carve_sqlite(path);
        categories.extend(c);
        notes.extend(n);
    }

    if categories.is_empty() {
        notes.push(limits::NOTE_EMPTY.to_string());
    }

    Ok(Artifact {
        evidence,
        path: path_str.to_string(),
        sha256: sha,
        browser: browser.to_string(),
        kind: kindlbl,
        categories,
        notes,
    })
}

/// Bases SQLite sur lesquelles tenter le carving des enregistrements supprimes.
fn carve_target(kind: &str) -> bool {
    matches!(
        kind,
        "chromium_history"
            | "chromium_cookies"
            | "firefox_places"
            | "firefox_cookies"
            | "safari_history"
    )
}

/// Compte Windows propriétaire d'un fichier de profil, d'après son chemin.
/// Dans une extraction d'image (`navforensics_e01_*`, `navforensics_src_*`), le
/// `C:\Users` du dossier temporaire est celui de l'enquêteur : seul compte ce qui
/// suit l'extraction (`<compte>/…`, `VSS…/<compte>/…` ou `…/Users/<compte>/…`).
pub fn user_of(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|s| !s.is_empty()).collect();
    let is_users = |s: &&str| s.eq_ignore_ascii_case("users") || s.eq_ignore_ascii_case("documents and settings");
    let start = parts.iter().rposition(|s| s.starts_with("navforensics_e01_") || s.starts_with("navforensics_src_"));
    let tail = &parts[start.map_or(0, |i| i + 1)..];
    let i = match tail.iter().rposition(is_users) {
        Some(u) => u + 1,
        None if start.is_some() => usize::from(tail.first().is_some_and(|s| s.starts_with("VSS"))),
        None => return None,
    };
    // Le compte est un dossier (pas le fichier lui-même), hors arborescences sans compte.
    let user = tail.get(i).filter(|_| i + 1 < tail.len())?;
    (!["android", "fat", "p2p", "ad1"].contains(&user.to_ascii_lowercase().as_str())).then(|| user.to_string())
}

pub fn scan_folder(folder: &str) -> Vec<String> {
    scan_folder_noting(folder).0
}

/// Comme `scan_folder`, avec les dossiers qui n'ont pas pu être parcourus (« chemin : cause »).
pub fn scan_folder_noting(folder: &str) -> (Vec<String>, Vec<String>) {
    let mut found = Vec::new();
    let mut denied = Vec::new();
    if winact::detect(Path::new(folder)).is_some() {
        found.push(folder.to_string());
    }
    let mut stack = vec![std::path::PathBuf::from(folder)];
    while let Some(d) = stack.pop() {
        let mut deny = |e: std::io::Error| denied.push(format!("{} : dossier non parcouru en entier ({e})", d.display()));
        let entries = match std::fs::read_dir(&d) {
            Ok(entries) => entries,
            Err(e) => {
                deny(e);
                continue;
            }
        };
        {
            for entry in entries {
                if cancel::requested() {
                    return (found, denied);
                }
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) => {
                        deny(e);
                        continue;
                    }
                };
                let p = entry.path();
                // Jonctions et liens ignorés : sur une image montée, « Application Data »
                // pointerait vers le disque du poste d'analyse (file_type() ne les suit pas).
                let Ok(ft) = entry.file_type() else { continue };
                if ft.is_symlink() {
                    continue;
                }
                if ft.is_dir() {
                    // Recent, Prefetch, Jump Lists : le dossier entier est une source.
                    if winact::detect(&p).is_some() {
                        found.push(p.to_string_lossy().to_string());
                    }
                    stack.push(p);
                } else if detect(&p).is_some() {
                    found.push(p.to_string_lossy().to_string());
                }
            }
        }
    }
    (found, denied)
}

#[cfg(test)]
mod browser_tests {
    use super::{refine_browser, CHROMIUM};
    #[test]
    fn compte_utilisateur_du_chemin() {
        use super::user_of;
        // Poste ou dossier : segment après Users / Documents and Settings.
        assert_eq!(user_of(r"C:\Users\alice\AppData\Local\Google\Chrome\User Data\Default\History").as_deref(), Some("alice"));
        assert_eq!(user_of("E:/Documents and Settings/bob/Local Settings/History/index.dat").as_deref(), Some("bob"));
        // Extraction d'image : le C:/Users du dossier temporaire ne compte pas.
        let tmp = "C:/Users/enqueteur/AppData/Local/Temp";
        assert_eq!(user_of(&format!("{tmp}/navforensics_e01_17/alice/Chrome/Default/History")).as_deref(), Some("alice"));
        assert_eq!(user_of(&format!("{tmp}/navforensics_src_17_0/VSS1_2026-01-02_10h00/bob/Firefox/x.default/places.sqlite")).as_deref(), Some("bob"));
        assert_eq!(user_of(&format!("{tmp}/navforensics_e01_17/ad1/C_/Users/carol/AppData/Roaming/Session/sql/db.sqlite")).as_deref(), Some("carol"));
        // Pas de compte : Android, FAT, fichier posé à la racine de l'extraction.
        assert_eq!(user_of(&format!("{tmp}/navforensics_e01_17/android/com.android.chrome/History")), None);
        assert_eq!(user_of(&format!("{tmp}/navforensics_e01_17/fat/Default/History")), None);
        assert_eq!(user_of(&format!("{tmp}/navforensics_e01_17/rapport.zone.txt")), None);
        assert_eq!(user_of("D:/export/History"), None);
    }
    #[test]
    fn refine_real_browser() {
        assert_eq!(refine_browser(CHROMIUM, "C:/Users/x/AppData/Local/Google/Chrome/User Data/Default/History"), "Google Chrome");
        assert_eq!(refine_browser(CHROMIUM, "C:\\Users\\x\\AppData\\Local\\Microsoft\\Edge\\User Data\\Default\\History"), "Microsoft Edge");
        assert_eq!(refine_browser(CHROMIUM, "/x/BraveSoftware/Brave-Browser/User Data/Default/History"), "Brave");
        assert_eq!(refine_browser("Firefox", "C:/Users/x/AppData/Roaming/librewolf/Profiles/a.default/places.sqlite"), "LibreWolf");
        assert_eq!(refine_browser("Firefox", "D:/Mullvad Browser/Browser/MullvadBrowser/Data/Browser/profile.default/places.sqlite"), "Mullvad Browser");
        assert!(super::is_firefox_family("Waterfox"));
        assert_eq!(refine_browser(CHROMIUM, "D:/dump/Vivaldi/User Data/Default/History"), "Vivaldi");
        // mobiles + éditeurs supplémentaires reconnus par signature de chemin
        assert_eq!(refine_browser(CHROMIUM, "/ffs/data/data/com.sec.android.app.sbrowser/app_sbrowser/Default/History"), "Samsung Internet");
        assert_eq!(refine_browser(CHROMIUM, "/ffs/data/data/com.android.chrome/app_chrome/Default/History"), "Google Chrome");
        assert_eq!(refine_browser(CHROMIUM, "/ffs/data/data/com.microsoft.emmx/app_chrome/Default/History"), "Microsoft Edge");
        assert_eq!(refine_browser(CHROMIUM, "/ffs/data/data/com.UCMobile.intl/History".to_ascii_lowercase().as_str()), "UC Browser");
        assert_eq!(refine_browser(CHROMIUM, "/Containers/Data/Application/ABC/Library/Application Support/company.thebrowser.arc/History"), "Arc");
        assert_eq!(refine_browser(CHROMIUM, "C:/Users/x/AppData/Local/Yandex/YandexBrowser/User Data/Default/History"), "Yandex");
        assert_eq!(refine_browser(CHROMIUM, "%APPDATA%/Opera Software/Opera GX Stable/History"), "Opera GX");
        assert_eq!(refine_browser(CHROMIUM, "E:/extraction/History"), CHROMIUM); // inconnu -> generique
        assert_eq!(refine_browser("Firefox", "/x/places.sqlite"), "Firefox");
        assert_eq!(refine_browser("Firefox", r"C:\Users\x\Desktop\Tor Browser\Browser\TorBrowser\Data\Browser\profile.default\places.sqlite"), "Tor Browser");
        assert_eq!(refine_browser("Firefox", "/home/x/tor-browser/Browser/TorBrowser/Data/Browser/profile.default/places.sqlite"), "Tor Browser");
        assert_eq!(refine_browser("Firefox", "/Users/x/Library/Application Support/TorBrowser-Data/Browser/abc.default/places.sqlite"), "Tor Browser");
        assert_eq!(refine_browser("Firefox", "C:/Users/x/AppData/Roaming/Mozilla/Firefox/Profiles/a.default/places.sqlite"), "Firefox");
        assert_eq!(refine_browser(CHROMIUM, "D:/Tor Browser/History"), CHROMIUM);
    }
}
