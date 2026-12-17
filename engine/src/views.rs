//! Vues transversales : timeline unifiee, regroupement par domaine, recherche
//! globale, et carving d'un dossier de cache.

use crate::model::{Artifact, Category, Cell, Row};
use regex::Regex;
use std::collections::BTreeSet;
use std::path::Path;

pub const TIMELINE_COLUMNS: &[&str] =
    &["Date", "Type", "Navigateur", "Scelle", "Detail", "Source"];
pub const DOMAIN_COLUMNS: &[&str] =
    &["Domaine", "Evenements", "Visites", "Telechargements", "Premier", "Dernier"];
pub const SEARCH_COLUMNS: &[&str] =
    &["Scelle", "Navigateur", "Categorie", "Colonne", "Valeur"];
pub const SEARCH_TERMS_COLUMNS: &[&str] =
    &["Navigateur", "Moteur", "Terme recherche", "Date", "URL"];
pub const STATS_COLUMNS: &[&str] = &["Rubrique", "Detail", "Valeur"];
pub const GA_COLUMNS: &[&str] =
    &["Navigateur", "Hote", "Cookie", "Role", "Horodatage", "Valeur brute"];
pub const ONLINE_COLUMNS: &[&str] =
    &["Type", "Service", "Navigateur", "Compte / detail", "URL", "Date"];
pub const SEARCH_KW_COLUMNS: &[&str] =
    &["Mot-cle", "Liste", "Navigateur", "Categorie", "Colonne", "Valeur"];
pub const IDENTITY_COLUMNS: &[&str] = &["Type", "Valeur", "Champ", "Navigateur", "Source"];
pub const DOWNLOADS_COLUMNS: &[&str] = &["Navigateur", "Date", "Fichier", "URL", "Taille (o)", "Danger / etat"];
pub const GEO_COLUMNS: &[&str] =
    &["Type", "Valeur", "Navigateur", "Latitude", "Longitude", "Carte (OSM)", "URL", "Date"];
pub const VPN_COLUMNS: &[&str] = &["Service", "Navigateur", "URL", "Date"];
pub const RECOVERED_COLUMNS: &[&str] =
    &["Navigateur", "Zone", "URL", "Titre", "Horodatage"];
pub const HISTO_COLUMNS: &[&str] = &["Categorie", "Creneau", "Evenements", "Repartition"];
pub const TAG_COLUMNS: &[&str] = &[
    "Marqueur", "Navigateur", "Source (chemin)", "Date fichier", "Taille", "Element", "Note",
    "Marque le",
];

pub const TIMELINE_CORE: &[&str] = &[
    "Visite",
    "Telechargement",
    "Recherche",
    "Saisie omnibox",
    "Marque-page",
    "Identifiant",
    "Activite Tor",
    "Effacement",
    "Notification",
];
pub const TIMELINE_NOISY: &[&str] = &["Cookie", "Autofill", "Formulaire"];

// (categorie, type d'evenement, colonne horodatage ou "" = auto, colonnes detail)
fn timeline_cfg(cat: &str) -> Option<(&'static str, &'static str, Vec<&'static str>)> {
    match cat {
        "Visites" => Some(("Visite", "Date visite", vec!["URL", "Titre"])),
        "Activite Tor (state)" => Some(("Activite Tor", "Date", vec!["Element", "Valeur"])),
        crate::traces::CLEAR_CATEGORY => Some(("Effacement", "Date", vec!["Signification", "Reglage"])),
        crate::winact::NOTIF_CATEGORY | crate::profile_extra::WEB_NOTIF_CATEGORY => Some(("Notification", "Date", vec!["Application", "Origine", "Texte"])),
        "Historique (IE/Edge Legacy)" => {
            Some(("Visite", "Derniere visite", vec!["URL", "Fichier"]))
        }
        "Telechargements" => Some((
            "Telechargement",
            "",
            vec!["Fichier cible", "Fichier / URI", "Fichier", "URL onglet", "Page source", "URL"],
        )),
        "Termes de recherche" => Some(("Recherche", "Derniere visite", vec!["Terme recherche", "URL"])),
        "Saisies omnibox (raccourcis)" => {
            Some(("Saisie omnibox", "Dernier acces", vec!["Texte saisi", "URL"]))
        }
        "Marque-pages" => Some(("Marque-page", "", vec!["Nom", "Titre", "URL"])),
        "Cookies" => Some(("Cookie", "Creation", vec!["Hote", "Nom"])),
        "Saisie auto (Autofill)" => {
            Some(("Autofill", "Derniere utilisation", vec!["Champ", "Valeur"]))
        }
        "Historique de formulaires" => {
            Some(("Formulaire", "Derniere utilisation", vec!["Champ", "Valeur"]))
        }
        "Identifiants (metadonnees, sans mot de passe)" => Some((
            "Identifiant",
            "Derniere utilisation",
            vec!["Hote", "URL origine", "Nom utilisateur"],
        )),
        _ => None,
    }
}

fn first_time_col(cat: &Category) -> Option<String> {
    for c in &cat.columns {
        for r in cat.rows.iter().take(200) {
            if matches!(r.get(c), Some(Cell::Time(_))) {
                return Some(c.clone());
            }
        }
    }
    None
}

fn event_detail(cols: &[&str], row: &Row) -> String {
    let mut parts: Vec<String> = Vec::new();
    for c in cols {
        if let Some(cell) = row.get(c) {
            let s = cell.as_search();
            if !s.is_empty() && s != "0" && !parts.contains(&s) {
                parts.push(s);
            }
        }
    }
    parts.join("  \u{2014}  ")
}

pub fn build_timeline(arts: &[Artifact], include: &BTreeSet<String>) -> Vec<Row> {
    let mut events: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            let cfg = match timeline_cfg(&cat.name) {
                Some(c) => c,
                None => continue,
            };
            let (etype, tcol, detail_cols) = cfg;
            if !include.contains(etype) {
                continue;
            }
            let tcol: String = if !tcol.is_empty() && cat.columns.iter().any(|c| c == tcol) {
                tcol.to_string()
            } else {
                match first_time_col(cat) {
                    Some(c) => c,
                    None => continue,
                }
            };
            for r in &cat.rows {
                if let Some(Cell::Time(ms)) = r.get(&tcol) {
                    let mut rr = Row::new();
                    rr.set("Date", Cell::Time(*ms));
                    rr.set("Type", Cell::text(etype));
                    rr.set("Navigateur", Cell::text(art.browser.clone()));
                    rr.set("_chemin", Cell::text(art.path.clone()));
                    rr.set("Scelle", Cell::text(art.evidence.clone()));
                    rr.set("Detail", Cell::text(event_detail(&detail_cols, r)));
                    rr.set("Source", Cell::text(cat.name.clone()));
                    events.push(rr);
                }
            }
        }
    }
    events.sort_by_key(|r| r.get("Date").and_then(|c| c.time_ms()).unwrap_or(i64::MAX));
    events
}

pub(crate) fn host_of(url: &str) -> String {
    let s = url.trim();
    let after = s.split("://").nth(1).unwrap_or(s);
    let host = after.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or(host);
    host.split(':').next().unwrap_or(host).to_lowercase()
}

pub fn build_domain_summary(arts: &[Artifact], include: &BTreeSet<String>) -> Vec<Row> {
    let re = Regex::new(r"https?://[^\s\x{2014}]+").unwrap();
    let events = build_timeline(arts, include);
    use std::collections::HashMap;
    struct Agg {
        events: i64,
        visites: i64,
        dl: i64,
        first: i64,
        last: i64,
    }
    let mut map: HashMap<String, Agg> = HashMap::new();
    for e in &events {
        let detail = e.get("Detail").map(|c| c.as_search()).unwrap_or_default();
        let url = re.find(&detail).map(|m| m.as_str().to_string()).unwrap_or_default();
        let host = host_of(&url);
        if host.is_empty() {
            continue;
        }
        let ms = e.get("Date").and_then(|c| c.time_ms()).unwrap_or(0);
        let etype = e.get("Type").map(|c| c.as_search()).unwrap_or_default();
        let a = map.entry(host).or_insert(Agg {
            events: 0,
            visites: 0,
            dl: 0,
            first: i64::MAX,
            last: i64::MIN,
        });
        a.events += 1;
        if etype == "Visite" {
            a.visites += 1;
        } else if etype == "Telechargement" {
            a.dl += 1;
        }
        if ms < a.first {
            a.first = ms;
        }
        if ms > a.last {
            a.last = ms;
        }
    }
    let mut rows: Vec<Row> = map
        .into_iter()
        .map(|(host, a)| {
            let mut rr = Row::new();
            rr.set("Domaine", Cell::text(host));
            rr.set("Evenements", Cell::Int(a.events));
            rr.set("Visites", Cell::Int(a.visites));
            rr.set("Telechargements", Cell::Int(a.dl));
            rr.set("Premier", Cell::Time(a.first));
            rr.set("Dernier", Cell::Time(a.last));
            rr
        })
        .collect();
    rows.sort_by_key(|r| -r.get("Evenements").and_then(|c| match c {
        Cell::Int(n) => Some(*n),
        _ => None,
    }).unwrap_or(0));
    rows
}

/// Page ou site (URL, sinon hôte) dont parle une ligne d'artefact.
pub fn row_site(r: &Row) -> String {
    ["URL", "URL source", "URL onglet", "Hote", "Origine", "Site"]
        .iter()
        .find_map(|c| r.get(c).map(|c| c.as_search()).filter(|s| !s.is_empty()))
        .unwrap_or_default()
}

/// Dernière visite (ms Unix) de `site` dans l'historique du profil auquel appartient le fichier
/// `path`. `true` : cette page précise ; `false` : une autre page du même domaine.
pub fn last_visit(arts: &[Artifact], path: &str, site: &str) -> Option<(i64, bool)> {
    let browser = &arts.iter().find(|a| a.path == path)?.browser;
    let host = host_of(site).trim_start_matches('.').to_string();
    if host.is_empty() {
        return None;
    }
    let sub = format!(".{host}");
    let (mut page, mut domain) = (None, None);
    for art in arts.iter().filter(|a| &a.browser == browser) {
        // Même profil : le dossier de l'historique contient le fichier (Cookies, Network/…).
        let dir = std::path::Path::new(&art.path).parent().filter(|d| !d.as_os_str().is_empty());
        if art.path != path && !dir.is_some_and(|d| std::path::Path::new(path).starts_with(d)) {
            continue;
        }
        for r in art.categories.iter().flat_map(|c| &c.rows) {
            let Some(ms) = r.get("Derniere visite").or_else(|| r.get("Date visite")).and_then(|c| c.time_ms()) else { continue };
            let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
            if url == site {
                page = page.max(Some(ms));
            }
            let h = host_of(&url);
            if h == host || h.ends_with(&sub) {
                domain = domain.max(Some(ms));
            }
        }
    }
    page.map(|ms| (ms, true)).or(domain.map(|ms| (ms, false)))
}

/// Position de la ligne d'origine (colonnes cachées) : « Aller à l'emplacement » de l'interface.
fn set_origin(rr: &mut Row, ai: usize, ci: usize, ri: usize) {
    for (k, v) in [("_ai", ai), ("_ci", ci), ("_ri", ri)] {
        rr.set(k, Cell::Int(v as i64));
    }
}

pub fn search_all(arts: &[Artifact], term: &str) -> Vec<Row> {
    let tl = term.trim().to_lowercase();
    let mut out = Vec::new();
    if tl.is_empty() {
        return out;
    }
    for (ai, art) in arts.iter().enumerate() {
        for (ci, cat) in art.categories.iter().enumerate() {
            for (ri, r) in cat.rows.iter().enumerate() {
                for c in &cat.columns {
                    let s = r.get(c).map(|c| c.as_search()).unwrap_or_default();
                    if s.to_lowercase().contains(&tl) {
                        let mut rr = Row::new();
                        set_origin(&mut rr, ai, ci, ri);
                        rr.set("Scelle", Cell::text(art.evidence.clone()));
                        rr.set("Navigateur", Cell::text(art.browser.clone()));
                        rr.set("_chemin", Cell::text(art.path.clone()));
                        rr.set("Categorie", Cell::text(cat.name.clone()));
                        rr.set("Colonne", Cell::text(c.clone()));
                        rr.set("Valeur", Cell::text(s));
                        out.push(rr);
                        break;
                    }
                }
            }
        }
    }
    out
}

// --- Extraction des termes de recherche (decodage des requetes dans les URLs) ---

fn hexval(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode le pourcentage-encodage d'une valeur de requete (%XX et '+').
pub(crate) fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'+' {
            out.push(b' ');
            i += 1;
        } else if c == b'%' && i + 2 < b.len() {
            match (hexval(b[i + 1]), hexval(b[i + 2])) {
                (Some(h), Some(l)) => {
                    out.push((h << 4) | l);
                    i += 3;
                }
                _ => {
                    out.push(c);
                    i += 1;
                }
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Reconnait un moteur de recherche d'apres l'hote et renvoie (nom, parametres a tester).
fn search_engine(host: &str) -> Option<(&'static str, &'static [&'static str])> {
    let h = host;
    if h.contains("google.") {
        Some(("Google", &["q"]))
    } else if h.contains("bing.com") {
        Some(("Bing", &["q"]))
    } else if h.contains("search.yahoo") {
        Some(("Yahoo", &["p"]))
    } else if h.contains("duckduckgo.com") {
        Some(("DuckDuckGo", &["q"]))
    } else if h.contains("qwant.com") {
        Some(("Qwant", &["q"]))
    } else if h.contains("ecosia.org") {
        Some(("Ecosia", &["q"]))
    } else if h.contains("startpage.com") {
        Some(("Startpage", &["query", "q"]))
    } else if h.contains("search.brave.com") {
        Some(("Brave", &["q"]))
    } else if h.contains("yandex.") {
        Some(("Yandex", &["text"]))
    } else if h.contains("baidu.com") {
        Some(("Baidu", &["wd", "word"]))
    } else if h.contains("youtube.com") {
        Some(("YouTube", &["search_query"]))
    } else {
        None
    }
}

fn query_param(url: &str, keys: &[&str]) -> Option<String> {
    let q = url.split('?').nth(1)?;
    let q = q.split('#').next().unwrap_or(q);
    for pair in q.split('&') {
        let mut it = pair.splitn(2, '=');
        let k = it.next().unwrap_or("");
        let v = it.next().unwrap_or("");
        if keys.contains(&k) {
            let dec = url_decode(v);
            let dec = dec.trim();
            if !dec.is_empty() {
                return Some(dec.to_string());
            }
        }
    }
    None
}

pub(crate) fn row_first_time(r: &Row, columns: &[String]) -> Option<i64> {
    for c in columns {
        if let Some(Cell::Time(ms)) = r.get(c) {
            return Some(*ms);
        }
    }
    None
}

/// Extrait les termes de recherche saisis par l'utilisateur, en decodant les
/// requetes contenues dans les URLs d'historique (facon NetAnalysis).
pub fn build_search_terms(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashSet;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if !cat.columns.iter().any(|c| c == "URL") {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                let host = host_of(&url);
                let (engine, keys) = match search_engine(&host) {
                    Some(e) => e,
                    None => continue,
                };
                let term = match query_param(&url, keys) {
                    Some(t) => t,
                    None => continue,
                };
                let date = row_first_time(r, &cat.columns);
                let key = format!("{}|{}|{}|{}", art.browser, engine, term.to_lowercase(), date.unwrap_or(0));
                if !seen.insert(key) {
                    continue;
                }
                let mut rr = Row::new();
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Moteur", Cell::text(engine));
                rr.set("Terme recherche", Cell::text(term));
                rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                rr.set("URL", Cell::text(url));
                out.push(rr);
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms()).unwrap_or(i64::MIN)));
    out
}

// --- Synthese statistique (facon tableau de bord NetAnalysis) ---------------

fn all_event_types() -> BTreeSet<String> {
    TIMELINE_CORE
        .iter()
        .chain(TIMELINE_NOISY.iter())
        .map(|s| s.to_string())
        .collect()
}

fn stat_row(rub: &str, detail: &str, value: Cell) -> Row {
    let mut rr = Row::new();
    rr.set("Rubrique", Cell::text(rub));
    rr.set("Detail", Cell::text(detail));
    rr.set("Valeur", value);
    rr
}

/// Produit une synthese chiffree de l'activite (periode, volumes, navigateurs,
/// liens signales, recherches, domaines les plus actifs).
pub fn build_stats(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::BTreeMap;
    let mut out: Vec<Row> = Vec::new();

    // Période : toutes les colonnes datées sauf les expirations (cookies jusqu'en 2395),
    // et hors dates impossibles (valeurs quasi nulles lues comme 1970, futur lointain).
    const MIN_PLAUSIBLE_MS: i64 = 788_918_400_000; // 1995-01-01 UTC
    let max_plausible_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(i64::MAX, |d| d.as_millis() as i64 + 86_400_000);
    let mut min_ms = i64::MAX;
    let mut max_ms = i64::MIN;
    let mut total_rows: i64 = 0;
    let mut per_browser: BTreeMap<String, i64> = BTreeMap::new();
    for art in arts {
        for cat in &art.categories {
            total_rows += cat.rows.len() as i64;
            *per_browser.entry(art.browser.clone()).or_insert(0) += cat.rows.len() as i64;
            for c in cat.columns.iter().filter(|c| !c.to_lowercase().starts_with("expir")) {
                for r in &cat.rows {
                    if let Some(Cell::Time(ms)) = r.get(c) {
                        if (MIN_PLAUSIBLE_MS..=max_plausible_ms).contains(ms) {
                            min_ms = min_ms.min(*ms);
                            max_ms = max_ms.max(*ms);
                        }
                    }
                }
            }
        }
    }
    if min_ms != i64::MAX {
        out.push(stat_row("Periode", "Premiere activite datee", Cell::Time(min_ms)));
        out.push(stat_row("Periode", "Derniere activite datee", Cell::Time(max_ms)));
    }
    out.push(stat_row("Volume", "Entrees totales (toutes categories)", Cell::Int(total_rows)));
    let tl = build_timeline(arts, &all_event_types());
    out.push(stat_row("Volume", "Evenements dates (timeline)", Cell::Int(tl.len() as i64)));

    for (b, n) in &per_browser {
        out.push(stat_row("Par navigateur", b, Cell::Int(*n)));
    }

    // liens signales par type
    let flagged = crate::taxonomy::build_flagged(arts, None);
    let mut tor = 0i64;
    let mut adulte = 0i64;
    let mut suspect = 0i64;
    for r in &flagged {
        match r.get("Signalement").map(|c| c.as_search()).unwrap_or_default().as_str() {
            "Tor (.onion)" => tor += 1,
            "Adulte" => adulte += 1,
            "Suspect" => suspect += 1,
            _ => {}
        }
    }
    out.push(stat_row("Liens signales", "Total", Cell::Int(flagged.len() as i64)));
    out.push(stat_row("Liens signales", "Tor (.onion)", Cell::Int(tor)));
    out.push(stat_row("Liens signales", "Adulte", Cell::Int(adulte)));
    out.push(stat_row("Liens signales", "Suspect", Cell::Int(suspect)));

    // recherches
    let terms = build_search_terms(arts);
    out.push(stat_row("Recherches", "Termes de recherche extraits", Cell::Int(terms.len() as i64)));

    // domaines
    let doms = build_domain_summary(arts, &all_event_types());
    out.push(stat_row("Domaines", "Domaines distincts", Cell::Int(doms.len() as i64)));
    for (i, d) in doms.iter().take(10).enumerate() {
        let host = d.get("Domaine").map(|c| c.as_search()).unwrap_or_default();
        let ev = d.get("Evenements").cloned().unwrap_or(Cell::Null);
        out.push(stat_row("Domaines", &format!("Top {:02} : {}", i + 1, host), ev));
    }

    out
}

// --- Décodage des cookies Google Analytics (horodatages) -------------------

fn unix_s_to_ms(s: i64) -> Option<i64> {
    // plage plausible : 1995-01-01 .. 2100-01-01 (secondes Unix)
    if (788_918_400..=4_102_444_800).contains(&s) {
        Some(s * 1000)
    } else {
        None
    }
}

fn ga_push(out: &mut Vec<Row>, browser: &str, host: &str, cookie: &str, role: &str, ts_s: i64, raw: &str) {
    if let Some(ms) = unix_s_to_ms(ts_s) {
        let mut rr = Row::new();
        rr.set("Navigateur", Cell::text(browser.to_string()));
        rr.set("Hote", Cell::text(host.to_string()));
        rr.set("Cookie", Cell::text(cookie.to_string()));
        rr.set("Role", Cell::text(role.to_string()));
        rr.set("Horodatage", Cell::Time(ms));
        rr.set("Valeur brute", Cell::text(raw.to_string()));
        out.push(rr);
    }
}

/// Décode les horodatages contenus dans les cookies Google Analytics
/// (__utma, __utmz, _ga). Les valeurs de cookies Chromium étant chiffrées, ce
/// décodage s'applique surtout aux cookies Firefox (valeurs en clair).
pub fn build_ga_cookies(arts: &[Artifact]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            let has = |n: &str| cat.columns.iter().any(|c| c == n);
            if !(has("Nom") && has("Valeur")) {
                continue;
            }
            for r in &cat.rows {
                let name = r.get("Nom").map(|c| c.as_search()).unwrap_or_default();
                let value = r.get("Valeur").map(|c| c.as_search()).unwrap_or_default();
                let host = r.get("Hote").map(|c| c.as_search()).unwrap_or_default();
                if value.is_empty() {
                    continue;
                }
                let parts: Vec<&str> = value.split('.').collect();
                match name.as_str() {
                    "__utma" if parts.len() >= 6 => {
                        let p = |i: usize| parts[i].parse::<i64>().unwrap_or(0);
                        ga_push(&mut out, &art.browser, &host, "__utma", "1ere visite", p(2), &value);
                        ga_push(&mut out, &art.browser, &host, "__utma", "Visite precedente", p(3), &value);
                        ga_push(&mut out, &art.browser, &host, "__utma", "Derniere visite", p(4), &value);
                    }
                    "__utmz" if parts.len() >= 2 => {
                        let ts = parts[1].parse::<i64>().unwrap_or(0);
                        ga_push(&mut out, &art.browser, &host, "__utmz", "Campagne / referent", ts, &value);
                    }
                    "__utmb" if parts.len() >= 4 => {
                        let ts = parts[3].parse::<i64>().unwrap_or(0);
                        ga_push(&mut out, &art.browser, &host, "__utmb", "Debut de session", ts, &value);
                    }
                    "_ga" if parts.len() >= 4 => {
                        // GA1.2.<clientId>.<premiereVisiteUnix> : dernier champ = horodatage
                        let ts = parts[parts.len() - 1].parse::<i64>().unwrap_or(0);
                        ga_push(&mut out, &art.browser, &host, "_ga", "1ere visite (GA4)", ts, &value);
                    }
                    _ => {}
                }
            }
        }
    }
    out.sort_by_key(|r| r.get("Horodatage").and_then(|c| c.time_ms()).unwrap_or(i64::MAX));
    out
}

// --- Détection des services en ligne (cloud, webmail, réseaux sociaux) ------

// (fragment d'hote, type, nom lisible)
const ONLINE_SERVICES: &[(&str, &str, &str)] = &[
    // Stockage cloud
    ("dropbox.com", "Stockage cloud", "Dropbox"),
    ("drive.google.com", "Stockage cloud", "Google Drive"),
    ("docs.google.com", "Stockage cloud", "Google Docs"),
    ("onedrive.live.com", "Stockage cloud", "OneDrive"),
    ("1drv.ms", "Stockage cloud", "OneDrive"),
    ("icloud.com", "Stockage cloud", "iCloud"),
    ("mega.nz", "Stockage cloud", "MEGA"),
    ("mega.io", "Stockage cloud", "MEGA"),
    ("box.com", "Stockage cloud", "Box"),
    ("pcloud.com", "Stockage cloud", "pCloud"),
    ("wetransfer.com", "Stockage cloud", "WeTransfer"),
    ("mediafire.com", "Stockage cloud", "MediaFire"),
    ("sync.com", "Stockage cloud", "Sync.com"),
    ("tresorit.com", "Stockage cloud", "Tresorit"),
    ("smash.com", "Stockage cloud", "Smash"),
    ("grosfichiers.com", "Stockage cloud", "Grosfichiers"),
    ("swisstransfer.com", "Stockage cloud", "SwissTransfer"),
    // Webmail
    ("mail.google.com", "Webmail", "Gmail"),
    ("outlook.live.com", "Webmail", "Outlook.com"),
    ("outlook.office.com", "Webmail", "Outlook (O365)"),
    ("outlook.office365.com", "Webmail", "Outlook (O365)"),
    ("mail.yahoo.com", "Webmail", "Yahoo Mail"),
    ("mail.proton.me", "Webmail", "Proton Mail"),
    ("protonmail.com", "Webmail", "Proton Mail"),
    ("mail.gmx.", "Webmail", "GMX"),
    ("mail.com", "Webmail", "Mail.com"),
    ("webmail.laposte.net", "Webmail", "Laposte.net"),
    ("laposte.net", "Webmail", "Laposte.net"),
    ("webmail.orange.fr", "Webmail", "Orange Mail"),
    ("mail.sfr.fr", "Webmail", "SFR Mail"),
    ("webmail.free.fr", "Webmail", "Free Webmail"),
    ("zimbra", "Webmail", "Zimbra"),
    ("roundcube", "Webmail", "Roundcube"),
    ("mail.yandex.", "Webmail", "Yandex Mail"),
    ("mail.zoho.", "Webmail", "Zoho Mail"),
    ("tuta.com", "Webmail", "Tuta (Tutanota)"),
    ("tutanota.com", "Webmail", "Tuta (Tutanota)"),
    // Réseaux sociaux / messageries
    ("facebook.com", "Reseau social", "Facebook"),
    ("instagram.com", "Reseau social", "Instagram"),
    ("twitter.com", "Reseau social", "X (Twitter)"),
    ("x.com", "Reseau social", "X (Twitter)"),
    ("tiktok.com", "Reseau social", "TikTok"),
    ("snapchat.com", "Reseau social", "Snapchat"),
    ("linkedin.com", "Reseau social", "LinkedIn"),
    ("web.telegram.org", "Messagerie", "Telegram Web"),
    ("web.whatsapp.com", "Messagerie", "WhatsApp Web"),
    ("discord.com", "Messagerie", "Discord"),
    ("reddit.com", "Reseau social", "Reddit"),
];

fn online_match(host: &str) -> Option<(&'static str, &'static str)> {
    for (frag, kind, name) in ONLINE_SERVICES {
        if host.contains(frag) {
            return Some((kind, name));
        }
    }
    None
}

/// Repère les services en ligne consultés (stockage cloud, webmail, réseaux
/// sociaux, messageries) à partir des URLs d'historique.
pub fn build_online_services(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashSet;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if !cat.columns.iter().any(|c| c == "URL") {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                let host = host_of(&url);
                let (kind, name) = match online_match(&host) {
                    Some(v) => v,
                    None => continue,
                };
                if !seen.insert(format!("{}|{}|{}", art.browser, name, url)) {
                    continue;
                }
                let detail = r.get("Titre").map(|c| c.as_search()).unwrap_or_default();
                let date = row_first_time(r, &cat.columns);
                let mut rr = Row::new();
                rr.set("Type", Cell::text(kind));
                rr.set("Service", Cell::text(name));
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Compte / detail", Cell::text(detail));
                rr.set("URL", Cell::text(url));
                rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                out.push(rr);
            }
        }
    }
    out.sort_by(|a, b| {
        let ka = a.get("Type").map(|c| c.as_search()).unwrap_or_default();
        let kb = b.get("Type").map(|c| c.as_search()).unwrap_or_default();
        ka.cmp(&kb)
    });
    out
}

// --- Top des domaines visités (tous navigateurs) ---------------------------

pub const TOP_DOMAIN_COLUMNS: &[&str] = &[
    "Rang", "Domaine", "Visites", "Navigateurs", "Detail par navigateur", "Premiere visite",
    "Derniere visite",
];

/// Domaines classés par nombre de visites, cumulées sur tous les navigateurs.
pub fn build_top_domains(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::{BTreeMap, HashMap};
    // domaine -> (navigateur -> visites, première, dernière)
    let mut map: HashMap<String, (BTreeMap<String, i64>, i64, i64)> = HashMap::new();
    for art in arts {
        for cat in &art.categories {
            let Some((etype, tcol, _)) = timeline_cfg(&cat.name) else { continue };
            if etype != "Visite" {
                continue;
            }
            for r in &cat.rows {
                let host = host_of(&r.get("URL").map(|c| c.as_search()).unwrap_or_default());
                if host.is_empty() {
                    continue;
                }
                let ms = r.get(tcol).and_then(|c| c.time_ms());
                let e = map.entry(host).or_insert((BTreeMap::new(), i64::MAX, i64::MIN));
                *e.0.entry(browser_label(art)).or_insert(0) += 1;
                if let Some(ms) = ms {
                    e.1 = e.1.min(ms);
                    e.2 = e.2.max(ms);
                }
            }
        }
    }
    type Top = (String, i64, BTreeMap<String, i64>, i64, i64);
    let mut v: Vec<Top> = map
        .into_iter()
        .map(|(h, (b, f, l))| (h, b.values().sum(), b, f, l))
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.into_iter()
        .enumerate()
        .map(|(i, (host, total, by, first, last))| {
            let mut r = Row::new();
            r.set("Rang", Cell::Int(i as i64 + 1));
            r.set("Domaine", Cell::text(host));
            r.set("Visites", Cell::Int(total));
            r.set("Navigateurs", Cell::Int(by.len() as i64));
            let detail: Vec<String> = by.iter().map(|(b, n)| format!("{b} : {n}")).collect();
            r.set("Detail par navigateur", Cell::text(detail.join(" · ")));
            r.set("Premiere visite", if first == i64::MAX { Cell::Null } else { Cell::Time(first) });
            r.set("Derniere visite", if last == i64::MIN { Cell::Null } else { Cell::Time(last) });
            r
        })
        .collect()
}

// --- Derniers onglets ouverts ----------------------------------------------------

pub const OPEN_TABS_COLUMNS: &[&str] = &["Date", "Etat", "Navigateur", "URL", "Titre", "Source"];

/// Onglets des sessions de tous les navigateurs, du plus récent au plus ancien.
/// Une même page vue dans plusieurs sauvegardes de session n'apparaît qu'une fois.
/// Un fichier de session plus ancien que la session courante de son profil :
/// Session_ Chromium non le plus récent du dossier, previous/upgrade Firefox.
fn is_previous_session(art: &Artifact, arts: &[Artifact]) -> bool {
    let p = Path::new(&art.path);
    let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    if name.starts_with("previous.") || name.starts_with("upgrade.jsonlz4") {
        return true;
    }
    name.starts_with("session_")
        && arts.iter().any(|o| {
            let q = Path::new(&o.path);
            q.parent() == p.parent()
                && q.file_name().map(|n| n.to_string_lossy().to_lowercase()).is_some_and(|n| n.starts_with("session_") && n > name)
        })
}

pub fn build_open_tabs(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::BTreeMap;
    // Rang d'état : un onglet vu ouvert dans la session courante l'emporte.
    let rank = |e: &str| match e {
        "Ouvert" => 2,
        "Session precedente" => 1,
        _ => 0,
    };
    let mut map: BTreeMap<(String, String, String), (Option<i64>, String, String)> = BTreeMap::new();
    for art in arts {
        let browser = browser_label(art);
        let previous = is_previous_session(art, arts);
        for cat in art.categories.iter().filter(|c| c.name.starts_with("Onglets ouverts") || c.name.starts_with("Session / onglets")) {
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                let title = r.get("Titre").map(|c| c.as_search()).unwrap_or_default();
                let date = r.get("Date").and_then(|c| c.time_ms());
                let mut etat = r.get("Etat").map(|c| c.as_search()).unwrap_or_default();
                if etat == "Ouvert" && previous {
                    etat = "Session precedente".into();
                }
                let e = map.entry((browser.clone(), url, title)).or_insert((None, art.path.clone(), etat.clone()));
                if date > e.0 {
                    e.0 = date;
                    e.1 = art.path.clone();
                }
                if rank(&etat) > rank(&e.2) {
                    e.2 = etat;
                }
            }
        }
    }
    let mut v: Vec<_> = map.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    v.into_iter()
        .map(|((browser, url, title), (date, src, etat))| {
            let mut r = Row::new();
            r.set("Date", Cell::opt_time(date));
            r.set("Etat", Cell::text(etat));
            r.set("Navigateur", Cell::text(browser));
            r.set("URL", Cell::text(url));
            r.set("Titre", Cell::text(title));
            r.set("Source", Cell::text(src));
            r
        })
        .collect()
}

/// Sous-partie : onglets encore ouverts dans la dernière session de chaque profil.
pub fn build_still_open_tabs(arts: &[Artifact]) -> Vec<Row> {
    build_open_tabs(arts).into_iter().filter(|r| r.get("Etat").map(|c| c.as_search()).as_deref() == Some("Ouvert")).collect()
}

// --- Dark web (.onion / .i2p) --------------------------------------------------

pub const DARKWEB_COLUMNS: &[&str] = &[
    "Adresse", "Reseau", "Navigateur", "Occurrences", "Premiere date", "Derniere date",
    "Exemple (URL / valeur)", "Categories",
];

/// Navigateur affiché : Tor Browser est un Firefox, reconnu à son chemin.
pub const SESSIONS_COLUMNS: &[&str] = &["Debut", "Fin", "Duree (min)", "Visites", "Navigateurs", "Domaines principaux"];
/// Au-delà de cet écart sans visite, une nouvelle session de navigation commence.
const SESSION_GAP_MS: i64 = 30 * 60_000;

/// Sessions de navigation : visites datées de tous les navigateurs, regroupées en plages
/// d'activité continue (coupure après 30 min sans visite), la plus récente d'abord.
pub fn build_sessions(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::{BTreeSet, HashMap};
    let mut ev: Vec<(i64, String, String)> = Vec::new(); // (date, navigateur, domaine)
    for art in arts {
        for cat in &art.categories {
            let Some((etype, tcol, _)) = timeline_cfg(&cat.name) else { continue };
            if etype != "Visite" {
                continue;
            }
            for r in &cat.rows {
                if let Some(ms) = r.get(tcol).and_then(|c| c.time_ms()) {
                    ev.push((ms, browser_label(art), host_of(&r.get("URL").map(|c| c.as_search()).unwrap_or_default())));
                }
            }
        }
    }
    ev.sort_by_key(|e| e.0);
    let mut out = Vec::new();
    let mut i = 0;
    while i < ev.len() {
        let mut j = i + 1;
        while j < ev.len() && ev[j].0 - ev[j - 1].0 <= SESSION_GAP_MS {
            j += 1;
        }
        let s = &ev[i..j];
        let browsers: BTreeSet<&str> = s.iter().map(|e| e.1.as_str()).collect();
        let mut hosts: HashMap<&str, usize> = HashMap::new();
        for e in s.iter().filter(|e| !e.2.is_empty()) {
            *hosts.entry(e.2.as_str()).or_default() += 1;
        }
        let mut top: Vec<(&str, usize)> = hosts.into_iter().collect();
        top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let top: Vec<String> = top.iter().take(5).map(|(h, n)| format!("{h} ({n})")).collect();
        let (start, end) = (s[0].0, s[s.len() - 1].0);
        let mut r = Row::new();
        r.set("Debut", Cell::Time(start));
        r.set("Fin", Cell::Time(end));
        r.set("Duree (min)", Cell::Int((end - start) / 60_000));
        r.set("Visites", Cell::Int(s.len() as i64));
        r.set("Navigateurs", Cell::text(browsers.into_iter().collect::<Vec<_>>().join(", ")));
        r.set("Domaines principaux", Cell::text(top.join(", ")));
        out.push(r);
        i = j;
    }
    out.reverse();
    out
}

pub const VSS_VANISHED_COLUMNS: &[&str] = &["Cliche", "Navigateur", "Categorie", "URL / fichier", "Date", "Base actuelle"];

/// (chemin sans le dossier de cliché, nom du dossier de cliché) : `…/VSS1_<date>/u/…` → (`…/u/…`, `VSS1_<date>`).
fn split_vss(path: &str) -> Option<(String, String)> {
    let p = path.replace('\\', "/");
    let parts: Vec<&str> = p.split('/').collect();
    let i = parts.iter().position(|c| c.len() > 4 && c.starts_with("VSS") && c[3..].starts_with(|ch: char| ch.is_ascii_digit()) && c.contains('_'))?;
    let mut rest = parts.clone();
    let snap = rest.remove(i).to_string();
    Some((rest.join("/"), snap))
}

/// Ce qui figurait dans une base au moment d'un cliché VSS et n'existe plus dans la base
/// actuelle de même chemin : indice d'effacement, borné par la date du cliché.
/// Visites et téléchargements comparés sur (URL, date) ; autres catégories sur l'URL seule
/// (un compteur de visites qui change n'est pas un effacement).
pub fn build_vss_vanished(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::{HashMap, HashSet};
    let current: HashMap<String, &Artifact> = arts
        .iter()
        .filter(|a| split_vss(&a.path).is_none())
        .map(|a| (a.path.replace('\\', "/"), a))
        .collect();
    let key = |cat: &Category, r: &Row| -> Option<(String, String)> {
        let item = r.get("URL").or_else(|| r.get("Fichier")).or_else(|| r.get("Fichier cible")).map(|c| c.as_search()).filter(|s| !s.is_empty())?;
        let dated = matches!(cat.name.as_str(), "Visites" | "Telechargements");
        let t = if dated { row_first_time(r, &cat.columns).map(|t| t.to_string()).unwrap_or_default() } else { String::new() };
        Some((item, t))
    };
    let mut out = Vec::new();
    for snap in arts {
        let Some((base, label)) = split_vss(&snap.path) else { continue };
        let Some(now) = current.get(&base) else { continue };
        for cat in &snap.categories {
            let have: HashSet<(String, String)> = now
                .categories
                .iter()
                .filter(|c| c.name == cat.name)
                .flat_map(|c| c.rows.iter().filter_map(|r| key(c, r)))
                .collect();
            for r in &cat.rows {
                let Some(k) = key(cat, r) else { continue };
                if have.contains(&k) {
                    continue;
                }
                let mut rr = Row::new();
                rr.set("Cliche", Cell::text(label.clone()));
                rr.set("Navigateur", Cell::text(browser_label(snap)));
                rr.set("Categorie", Cell::text(cat.name.clone()));
                rr.set("URL / fichier", Cell::text(k.0));
                rr.set("Date", row_first_time(r, &cat.columns).map(Cell::Time).unwrap_or(Cell::Null));
                rr.set("Base actuelle", Cell::text(now.path.clone()));
                out.push(rr);
            }
        }
    }
    out
}

pub(crate) fn browser_label(art: &Artifact) -> String {
    let p = art.path.to_lowercase().replace(['\\', '/', '_', ' '], "");
    if p.contains("torbrowser") {
        "Tor Browser".to_string()
    } else {
        art.browser.clone()
    }
}

/// Adresses .onion (v2 16 car., v3 56 car.) et .i2p trouvées dans toutes les
/// données, par navigateur, avec première et dernière date associées.
pub fn build_darkweb(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::{BTreeMap, BTreeSet};
    let re = Regex::new(
        r"(?i)\b(?:[a-z0-9-]+\.)*(?:[a-z2-7]{56}|[a-z2-7]{16})\.onion\b|\b(?:[a-z0-9-]+\.)+i2p\b",
    )
    .unwrap();
    // (adresse, navigateur) -> (occurrences, première, dernière, exemple, catégories)
    type Agg = (i64, i64, i64, String, BTreeSet<String>);
    let mut map: BTreeMap<(String, String), Agg> = BTreeMap::new();
    for art in arts {
        let browser = browser_label(art);
        for cat in &art.categories {
            for r in &cat.rows {
                let t = row_first_time(r, &cat.columns);
                for c in &cat.columns {
                    let s = r.get(c).map(|c| c.as_search()).unwrap_or_default();
                    for m in re.find_iter(&s) {
                        let e = map.entry((m.as_str().to_lowercase(), browser.clone())).or_insert((
                            0,
                            i64::MAX,
                            i64::MIN,
                            s.chars().take(300).collect(),
                            BTreeSet::new(),
                        ));
                        e.0 += 1;
                        if let Some(t) = t {
                            e.1 = e.1.min(t);
                            e.2 = e.2.max(t);
                        }
                        e.4.insert(cat.name.clone());
                    }
                }
            }
        }
    }
    map.into_iter()
        .map(|((addr, browser), (n, first, last, ex, cats))| {
            let mut r = Row::new();
            let net = if addr.ends_with(".onion") { "Tor (.onion)" } else { "I2P (.i2p)" };
            r.set("Adresse", Cell::text(addr));
            r.set("Reseau", Cell::text(net));
            r.set("Navigateur", Cell::text(browser));
            r.set("Occurrences", Cell::Int(n));
            r.set("Premiere date", if first == i64::MAX { Cell::Null } else { Cell::Time(first) });
            r.set("Derniere date", if last == i64::MIN { Cell::Null } else { Cell::Time(last) });
            r.set("Exemple (URL / valeur)", Cell::text(ex));
            r.set("Categories", Cell::text(cats.into_iter().collect::<Vec<_>>().join(", ")));
            r
        })
        .collect()
}

#[cfg(test)]
mod darkweb_tests {
    use super::*;

    #[test]
    fn onion_dates_tor_label_and_top_domains() {
        let mut cat = Category::new("Visites", &["URL", "Date visite"], vec![]);
        for (u, t) in [
            ("http://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/?q=x", 1000),
            ("http://duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion/", 5000),
            ("https://example.com/", 2000),
        ] {
            let mut r = Row::new();
            r.set("URL", Cell::text(u));
            r.set("Date visite", Cell::Time(t));
            cat.rows.push(r);
        }
        let art = Artifact {
            evidence: String::new(),
            path: r"C:\Tor Browser\Browser\TorBrowser\Data\Browser\profile.default\places.sqlite".into(),
            sha256: String::new(),
            browser: "Firefox".into(),
            kind: String::new(),
            categories: vec![cat],
            notes: vec![],
        };
        let rows = build_darkweb(std::slice::from_ref(&art));
        assert_eq!(rows.len(), 1);
        let r = &rows[0];
        assert_eq!(r.get("Navigateur").unwrap().as_search(), "Tor Browser");
        assert_eq!(r.get("Occurrences").unwrap().as_search(), "2");
        assert_eq!(r.get("Premiere date").and_then(|c| c.time_ms()), Some(1000));
        assert_eq!(r.get("Derniere date").and_then(|c| c.time_ms()), Some(5000));
        let top = build_top_domains(&[art]);
        assert_eq!(top[0].get("Visites").unwrap().as_search(), "2");
        assert_eq!(top[0].get("Rang").unwrap().as_search(), "1");
    }

    #[test]
    fn derniere_visite_page_puis_domaine_du_meme_profil() {
        let art = |path: &str, col: &str, rows: &[(&str, i64)]| Artifact {
            evidence: String::new(),
            path: path.into(),
            sha256: String::new(),
            browser: "Chrome".into(),
            kind: String::new(),
            categories: vec![Category::new("c", &["URL", col], rows.iter().map(|(u, t)| {
                let mut r = Row::new();
                r.set("URL", Cell::text(*u));
                r.set(col, Cell::Time(*t));
                r
            }).collect())],
            notes: vec![],
        };
        let arts = [
            art("u/bob/History", "Date visite", &[("https://www.a.fr/x", 10), ("https://www.a.fr/x", 30), ("https://www.a.fr/y", 50)]),
            art("u/bob/Network/Cookies", "Creation", &[("https://www.a.fr/x", 99)]),
            art("u/eve/History", "Derniere visite", &[("https://www.a.fr/x", 70)]),
        ];
        assert_eq!(last_visit(&arts, "u/bob/History", "https://www.a.fr/x"), Some((30, true)));
        assert_eq!(last_visit(&arts, "u/bob/Network/Cookies", ".a.fr"), Some((50, false)), "cookie de domaine");
        assert_eq!(last_visit(&arts, "u/eve/History", "https://www.a.fr/x"), Some((70, true)), "autre utilisateur");
        assert_eq!(last_visit(&arts, "u/bob/History", "https://b.fr/"), None);
        assert_eq!(last_visit(&arts, "u/bob/History", ""), None);
    }

    #[test]
    fn stats_period_ignores_cookie_expiration() {
        let mut visits = Category::new("Visites", &["URL", "Date visite"], vec![]);
        let mut v = Row::new();
        v.set("URL", Cell::text("https://example.com/"));
        v.set("Date visite", Cell::Time(1_700_000_002_000));
        visits.rows.push(v);
        let mut junk = Row::new();
        junk.set("Date visite", Cell::Time(520_000)); // 1970-01-01 00:08:40, valeur quasi nulle
        visits.rows.push(junk);
        let mut cookies = Category::new("Cookies", &["Hote", "Creation", "Expiration"], vec![]);
        let mut c = Row::new();
        c.set("Hote", Cell::text("example.com"));
        c.set("Creation", Cell::Time(1_700_000_001_000));
        c.set("Expiration", Cell::Time(13_469_364_821_000)); // 2396
        cookies.rows.push(c);
        let art = Artifact {
            evidence: String::new(),
            path: String::new(),
            sha256: String::new(),
            browser: "Chrome".into(),
            kind: String::new(),
            categories: vec![visits, cookies],
            notes: vec![],
        };
        let stats = build_stats(&[art]);
        let get = |d: &str| stats.iter().find(|r| r.get("Detail").unwrap().as_search() == d).and_then(|r| r.get("Valeur")?.time_ms());
        assert_eq!(get("Premiere activite datee"), Some(1_700_000_001_000));
        assert_eq!(get("Derniere activite datee"), Some(1_700_000_002_000));
    }
}

// --- Recherche par listes de mots-clés --------------------------------------

/// Recherche la présence de mots-clés (insensible à la casse) dans toutes les
/// données. `keywords` est une liste de (mot, nom de liste).
pub fn search_keywords(arts: &[Artifact], keywords: &[(String, String)]) -> Vec<Row> {
    let kws: Vec<(String, String, String)> = keywords
        .iter()
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, list)| (k.clone(), k.to_lowercase(), list.clone()))
        .collect();
    let mut out: Vec<Row> = Vec::new();
    for (ai, art) in arts.iter().enumerate() {
        for (ci, cat) in art.categories.iter().enumerate() {
            for (ri, r) in cat.rows.iter().enumerate() {
                for c in &cat.columns {
                    let s = r.get(c).map(|x| x.as_search()).unwrap_or_default();
                    if s.is_empty() {
                        continue;
                    }
                    let low = s.to_lowercase();
                    for (kw, kwl, list) in &kws {
                        if low.contains(kwl) {
                            let mut rr = Row::new();
                            set_origin(&mut rr, ai, ci, ri);
                            rr.set("Mot-cle", Cell::text(kw.clone()));
                            rr.set("Liste", Cell::text(list.clone()));
                            rr.set("Navigateur", Cell::text(art.browser.clone()));
                            rr.set("_chemin", Cell::text(art.path.clone()));
                            rr.set("Categorie", Cell::text(cat.name.clone()));
                            rr.set("Colonne", Cell::text(c.clone()));
                            rr.set("Valeur", Cell::text(s.clone()));
                            out.push(rr);
                            break; // un seul mot-cle par cellule
                        }
                    }
                }
            }
        }
    }
    out
}

// --- Extraction des éléments d'identité (depuis l'autofill / formulaires) ---

fn luhn_ok(digits: &str) -> bool {
    let ds: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if ds.len() < 13 || ds.len() > 19 {
        return false;
    }
    let mut sum = 0u32;
    let mut alt = false;
    for &d in ds.iter().rev() {
        let mut d = d;
        if alt {
            d *= 2;
            if d > 9 {
                d -= 9;
            }
        }
        sum += d;
        alt = !alt;
    }
    sum.is_multiple_of(10)
}

fn only_digits(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_digit()).collect()
}

/// Classe une paire (champ, valeur) en type d'identité, ou None.
fn classify_identity(
    field: &str,
    value: &str,
    re_email: &Regex,
    re_iban: &Regex,
    re_immat: &Regex,
) -> Option<&'static str> {
    let v = value.trim();
    if v.len() < 3 || v.len() > 200 {
        return None;
    }
    // 1) validation par la valeur (haute confiance)
    if re_email.is_match(v) {
        return Some("Email");
    }
    let digits = only_digits(v);
    if (13..=19).contains(&digits.len()) && luhn_ok(&digits) {
        return Some("Carte bancaire");
    }
    let compact = v.replace([' ', '\u{00a0}'], "").to_ascii_uppercase();
    if re_iban.is_match(&compact) {
        return Some("IBAN / banque");
    }
    // NIR (securite sociale FR) : 15 chiffres, sexe 1/2 au debut
    if digits.len() == 15 && matches!(digits.as_bytes()[0], b'1' | b'2') {
        return Some("Securite sociale (NIR)");
    }
    // telephone FR
    if (9..=12).contains(&digits.len())
        && (v.starts_with('0') || v.starts_with("+33") || v.starts_with("0033"))
    {
        return Some("Telephone");
    }
    if re_immat.is_match(&v.to_ascii_uppercase()) {
        return Some("Immatriculation");
    }
    // 2) indices par le nom du champ
    let f = field.to_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| f.contains(k));
    if has(&["mail"]) {
        Some("Email")
    } else if has(&["phone", "tel", "mobile", "portable"]) {
        Some("Telephone")
    } else if has(&["firstname", "lastname", "fullname", "prenom", "nom"]) || f == "name" {
        Some("Nom / Prenom")
    } else if has(&["birth", "naissance", "dob", "anniversaire"]) {
        Some("Date de naissance")
    } else if has(&["address", "adresse", "street", "rue", "postal", "zip", "city", "ville"]) {
        Some("Adresse")
    } else if has(&["card", "carte", "cc-", "cardnumber"]) {
        Some("Carte bancaire")
    } else if has(&["iban", "bank", "banque", "account", "compte"]) {
        Some("Banque")
    } else if has(&["ssn", "secu", "nir", "social", "insee"]) {
        Some("Securite sociale")
    } else if has(&["plate", "immat", "vehic", "voiture", "car", "marque", "modele"]) {
        Some("Vehicule / immatriculation")
    } else {
        None
    }
}

/// Extrait les éléments d'identité remplis dans l'autofill / l'historique de
/// formulaires (et les comptes connectés), classés par type.
pub fn build_identity(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashSet;
    let re_email = Regex::new(r"(?i)^[\w.%+\-]+@[\w.\-]+\.[a-z]{2,}$").unwrap();
    let re_iban = Regex::new(r"^[A-Z]{2}\d{2}[A-Z0-9]{10,30}$").unwrap();
    let re_immat = Regex::new(r"^[A-Z]{2}-\d{3}-[A-Z]{2}$").unwrap();
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Row> = Vec::new();
    let mut push = |ty: &str, val: &str, field: &str, br: &str, src: &str| {
        let key = format!("{}|{}", ty, val.to_lowercase());
        if val.trim().is_empty() || !seen.insert(key) {
            return;
        }
        let mut rr = Row::new();
        rr.set("Type", Cell::text(ty.to_string()));
        rr.set("Valeur", Cell::text(val.to_string()));
        rr.set("Champ", Cell::text(field.to_string()));
        rr.set("Navigateur", Cell::text(br.to_string()));
        rr.set("Source", Cell::text(src.to_string()));
        out.push(rr);
    };
    for art in arts {
        for cat in &art.categories {
            match cat.name.as_str() {
                "Saisie auto (Autofill)" | "Historique de formulaires" => {
                    for r in &cat.rows {
                        let field = r.get("Champ").map(|c| c.as_search()).unwrap_or_default();
                        let value = r.get("Valeur").map(|c| c.as_search()).unwrap_or_default();
                        if let Some(ty) =
                            classify_identity(&field, &value, &re_email, &re_iban, &re_immat)
                        {
                            push(ty, &value, &field, &art.browser, &cat.name);
                        }
                    }
                }
                "Compte(s) connecte(s)" => {
                    for r in &cat.rows {
                        if let Some(email) = r.get("Email").map(|c| c.as_search()) {
                            if !email.is_empty() {
                                push("Email", &email, "Compte connecte", &art.browser, &cat.name);
                            }
                        }
                        if let Some(nom) = r.get("Nom").map(|c| c.as_search()) {
                            if !nom.is_empty() {
                                push("Nom / Prenom", &nom, "Compte connecte", &art.browser, &cat.name);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out.sort_by(|a, b| {
        a.get("Type")
            .map(|c| c.as_search())
            .unwrap_or_default()
            .cmp(&b.get("Type").map(|c| c.as_search()).unwrap_or_default())
    });
    out
}

/// Agrège tous les téléchargements de tous les navigateurs.
pub fn build_downloads(arts: &[Artifact]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if cat.name != "Telechargements" {
                continue;
            }
            for r in &cat.rows {
                let date = row_first_time(r, &cat.columns);
                let url = r
                    .get("URL")
                    .or_else(|| r.get("URL source"))
                    .or_else(|| r.get("URL onglet"))
                    .map(|c| c.as_search())
                    .unwrap_or_default();
                let file = r
                    .get("Fichier")
                    .or_else(|| r.get("Fichier cible"))
                    .map(|c| c.as_search())
                    .unwrap_or_default();
                let size = r
                    .get("Total (o)")
                    .or_else(|| r.get("Recu (o)"))
                    .cloned()
                    .unwrap_or(Cell::Null);
                let mut rr = Row::new();
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                rr.set("Fichier", Cell::text(file));
                rr.set("URL", Cell::text(url));
                rr.set("Taille (o)", size);
                // Avertissement Chromium, sinon état / suppression Firefox.
                let warn = r.get("Danger").map(|c| c.as_search()).filter(|d| !d.starts_with("Aucun"));
                let ff = r.get("Fichier supprime").map(|c| c.as_search()).filter(|d| d == "Oui").map(|_| "Fichier supprime".to_string());
                rr.set("Danger / etat", Cell::opt_text(warn.or(ff)));
                out.push(rr);
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms()).unwrap_or(i64::MIN)));
    out
}

/// Agrège les enregistrements supprimés récupérés par carving, toutes sources.
pub fn build_recovered(arts: &[Artifact]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if !cat.name.contains("supprim") {
                continue;
            }
            for r in &cat.rows {
                let mut rr = Row::new();
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Zone", r.get("Zone").cloned().unwrap_or(Cell::Null));
                rr.set("URL", r.get("URL").cloned().unwrap_or(Cell::Null));
                rr.set("Titre", r.get("Titre").cloned().unwrap_or(Cell::Null));
                rr.set(
                    "Horodatage",
                    r.get("Horodatage").cloned().unwrap_or(Cell::Null),
                );
                out.push(rr);
            }
        }
    }
    out.sort_by_key(|r| {
        std::cmp::Reverse(r.get("Horodatage").and_then(|c| c.time_ms()).unwrap_or(i64::MIN))
    });
    out
}

// --- Géolocalisations / adresses recherchées -------------------------------

const MAP_HOSTS: &[(&str, &[&str])] = &[
    ("maps.google", &["q", "query", "daddr", "saddr"]),
    ("google.com/maps", &["q", "query"]),
    ("waze.com", &["q", "latlng"]),
    ("mappy.com", &["q"]),
    ("openstreetmap.org", &["query", "mlat"]),
    ("bing.com/maps", &["q", "where1"]),
    ("geoportail", &["c", "q"]),
    ("ratp.fr", &["q"]),
    ("maps.apple.com", &["q", "address", "daddr"]),
];

/// Extrait les géolocalisations : requêtes cartographiques et adresses saisies.
pub fn build_geolocation(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashSet;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            // adresses issues de l'autofill / formulaires
            if cat.name == "Saisie auto (Autofill)" || cat.name == "Historique de formulaires" {
                for r in &cat.rows {
                    let field = r.get("Champ").map(|c| c.as_search()).unwrap_or_default().to_lowercase();
                    let value = r.get("Valeur").map(|c| c.as_search()).unwrap_or_default();
                    if value.len() >= 4
                        && ["address", "adresse", "street", "rue", "ville", "city", "postal", "zip"]
                            .iter()
                            .any(|k| field.contains(k))
                        && seen.insert(format!("adr|{}", value.to_lowercase()))
                    {
                        let mut rr = Row::new();
                        rr.set("Type", Cell::text("Adresse saisie"));
                        rr.set("Valeur", Cell::text(value));
                        rr.set("Navigateur", Cell::text(art.browser.clone()));
                        rr.set("_chemin", Cell::text(art.path.clone()));
                        rr.set("Date", Cell::Null);
                        out.push(rr);
                    }
                }
            }
            // requêtes cartographiques dans les URLs
            if !cat.columns.iter().any(|c| c == "URL") {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                // URL avec coordonnées : un point de carte (remplace la recherche carto).
                if let Some((lat, lon)) = extract_coords(&url) {
                    if seen.insert(format!("pt|{:.5},{:.5}|{}", lat, lon, art.browser)) {
                        let titre = r.get("Titre").map(|c| c.as_search()).unwrap_or_default();
                        let mut rr = Row::new();
                        rr.set("Type", Cell::text("Coordonnees GPS"));
                        rr.set("Valeur", Cell::text(if titre.is_empty() { host_of(&url) } else { titre }));
                        rr.set("Navigateur", Cell::text(art.browser.clone()));
                        rr.set("_chemin", Cell::text(art.path.clone()));
                        rr.set("Latitude", Cell::text(format!("{:.6}", lat)));
                        rr.set("Longitude", Cell::text(format!("{:.6}", lon)));
                        rr.set(
                            "Carte (OSM)",
                            Cell::text(format!(
                                "https://www.openstreetmap.org/?mlat={lat:.6}&mlon={lon:.6}#map=16/{lat:.6}/{lon:.6}"
                            )),
                        );
                        rr.set("URL", Cell::text(url.clone()));
                        rr.set("Date", row_first_time(r, &cat.columns).map(Cell::Time).unwrap_or(Cell::Null));
                        out.push(rr);
                    }
                    continue;
                }
                let low = url.to_lowercase();
                let hit = MAP_HOSTS.iter().find(|(h, _)| low.contains(h));
                if let Some((_, keys)) = hit {
                    let place = query_param(&url, keys).unwrap_or_else(|| url.clone());
                    if seen.insert(format!("map|{}", place.to_lowercase())) {
                        let date = row_first_time(r, &cat.columns);
                        let mut rr = Row::new();
                        rr.set("Type", Cell::text("Recherche carto"));
                        rr.set("Valeur", Cell::text(place));
                        rr.set("URL", Cell::text(url.clone()));
                        rr.set("Navigateur", Cell::text(art.browser.clone()));
                        rr.set("_chemin", Cell::text(art.path.clone()));
                        rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                        out.push(rr);
                    }
                }
            }
        }
    }
    out
}

// --- VPN / anonymiseurs utilisés -------------------------------------------

const VPN_HOSTS: &[(&str, &str)] = &[
    ("nordvpn.com", "NordVPN"),
    ("expressvpn.com", "ExpressVPN"),
    ("protonvpn.com", "Proton VPN"),
    ("cyberghostvpn.com", "CyberGhost"),
    ("surfshark.com", "Surfshark"),
    ("mullvad.net", "Mullvad"),
    ("windscribe.com", "Windscribe"),
    ("tunnelbear.com", "TunnelBear"),
    ("privateinternetaccess.com", "Private Internet Access"),
    ("hide.me", "hide.me"),
    ("ipvanish.com", "IPVanish"),
    ("purevpn.com", "PureVPN"),
    ("atlasvpn.com", "Atlas VPN"),
    ("hotspotshield.com", "Hotspot Shield"),
    ("vyprvpn.com", "VyprVPN"),
    ("ProtonVPN", "Proton VPN"),
];

/// Repère les VPN / anonymiseurs consultés dans l'historique.
pub fn build_vpn(arts: &[Artifact]) -> Vec<Row> {
    use std::collections::HashSet;
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if !cat.columns.iter().any(|c| c == "URL") {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                let host = host_of(&url);
                if let Some((_, name)) = VPN_HOSTS.iter().find(|(h, _)| host.contains(h)) {
                    if seen.insert(format!("{}|{}", art.browser, name)) {
                        let date = row_first_time(r, &cat.columns);
                        let mut rr = Row::new();
                        rr.set("Service", Cell::text(name.to_string()));
                        rr.set("Navigateur", Cell::text(art.browser.clone()));
                        rr.set("_chemin", Cell::text(art.path.clone()));
                        rr.set("URL", Cell::text(url));
                        rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                        out.push(rr);
                    }
                }
            }
        }
    }
    out
}

// --- Histogramme d'activité (par heure et par jour de semaine, en UTC) ------

/// Répartition temporelle des événements datés (timeline), par heure de la
/// journée et par jour de la semaine, avec une barre ASCII proportionnelle.
pub fn build_histogram(arts: &[Artifact]) -> Vec<Row> {
    use chrono::{Datelike, TimeZone, Timelike, Utc};
    let events = build_timeline(arts, &all_event_types());
    let mut hours = [0i64; 24];
    let mut days = [0i64; 7]; // 0=lundi .. 6=dimanche
    for e in &events {
        if let Some(ms) = e.get("Date").and_then(|c| c.time_ms()) {
            if let Some(dt) = Utc.timestamp_millis_opt(ms).single() {
                hours[dt.hour() as usize] += 1;
                days[dt.weekday().num_days_from_monday() as usize] += 1;
            }
        }
    }
    let bar = |n: i64, max: i64| -> String {
        if max <= 0 {
            return String::new();
        }
        let len = ((n as f64 / max as f64) * 30.0).round() as usize;
        "\u{2588}".repeat(len)
    };
    let mut out: Vec<Row> = Vec::new();
    let hmax = *hours.iter().max().unwrap_or(&0);
    for (h, n) in hours.iter().enumerate() {
        let mut rr = Row::new();
        rr.set("Categorie", Cell::text("Heure (UTC)"));
        rr.set("Creneau", Cell::text(format!("{:02}h", h)));
        rr.set("Evenements", Cell::Int(*n));
        rr.set("Repartition", Cell::text(bar(*n, hmax)));
        out.push(rr);
    }
    let noms = ["lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi", "dimanche"];
    let dmax = *days.iter().max().unwrap_or(&0);
    for (d, n) in days.iter().enumerate() {
        let mut rr = Row::new();
        rr.set("Categorie", Cell::text("Jour (UTC)"));
        rr.set("Creneau", Cell::text(noms[d]));
        rr.set("Evenements", Cell::Int(*n));
        rr.set("Repartition", Cell::text(bar(*n, dmax)));
        out.push(rr);
    }
    out
}

// --- Heatmap « pattern of life » (jour x heure) ----------------------------

pub const HEATMAP_COLUMNS: &[&str] = &[
    "Jour", "00h", "01h", "02h", "03h", "04h", "05h", "06h", "07h", "08h", "09h", "10h", "11h",
    "12h", "13h", "14h", "15h", "16h", "17h", "18h", "19h", "20h", "21h", "22h", "23h",
];

/// Répartition de l'activité par jour de semaine x heure. Sept lignes
/// (lundi..dimanche), 24 colonnes horaires : une matrice de comptes. Le
/// fuseau suit `tz` ("Local" pour l'heure locale, sinon UTC).
pub fn build_heatmap(arts: &[Artifact], tz: &str) -> Vec<Row> {
    use chrono::{Datelike, Local, TimeZone, Timelike, Utc};
    let events = build_timeline(arts, &all_event_types());
    let local = tz == "Local";
    let mut grid = [[0i64; 24]; 7]; // [jour][heure]
    for e in &events {
        if let Some(ms) = e.get("Date").and_then(|c| c.time_ms()) {
            if let Some(dt) = Utc.timestamp_millis_opt(ms).single() {
                let (d, h) = if local {
                    let l = dt.with_timezone(&Local);
                    (l.weekday().num_days_from_monday() as usize, l.hour() as usize)
                } else {
                    (dt.weekday().num_days_from_monday() as usize, dt.hour() as usize)
                };
                grid[d][h] += 1;
            }
        }
    }
    let noms = ["Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche"];
    let mut out: Vec<Row> = Vec::new();
    for (d, row) in grid.iter().enumerate() {
        let mut rr = Row::new();
        rr.set("Jour", Cell::text(noms[d]));
        for (h, n) in row.iter().enumerate() {
            rr.set(HEATMAP_COLUMNS[h + 1], Cell::Int(*n));
        }
        out.push(rr);
    }
    out
}

// --- Points géolocalisés (coordonnées extraites des URLs) ------------------

pub const GEOPOINT_COLUMNS: &[&str] = &[
    "Navigateur", "Service", "Latitude", "Longitude", "Lieu", "Carte (OSM)", "URL", "Date",
];

fn geo_patterns() -> &'static [regex::Regex] {
    use std::sync::OnceLock;
    static PATS: OnceLock<Vec<regex::Regex>> = OnceLock::new();
    PATS.get_or_init(|| {
        [
            r"/@(-?\d{1,3}\.\d+),(-?\d{1,3}\.\d+)",
            r"!3d(-?\d{1,3}\.\d+)!4d(-?\d{1,3}\.\d+)",
            r"[?&#](?:q|ll|sll|center|destination|daddr|saddr|mlat.*?&mlon)=?(-?\d{1,3}\.\d+)[,/](-?\d{1,3}\.\d+)",
            r"#map=\d+/(-?\d{1,3}\.\d+)/(-?\d{1,3}\.\d+)",
            r"cp=(-?\d{1,3}\.\d+)~(-?\d{1,3}\.\d+)",
            r"ll\.(-?\d{1,3}\.\d+),(-?\d{1,3}\.\d+)",
        ]
        .iter()
        .map(|p| regex::Regex::new(p).unwrap())
        .collect()
    })
}

fn extract_coords(url: &str) -> Option<(f64, f64)> {
    for re in geo_patterns() {
        if let Some(c) = re.captures(url) {
            let lat: f64 = c.get(1)?.as_str().parse().ok()?;
            let lon: f64 = c.get(2)?.as_str().parse().ok()?;
            if (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon) {
                return Some((lat, lon));
            }
        }
    }
    None
}

/// Points géolocalisés : coordonnées GPS extraites des URLs de cartographie.
pub fn build_geopoints(arts: &[Artifact]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for art in arts {
        for cat in &art.categories {
            for r in &cat.rows {
                let url = match r.get("URL") {
                    Some(Cell::Text(s)) => s.clone(),
                    _ => continue,
                };
                let (lat, lon) = match extract_coords(&url) {
                    Some(c) => c,
                    None => continue,
                };
                let key = format!("{:.5},{:.5}|{}", lat, lon, art.browser);
                if !seen.insert(key) {
                    continue;
                }
                let service = host_of(&url);
                let lieu = match r.get("Titre") {
                    Some(Cell::Text(s)) => s.clone(),
                    _ => String::new(),
                };
                let date = r
                    .get("Derniere visite")
                    .or_else(|| r.get("Date"))
                    .or_else(|| r.get("Visite"))
                    .cloned()
                    .unwrap_or(Cell::Null);
                let mut rr = Row::new();
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Service", Cell::text(service));
                rr.set("Latitude", Cell::text(format!("{:.6}", lat)));
                rr.set("Longitude", Cell::text(format!("{:.6}", lon)));
                rr.set("Lieu", Cell::text(lieu));
                rr.set(
                    "Carte (OSM)",
                    Cell::text(format!(
                        "https://www.openstreetmap.org/?mlat={:.6}&mlon={:.6}#map=16/{:.6}/{:.6}",
                        lat, lon, lat, lon
                    )),
                );
                rr.set("URL", Cell::text(url));
                rr.set("Date", date);
                out.push(rr);
            }
        }
    }
    out
}

// --- Galerie des médias en cache (images / vidéos par signature) ------------

/// Un média extrait d'un cache (données en base64, prêtes pour un data: URI).
#[derive(serde::Serialize)]
pub struct MediaItem {
    pub name: String,
    pub mime: String,
    pub size: usize,
    pub data: String, // base64
}

pub const MEDIA_MAX_ITEMS: usize = 400;
pub const MEDIA_MAX_BYTES: usize = 6 * 1024 * 1024; // par fichier
pub const MEDIA_TOTAL_CAP: usize = 90 * 1024 * 1024; // cumul base64

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(B64[(b0 >> 2) as usize] as char);
        out.push(B64[(((b0 & 0x03) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[(((b1 & 0x0f) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64[(b2 & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn b64_val(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Décode une chaîne base64 (ignore les caractères non base64).
pub fn b64_decode(s: &str) -> Vec<u8> {
    let vals: Vec<u8> = s.bytes().filter_map(b64_val).collect();
    let mut out = Vec::with_capacity(vals.len() / 4 * 3);
    for ch in vals.chunks(4) {
        if ch.len() < 2 {
            break;
        }
        let n = ((ch[0] as u32) << 18)
            | ((ch[1] as u32) << 12)
            | ((*ch.get(2).unwrap_or(&0) as u32) << 6)
            | (*ch.get(3).unwrap_or(&0) as u32);
        out.push((n >> 16) as u8);
        if ch.len() > 2 {
            out.push((n >> 8) as u8);
        }
        if ch.len() > 3 {
            out.push(n as u8);
        }
    }
    out
}

/// Reconnaît le type d'un média d'après ses premiers octets.
fn sniff_media(d: &[u8]) -> Option<&'static str> {
    if d.len() < 12 {
        return None;
    }
    if d[0..3] == [0xFF, 0xD8, 0xFF] {
        return Some("image/jpeg");
    }
    if d[0..8] == [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A] {
        return Some("image/png");
    }
    if &d[0..6] == b"GIF87a" || &d[0..6] == b"GIF89a" {
        return Some("image/gif");
    }
    if &d[0..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if &d[0..2] == b"BM" {
        return Some("image/bmp");
    }
    if &d[4..8] == b"ftyp" {
        return Some("video/mp4");
    }
    if d[0..4] == [0x1A, 0x45, 0xDF, 0xA3] {
        return Some("video/webm");
    }
    None
}

/// Début de fichier scanné pour localiser une signature média. Couvre l'en-tête
/// et la clé (URL) que le cache Simple Cache de Chromium place avant les octets.
const SNIFF_SCAN: usize = 64 * 1024;

/// Première signature image/vidéo dans le fichier : (type MIME, offset de début).
/// Dans le cache moderne de Chromium les octets du média ne sont pas à l'offset 0
/// (en-tête + URL d'abord) ; on cherche donc la signature au lieu de la tester seule.
fn find_media(d: &[u8]) -> Option<(&'static str, usize)> {
    let scan = d.len().saturating_sub(12).min(SNIFF_SCAN);
    (0..=scan).find_map(|i| sniff_media(&d[i..]).map(|m| (m, i)))
}

/// Parcourt un dossier (cache ou profil) et extrait les images/vidéos
/// détectées par signature, prêtes à l'affichage (data: URI).
pub fn carve_cache_media(folder: &Path, max_items: usize, max_bytes: usize) -> Vec<MediaItem> {
    use std::collections::HashSet;
    let mut out: Vec<MediaItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0usize;
    if let Ok(files) = walk(folder) {
        for p in files {
            if out.len() >= max_items || total >= MEDIA_TOTAL_CAP {
                break;
            }
            let data = match read_capped(&p, max_bytes) {
                Ok(d) => d,
                Err(_) => continue,
            };
            let Some((mime, off)) = find_media(&data) else { continue };
            let body = &data[off..];
            let head: Vec<u8> = body.iter().take(24).copied().collect();
            let key = format!("{}:{}", body.len(), hex::encode(&head));
            if !seen.insert(key) {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .to_string();
            let b64 = b64_encode(body);
            total += b64.len();
            out.push(MediaItem {
                name,
                mime: mime.to_string(),
                size: body.len(),
                data: b64,
            });
        }
    }
    out
}

// --- Extraction des pages HTML en cache (code source, lecture seule) --------

#[derive(serde::Serialize)]
pub struct HtmlResource {
    pub kind: String,
    pub url: String,
}

#[derive(serde::Serialize)]
pub struct HtmlItem {
    pub name: String,
    pub title: String,
    pub size: usize,
    pub source: String,
    pub resources: Vec<HtmlResource>,
}

pub const HTML_MAX_ITEMS: usize = 200;
pub const HTML_READ_BYTES: usize = 4 * 1024 * 1024; // lecture brute (avant décompression)
pub const HTML_SOURCE_CAP: usize = 1_500_000; // code source affiché

/// Décompresse un corps gzip/zlib si besoin (sinon renvoie tel quel).
fn maybe_decompress(data: &[u8]) -> Vec<u8> {
    use std::io::Read;
    if data.len() >= 2 && data[0] == 0x1f && data[1] == 0x8b {
        let mut d = flate2::read::GzDecoder::new(data);
        let mut out = Vec::new();
        if d.read_to_end(&mut out).is_ok() && !out.is_empty() {
            return out;
        }
    }
    if data.len() >= 2 && data[0] == 0x78 && matches!(data[1], 0x01 | 0x9c | 0xda) {
        let mut d = flate2::read::ZlibDecoder::new(data);
        let mut out = Vec::new();
        if d.read_to_end(&mut out).is_ok() && !out.is_empty() {
            return out;
        }
    }
    data.to_vec()
}

fn looks_html(s: &str) -> bool {
    let head: String = s.chars().take(1024).collect::<String>().to_ascii_lowercase();
    head.contains("<!doctype html")
        || head.contains("<html")
        || head.contains("<head")
        || head.contains("<body")
}

fn classify_resource(url: &str) -> &'static str {
    let u = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    if u.ends_with(".js") || u.ends_with(".mjs") {
        "script"
    } else if u.ends_with(".css") {
        "style"
    } else if u.ends_with(".png") || u.ends_with(".jpg") || u.ends_with(".jpeg")
        || u.ends_with(".gif") || u.ends_with(".webp") || u.ends_with(".svg")
        || u.ends_with(".ico") || u.ends_with(".bmp")
    {
        "image"
    } else if u.ends_with(".mp4") || u.ends_with(".webm") || u.ends_with(".m3u8")
        || u.ends_with(".mpd")
    {
        "media"
    } else if u.ends_with(".woff") || u.ends_with(".woff2") || u.ends_with(".ttf")
        || u.ends_with(".otf")
    {
        "police"
    } else {
        "lien"
    }
}

/// Parcourt un dossier (cache/profil) et extrait les pages HTML : code source
/// (décompressé si besoin, jamais exécuté) et ressources liées (src/href/url()).
pub fn carve_cache_html(folder: &Path, max_items: usize) -> Vec<HtmlItem> {
    use std::collections::HashSet;
    let re_attr = Regex::new(r#"(?i)(?:src|href)\s*=\s*["']([^"'>\s]{1,2048})["']"#).unwrap();
    let re_css = Regex::new(r#"(?i)url\(\s*['"]?([^'")]{1,2048})"#).unwrap();
    let re_title = Regex::new(r"(?is)<title[^>]*>(.*?)</title>").unwrap();
    let mut out: Vec<HtmlItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    if let Ok(files) = walk(folder) {
        for p in files {
            if out.len() >= max_items {
                break;
            }
            let raw = match read_capped(&p, HTML_READ_BYTES) {
                Ok(d) => d,
                Err(_) => continue,
            };
            // ignore les binaires évidents (images/vidéos) avant décompression
            if sniff_media(&raw).is_some() {
                continue;
            }
            let body = maybe_decompress(&raw);
            let text = String::from_utf8_lossy(&body);
            if !looks_html(&text) {
                continue;
            }
            let key = format!(
                "{}:{}",
                text.len(),
                text.chars().take(80).collect::<String>()
            );
            if !seen.insert(key) {
                continue;
            }
            let title = re_title
                .captures(&text)
                .map(|c| c[1].trim().chars().take(160).collect::<String>())
                .unwrap_or_default();
            let mut resources: Vec<HtmlResource> = Vec::new();
            let mut rseen: HashSet<String> = HashSet::new();
            for caps in re_attr.captures_iter(&text).chain(re_css.captures_iter(&text)) {
                let url = caps[1].trim().to_string();
                if url.is_empty() || url.starts_with("data:") || url.starts_with("javascript:") {
                    continue;
                }
                if rseen.insert(url.clone()) {
                    resources.push(HtmlResource {
                        kind: classify_resource(&url).to_string(),
                        url,
                    });
                }
                if resources.len() >= 1000 {
                    break;
                }
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("?")
                .to_string();
            let mut source = text.into_owned();
            if source.len() > HTML_SOURCE_CAP {
                let mut cap = HTML_SOURCE_CAP;
                while cap < source.len() && !source.is_char_boundary(cap) {
                    cap += 1;
                }
                source.truncate(cap);
                source.push_str("\n\n<!-- [tronque par NavForensics] -->");
            }
            out.push(HtmlItem {
                name,
                title,
                size: body.len(),
                source,
                resources,
            });
        }
    }
    out
}

pub fn carve_cache_urls(folder: &Path, label: Option<String>) -> Artifact {
    use std::collections::BTreeMap;
    let mut urls: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    if let Ok(entries) = walk(folder) {
        for p in entries {
            if let Ok(data) = read_capped(&p, 8_000_000) {
                let name = p
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string();
                for u in crate::sessions::carve_urls(&data) {
                    urls.entry(u).or_default().insert(name.clone());
                }
            }
        }
    }
    let rows: Vec<Row> = urls
        .into_iter()
        .map(|(u, files)| {
            let mut rr = Row::new();
            rr.set("URL", Cell::text(u));
            let names: Vec<String> = files.into_iter().take(5).collect();
            rr.set("Fichiers", Cell::text(names.join(", ")));
            rr
        })
        .collect();
    // Index du cache d'abord (URL, date, type) ; le carving complète.
    let mut cats: Vec<Category> = crate::cache::cache_index(folder).into_iter().collect();
    if !rows.is_empty() {
        cats.push(Category::new("URLs en cache (contenu charge)", &["URL", "Fichiers"], rows));
    }
    let name = label.unwrap_or_else(|| {
        folder
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("cache")
            .to_string()
    });
    Artifact {
        evidence: name,
        path: folder.to_string_lossy().to_string(),
        sha256: "— (dossier, carving)".into(),
        browser: "Cache (carving)".into(),
        kind: "Cache".into(),
        categories: cats,
        notes: vec![
            "Reconstruction par carving : preuve que le contenu a ete charge/mis en cache. \
             A verifier sur la source."
                .into(),
        ],
    }
}

fn walk(dir: &Path) -> std::io::Result<Vec<std::path::PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d)? {
            let entry = entry?;
            let p = entry.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                out.push(p);
            }
        }
    }
    Ok(out)
}

fn read_capped(p: &Path, cap: usize) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(p)?.take(cap as u64).read_to_end(&mut buf)?;
    Ok(buf)
}

// --- Médias consultés (images et vidéos vues dans l'historique) -------------

pub const MEDIA_VIEW_COLUMNS: &[&str] = &["Date", "Navigateur", "Type", "Domaine", "URL", "Fichier"];

const IMAGE_EXT: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp", "svg", "avif", "tif", "tiff", "heic"];
const VIDEO_EXT: &[&str] = &["mp4", "webm", "mov", "m4v", "avi", "mkv", "ogv", "3gp", "flv", "mpg", "mpeg", "wmv"];

/// Classe une URL comme image ou vidéo d'après l'extension du chemin (sans requête).
/// Retourne (type, nom de fichier).
pub fn media_kind(url: &str) -> Option<(&'static str, String)> {
    let no_frag = url.split('#').next().unwrap_or("");
    let path = no_frag.split('?').next().unwrap_or("");
    let last = path.rsplit('/').next().unwrap_or("");
    let (_, ext) = last.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    let kind = if IMAGE_EXT.contains(&ext.as_str()) {
        "Image"
    } else if VIDEO_EXT.contains(&ext.as_str()) {
        "Vidéo"
    } else {
        return None;
    };
    Some((kind, last.to_string()))
}

/// Une ligne par consultation d'un média dont l'URL figure dans l'historique.
pub fn build_viewed_media(arts: &[Artifact]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    for art in arts {
        for cat in &art.categories {
            if !cat.columns.iter().any(|c| c == "URL") {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                let Some((kind, fichier)) = media_kind(&url) else { continue };
                let mut rr = Row::new();
                rr.set("Date", row_first_time(r, &cat.columns).map(Cell::Time).unwrap_or(Cell::Null));
                rr.set("Navigateur", Cell::text(art.browser.clone()));
                rr.set("Type", Cell::text(kind));
                rr.set("Domaine", Cell::text(host_of(&url)));
                rr.set("URL", Cell::text(url));
                rr.set("Fichier", Cell::text(fichier));
                out.push(rr);
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms()).unwrap_or(i64::MIN)));
    out
}

#[cfg(test)]
mod media_view_tests {
    use super::{find_media, media_kind, resource_url, simple_cache_key, SIMPLE_CACHE_MAGIC};

    #[test]
    fn cle_simple_cache_et_url_ressource() {
        let key = b"_dk_https://a.fr https://a.fr https://cdn.a.fr/pic.jpg";
        let mut buf = SIMPLE_CACHE_MAGIC.to_vec();
        buf.extend_from_slice(&1u32.to_le_bytes()); // version
        buf.extend_from_slice(&(key.len() as u32).to_le_bytes()); // key_length
        buf.extend_from_slice(&0u32.to_le_bytes()); // key_hash
        buf.extend_from_slice(key);
        let k = simple_cache_key(&buf).unwrap();
        assert_eq!(resource_url(k).unwrap(), "https://cdn.a.fr/pic.jpg");
        assert!(simple_cache_key(b"pas un en-tete simple cache du tout").is_none());
    }

    /// Cache blockfile (Chrome/Edge Windows) : l'URL n'est que dans l'index `data_1`,
    /// le fichier `f_xxxxxx` ne contient que les octets de l'image.
    #[test]
    fn vignette_cache_blockfile() {
        let url = "https://cdn.a.fr/photo.png";
        let png = [0x89u8, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3, 4];
        let mut d1 = vec![0u8; 8192];
        d1[..4].copy_from_slice(&0xC104_CAC3u32.to_le_bytes());
        let mut e = vec![0u8; 256];
        e[24..32].copy_from_slice(&((1_793_611_353i64 + 11_644_473_600) * 1_000_000).to_le_bytes());
        let key = format!("1/0/_dk_https://a.fr https://a.fr {url}");
        e[32..36].copy_from_slice(&(key.len() as u32).to_le_bytes());
        e[44..48].copy_from_slice(&(png.len() as u32).to_le_bytes());
        e[60..64].copy_from_slice(&(0x8000_0000u32 | 0x2a).to_le_bytes()); // flux 1 : f_00002a
        e[96..96 + key.len()].copy_from_slice(key.as_bytes());
        d1.extend(e);
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("Cache").join("Cache_Data");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("data_1"), d1).unwrap();
        std::fs::write(dir.join("f_00002a"), png).unwrap();
        let wanted = std::collections::HashSet::from([url.to_string()]);
        let th = super::carve_cache_thumbs(t.path(), &wanted, 1 << 20);
        assert_eq!(th.len(), 1);
        assert_eq!((th[0].url.as_str(), th[0].mime.as_str()), (url, "image/png"));
    }

    #[test]
    fn trouve_signature_apres_entete() {
        // En-tête Simple Cache (octets + URL) puis les octets PNG.
        let mut buf = b"\x30\x5c\x72\xa7abc https://x/img.png ".to_vec();
        let off = buf.len();
        buf.extend_from_slice(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0]);
        assert_eq!(find_media(&buf), Some(("image/png", off)));
        assert!(find_media(b"pas de media ici, rien du tout du tout").is_none());
    }

    #[test]
    fn classe_images_et_videos() {
        assert_eq!(media_kind("https://a.fr/x/photo.JPG?w=200").unwrap().0, "Image");
        assert_eq!(media_kind("https://a.fr/clip.mp4#t=3").unwrap().0, "Vidéo");
        assert!(media_kind("https://a.fr/page.html").is_none());
        assert!(media_kind("https://a.fr/").is_none());
    }
}

// --- Vignettes des médias consultés -----------------------------------------

/// Média de cache associé à l'URL qui le désigne (clé de l'entrée de cache).
#[derive(serde::Serialize)]
pub struct ThumbItem {
    pub url: String,
    pub mime: String,
    pub data: String, // base64
}

/// En-tête Simple Cache de Chromium : magic (8) | version (4) | key_length (4) |
/// key_hash (4), puis la clé de `key_length` octets.
const SIMPLE_CACHE_MAGIC: [u8; 8] = [0x30, 0x5c, 0x72, 0xa7, 0x1b, 0x6d, 0xfb, 0xfc];

/// Clé d'une entrée Simple Cache (souvent partitionnée : plusieurs URL séparées
/// par des espaces, la ressource en dernier).
fn simple_cache_key(d: &[u8]) -> Option<&str> {
    if d.len() < 20 || d[0..8] != SIMPLE_CACHE_MAGIC {
        return None;
    }
    let kl = u32::from_le_bytes(d[12..16].try_into().ok()?) as usize;
    std::str::from_utf8(d.get(20..20 + kl)?).ok()
}

/// URL de la ressource d'une clé de cache : le dernier jeton http(s).
fn resource_url(key: &str) -> Option<String> {
    key.split_whitespace().rev().find(|t| t.starts_with("http")).map(str::to_string)
}

/// Média du cache (image ou vidéo) associé à son URL, limité aux `wanted` (URL des
/// médias consultés) pour ne renvoyer que les vignettes utiles. Pour le cache Simple
/// Cache, l'URL vient de la clé de l'entrée ; sinon, dernière URL http(s) du fichier.
pub fn carve_cache_thumbs(folder: &Path, wanted: &std::collections::HashSet<String>, max_bytes: usize) -> Vec<ThumbItem> {
    use std::collections::HashSet;
    let mut out: Vec<ThumbItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut total = 0usize;
    if wanted.is_empty() {
        return out;
    }
    // Cache blockfile (Chrome/Edge Windows) : l'URL est dans l'index, pas dans le fichier.
    for (url, body) in crate::cache::blockfile_bodies(folder, wanted, max_bytes) {
        if total >= MEDIA_TOTAL_CAP {
            return out;
        }
        let Some((mime, off)) = find_media(&body) else { continue };
        if !seen.insert(url.clone()) {
            continue;
        }
        let b64 = b64_encode(&body[off..]);
        total += b64.len();
        out.push(ThumbItem { url, mime: mime.to_string(), data: b64 });
    }
    let Ok(files) = walk(folder) else { return out };
    for p in files {
        if out.len() >= wanted.len() || total >= MEDIA_TOTAL_CAP {
            break;
        }
        let Ok(data) = read_capped(&p, max_bytes) else { continue };
        let Some((mime, off)) = find_media(&data) else { continue };
        let url = simple_cache_key(&data)
            .and_then(resource_url)
            .or_else(|| crate::sessions::carve_urls(&data).into_iter().rev().find(|u| u.starts_with("http")));
        let Some(url) = url.filter(|u| wanted.contains(u)) else { continue };
        if !seen.insert(url.clone()) {
            continue;
        }
        let b64 = b64_encode(&data[off..]);
        total += b64.len();
        out.push(ThumbItem { url, mime: mime.to_string(), data: b64 });
    }
    out
}

// --- Vues fusionnées : une catégorie de toutes les sources -------------------

/// (clé, titre, catégories fusionnées) des vues « Résultats » génériques.
pub const MERGED_VIEWS: &[(&str, &str, &[&str])] = &[
    ("typed", "URLs saisies au clavier", &["Visites"]),
    ("synced", "Visites synchronisees (autre appareil)", &["Visites"]),
    ("dwell", "Temps passe par page", &[crate::parsers::DWELL_CATEGORY]),
    ("navpaths", "Chemins de navigation", &[crate::parsers::NAV_PATH_CATEGORY]),
    ("typedreg", "URLs saisies (registre TypedURLs)", &[crate::profile_extra::TYPED_URLS_CATEGORY]),
    ("dips", "Interactions par site (DIPS)", &["Interactions par site (DIPS)", "Fenetres ouvertes par site (DIPS)"]),
    ("mediahist", "Medias lus (Media History)", &["Medias lus (sessions)", "Medias lus (temps de visionnage)"]),
    ("notifs", "Notifications (Windows et sites web)", &[crate::winact::NOTIF_CATEGORY, crate::profile_extra::WEB_NOTIF_CATEGORY]),
    ("visitedlinks", "Liens visites (Visited Links)", &[crate::profile_extra::VISITED_LINKS_CATEGORY, "Liens visites (partitionnes)"]),
    ("ffcache", "Cache Firefox (cache2)", &[crate::profile_extra::FF_CACHE_CATEGORY]),
    ("netstate", "Serveurs contactes", &["Serveurs contactes (Network Persistent State)"]),
    ("icloudtabs", "Onglets d'autres appareils (iCloud)", &["Onglets d'autres appareils (iCloud)", "Onglets fermes recemment"]),
    ("gaps", "Effacements detectes", &[crate::gaps::GAP_CATEGORY, crate::traces::CLEAR_CATEGORY]),
    ("omnibox", "Saisies barre d'adresse", &["Saisies barre d'adresse (predicteur)", "Saisies barre d'adresse (inputhistory)"]),
    ("engagement", "Engagement par site", &["Engagement par site (persiste apres effacement)", "Lecture de medias par site"]),
    ("permissions", "Autorisations par site", &["Autorisations par site"]),
    ("hsts", "Sites HTTPS memorises", &["Sites HTTPS memorises (HSTS)"]),
    ("zone", "Origine des telechargements", &[crate::zone::ZONE_CATEGORY]),
    ("cacheidx", "Cache (index)", &[crate::cache::CACHE_CATEGORY]),
    ("idb", "Applications web (IndexedDB)", &[crate::indexeddb::IDB_CATEGORY]),
    // Vues calculées (`build_url_insights`, `build_diffusion`), pas des fusions de catégories.
    ("urls", "URL decodees", &[]),
    ("diffusion", "Partage et diffusion (P2P)", &[]),
    ("chain", "Du navigateur au logiciel P2P", &[]),
];

pub const URL_INSIGHT_COLUMNS: &[&str] = &["Navigateur", "Type", "Element", "Details", "Date", "URL", "Source"];

/// « 1h2m3s », « 90s », « 90 » → secondes.
fn yt_seconds(t: &str) -> Option<u64> {
    if let Ok(n) = t.parse() {
        return Some(n);
    }
    let (mut total, mut num) = (0u64, String::new());
    for c in t.chars() {
        match c {
            '0'..='9' => num.push(c),
            'h' | 'm' | 's' => {
                let n: u64 = num.parse().ok()?;
                total += n * match c { 'h' => 3600, 'm' => 60, _ => 1 };
                num.clear();
            }
            _ => return None,
        }
    }
    num.is_empty().then_some(total)
}

fn hms(s: u64) -> String {
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Lecture d'une URL : (type, élément, détails), ou None si rien à décoder.
pub(crate) fn decode_url(url: &str) -> Option<(&'static str, String, String)> {
    let lu = url.to_lowercase();
    if lu.starts_with("magnet:") {
        let p = |k: &[&str]| query_param(url, k).unwrap_or_default();
        let ih = p(&["xt"]).rsplit(':').next().unwrap_or("").to_string();
        return Some(("Lien magnet", p(&["dn"]), format!("info-hash {ih}")));
    }
    if lu.starts_with("ed2k://|file|") {
        let mut it = url[13..].split('|');
        let (name, size, hash) = (it.next()?, it.next().unwrap_or(""), it.next().unwrap_or(""));
        return Some(("Lien ed2k", url_decode(name), format!("{size} octets, hash {}", hash.to_uppercase())));
    }
    let host = host_of(url);
    let path = url.split("://").nth(1).unwrap_or(url).split_once('/').map_or("", |(_, p)| p);
    let path = path.split(['?', '#']).next().unwrap_or("");
    if host.ends_with("youtube.com") || host == "youtu.be" {
        let id = if host == "youtu.be" {
            path.to_string()
        } else if let Some(s) = path.strip_prefix("shorts/") {
            s.to_string()
        } else if path == "watch" {
            query_param(url, &["v"])?
        } else {
            return None;
        };
        // La position peut aussi figurer dans le fragment (#t=1m30s).
        let t = query_param(url, &["t", "start"]).or_else(|| url.split_once("#t=").map(|(_, t)| t.to_string()));
        let at = t.as_deref().map(|t| t.trim_end_matches('s')).and_then(|t| yt_seconds(t).or_else(|| yt_seconds(&format!("{t}s"))));
        let det = at.map_or(String::new(), |s| format!("position {}", hms(s)));
        return Some(("Video YouTube", id, det));
    }
    let maps = (host.starts_with("www.google.") || host.starts_with("google.") || host.starts_with("maps.google.")) && path.starts_with("maps")
        || host == "maps.app.goo.gl";
    if maps {
        let parts: Vec<String> = path.split('/').skip(1).map(url_decode).collect();
        let coords = url.split_once("/@").map(|(_, c)| c.split(['/', '?']).next().unwrap_or("").to_string()).unwrap_or_default();
        let (kind, elem) = match parts.first().map(String::as_str) {
            Some("dir") => {
                let steps: Vec<&str> = parts[1..].iter().map(|s| s.trim()).take_while(|s| !s.starts_with('@') && !s.starts_with("data=")).filter(|s| !s.is_empty()).collect();
                ("Itineraire Google Maps", steps.join(" → "))
            }
            Some("place") => ("Lieu Google Maps", parts.get(1).cloned().unwrap_or_default()),
            Some("search") => ("Recherche Google Maps", parts.get(1).cloned().unwrap_or_default()),
            _ => match query_param(url, &["q", "daddr", "destination"]) {
                Some(q) => ("Recherche Google Maps", q),
                None if !coords.is_empty() => ("Carte Google Maps", String::new()),
                None => return None,
            },
        };
        let det = if coords.is_empty() { String::new() } else { format!("@{coords}") };
        return Some((kind, elem, det));
    }
    None
}

/// Liens magnet / ed2k, vidéos YouTube (position) et Google Maps (itinéraires, lieux).
pub fn build_url_insights(arts: &[Artifact]) -> Vec<Row> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for art in arts {
        for cat in art.categories.iter().filter(|c| c.columns.iter().any(|c| c == "URL")) {
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                let Some((kind, elem, det)) = decode_url(&url) else { continue };
                let date = row_first_time(r, &cat.columns);
                if !seen.insert((art.evidence.clone(), art.path.clone(), url.clone(), date)) {
                    continue;
                }
                let mut rr = Row::new();
                rr.set("Navigateur", Cell::text(browser_label(art)));
                rr.set("_chemin", Cell::text(art.path.clone()));
                rr.set("Type", Cell::text(kind));
                rr.set("Element", Cell::text(elem));
                rr.set("Details", Cell::text(det));
                rr.set("Date", date.map(Cell::Time).unwrap_or(Cell::Null));
                rr.set("URL", Cell::text(url));
                rr.set("Source", Cell::text(&art.evidence));
                out.push(rr);
            }
        }
    }
    out.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms()).unwrap_or(i64::MIN)));
    out
}

/// Lignes des catégories de la vue `key`, toutes sources confondues, avec
/// navigateur et source ; colonnes = union dans l'ordre d'apparition.
pub fn build_merged(arts: &[Artifact], key: &str) -> Option<(Vec<String>, Vec<Row>)> {
    let (_, _, cats) = MERGED_VIEWS.iter().find(|(k, _, _)| *k == key)?;
    if key == "urls" {
        return Some((URL_INSIGHT_COLUMNS.iter().map(|c| c.to_string()).collect(), build_url_insights(arts)));
    }
    if key == "chain" {
        return Some((crate::p2p::CHAIN_COLUMNS.iter().map(|c| c.to_string()).collect(), crate::p2p::build_browser_p2p(arts)));
    }
    if key == "diffusion" {
        return Some((crate::p2p::DIFFUSION_COLUMNS.iter().map(|c| c.to_string()).collect(), crate::p2p::build_diffusion(arts)));
    }
    let mut cols: Vec<String> = vec!["Navigateur".into()];
    let mut rows = Vec::new();
    for a in arts {
        for c in a.categories.iter().filter(|c| cats.contains(&c.name.as_str())) {
            let mut kept = c
                .rows
                .iter()
                .filter(|r| match key {
                    "typed" => ["Transition", "Type"].iter().any(|k| r.get(k).is_some_and(|v| v.as_search() == "Saisie URL")),
                    "synced" => r.get("Origine").is_some_and(|v| v.as_search() == crate::parsers::SYNCED_VISIT),
                    _ => true,
                })
                .peekable();
            if kept.peek().is_none() {
                continue;
            }
            for col in &c.columns {
                if !cols.contains(col) {
                    cols.push(col.clone());
                }
            }
            for r in kept {
                let mut r = r.clone();
                r.set("Navigateur", Cell::text(browser_label(a)));
                r.set("Source", Cell::text(&a.evidence));
                rows.push(r);
            }
        }
    }
    cols.push("Source".into());
    Some((cols, rows))
}

#[cfg(test)]
mod url_insight_tests {
    use super::decode_url;

    fn d(u: &str) -> (String, String, String) {
        decode_url(u).map(|(k, e, x)| (k.to_string(), e, x)).unwrap_or_default()
    }

    #[test]
    fn youtube() {
        assert_eq!(d("https://www.youtube.com/watch?v=abc123&t=90"), ("Video YouTube".into(), "abc123".into(), "position 1:30".into()));
        assert_eq!(d("https://youtu.be/abc123?t=1h2m3s").2, "position 1:02:03");
        assert_eq!(d("https://www.youtube.com/watch?v=abc#t=1m5s").2, "position 1:05");
        assert_eq!(d("https://m.youtube.com/shorts/xyz").1, "xyz");
        assert_eq!(d("https://www.youtube.com/watch?v=abc").2, "");
        assert!(decode_url("https://www.youtube.com/results?search_query=x").is_none());
    }

    #[test]
    fn maps() {
        let (k, e, x) = d("https://www.google.fr/maps/dir/Gare+de+Lyon,+Paris/Rue+de+Rivoli/@48.85,2.35,14z/data=!4m2");
        assert_eq!((k.as_str(), e.as_str(), x.as_str()), ("Itineraire Google Maps", "Gare de Lyon, Paris → Rue de Rivoli", "@48.85,2.35,14z"));
        assert_eq!(d("https://www.google.com/maps/place/Tour+Eiffel/@48.8,2.29,17z").1, "Tour Eiffel");
        assert_eq!(d("https://www.google.com/maps/search/pharmacie").0, "Recherche Google Maps");
        assert_eq!(d("https://maps.google.com/maps?q=Lyon").1, "Lyon");
        assert!(decode_url("https://www.google.com/search?q=maps").is_none());
    }

    #[test]
    fn p2p_links() {
        let (k, e, x) = d("magnet:?xt=urn:btih:ABCDEF0123&dn=Film+2026.mkv&tr=udp://t");
        assert_eq!((k.as_str(), e.as_str(), x.as_str()), ("Lien magnet", "Film 2026.mkv", "info-hash ABCDEF0123"));
        let (k, e, x) = d("ed2k://|file|mon%20film.avi|1024|31d6cfe0d16ae931b73c59d7e0c089c0|/");
        assert_eq!((k.as_str(), e.as_str()), ("Lien ed2k", "mon film.avi"));
        assert_eq!(x, "1024 octets, hash 31D6CFE0D16AE931B73C59D7E0C089C0");
        assert!(decode_url("https://exemple.fr/").is_none());
    }
}
