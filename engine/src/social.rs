//! Réseaux sociaux et messageries, application par application : compte
//! connecté (cookies de session), identifiants enregistrés, profils consultés,
//! conversations, groupes / serveurs, invitations, contacts (numéros, comptes
//! WhatsApp `…@c.us`, e-mails relevés dans IndexedDB), fichiers reçus ou
//! téléchargés depuis l'application, pages visitées. Tout est déduit des
//! artefacts déjà chargés ; chaque élément est agrégé (occurrences, première
//! et dernière date, navigateurs).

use crate::model::{Artifact, Cell, Row};
use std::collections::{BTreeMap, BTreeSet};

pub const SOCIAL_COLUMNS: &[&str] = &[
    "Element", "Valeur", "Detail", "Occurrences", "Premiere date", "Derniere date", "Navigateurs", "URL (exemple)",
];

/// (clé, nom, domaines, cookies de session (nom, signification))
pub type App = (&'static str, &'static str, &'static [&'static str], &'static [(&'static str, &'static str)]);

pub const SOCIAL_APPS: &[App] = &[
    ("whatsapp", "WhatsApp", &["whatsapp.com", "whatsapp.net", "wa.me"], &[("wa_ul", "Session WhatsApp Web")]),
    ("snapchat", "Snapchat", &["snapchat.com", "snap.com", "sc-cdn.net", "snapkit.com"], &[("sc-a-session", "Session Snapchat"), ("__Host-sc-a-auth-session", "Session Snapchat")]),
    ("discord", "Discord", &["discord.com", "discordapp.com", "discord.gg", "discordapp.net", "discord.media"], &[]),
    ("facebook", "Facebook / Messenger", &["facebook.com", "fb.com", "fb.me", "fbcdn.net", "messenger.com", "fbsbx.com"], &[("c_user", "Compte connecte (id utilisateur)"), ("xs", "Session")]),
    ("instagram", "Instagram", &["instagram.com", "cdninstagram.com", "instagr.am"], &[("ds_user_id", "Compte connecte (id utilisateur)"), ("sessionid", "Session")]),
    ("telegram", "Telegram", &["telegram.org", "t.me", "telegram.me"], &[("stel_ssid", "Session")]),
    ("x", "X (Twitter)", &["twitter.com", "x.com", "t.co", "twimg.com"], &[("twid", "Compte connecte (id utilisateur)"), ("auth_token", "Session")]),
    ("tiktok", "TikTok", &["tiktok.com", "tiktokcdn.com", "tiktokv.com"], &[("uid_tt", "Compte connecte"), ("sessionid", "Session")]),
    ("linkedin", "LinkedIn", &["linkedin.com", "licdn.com", "lnkd.in"], &[("li_at", "Session")]),
    ("reddit", "Reddit", &["reddit.com", "redd.it", "redditmedia.com"], &[("reddit_session", "Session")]),
];

fn app_of(host: &str) -> Option<&'static App> {
    let h = host.trim_start_matches('.').to_ascii_lowercase();
    SOCIAL_APPS.iter().find(|(_, _, doms, _)| doms.iter().any(|d| h == *d || h.ends_with(&format!(".{d}"))))
}

/// (hôte, segments du chemin, requête, fragment) d'une URL.
fn split_url(url: &str) -> (String, Vec<String>, String, String) {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let (rest, frag) = rest.split_once('#').unwrap_or((rest, ""));
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let path = rest.split_once('/').map_or("", |(_, p)| p);
    let segs = path.split('/').filter(|s| !s.is_empty()).map(String::from).collect();
    (crate::views::host_of(url), segs, query.to_string(), frag.to_string())
}

fn param(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|kv| kv.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v.to_string())).filter(|v| !v.is_empty())
}

fn handle(s: &str) -> bool {
    s.len() >= 2 && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

/// Élément forensique désigné par une URL de l'application : (élément, valeur).
pub fn classify(key: &str, url: &str) -> (&'static str, String) {
    let (host, seg, query, frag) = split_url(url);
    let s = |i: usize| seg.get(i).map(String::as_str).unwrap_or("");
    let lower = s(0).to_ascii_lowercase();
    let reserved = |list: &[&str]| list.contains(&lower.as_str());
    let page = || ("Page visitee", format!("{host}/{}", seg.join("/")).trim_end_matches('/').to_string());
    match key {
        "facebook" => {
            if s(0) == "profile.php" {
                if let Some(id) = param(&query, "id") {
                    return ("Profil consulte", format!("id {id}"));
                }
            }
            if host.contains("messenger.com") && s(0) == "t" && !s(1).is_empty() || s(0) == "messages" && s(1) == "t" && !s(2).is_empty() {
                return ("Conversation", if host.contains("messenger.com") { s(1) } else { s(2) }.to_string());
            }
            if s(0) == "groups" && !s(1).is_empty() {
                return ("Groupe", s(1).to_string());
            }
            if s(0) == "marketplace" && s(1) == "item" && !s(2).is_empty() {
                return ("Annonce Marketplace", s(2).to_string());
            }
            if s(0) == "people" && !s(2).is_empty() {
                return ("Profil consulte", format!("{} (id {})", s(1), s(2)));
            }
            if seg.len() == 1 && handle(s(0)) && host.ends_with("facebook.com")
                && !reserved(&["home.php", "watch", "marketplace", "gaming", "login", "login.php", "friends", "notifications", "settings", "search", "help", "policies", "privacy", "events", "pages", "reel", "stories", "photo.php", "photo", "recover", "checkpoint", "bookmarks", "saved", "memories", "dialog", "sharer", "plugins", "tr", "ajax", "x",
                    "oidc", "connect", "v2.0", "sharer.php", "l.php", "business", "ads", "adsmanager", "messages", "groups", "pages", "reels", "live", "fundraisers", "games", "media", "permalink.php", "story.php", "video.php", "watch.php", "legal", "terms", "cookies", "careers", "logout.php", "reg", "r.php", "two_step_verification", "confirmemail.php", "notes", "places", "offers", "jobs", "hashtag", "search.php", "privacy_center", "accountscenter", "me"])
            {
                return ("Profil consulte", s(0).to_string());
            }
        }
        "instagram" => {
            if s(0) == "direct" && s(1) == "t" && !s(2).is_empty() {
                return ("Conversation", s(2).to_string());
            }
            if matches!(s(0), "p" | "reel" | "reels" | "tv") && !s(1).is_empty() {
                return ("Publication", s(1).to_string());
            }
            if s(0) == "stories" && !s(1).is_empty() {
                return ("Profil consulte", format!("@{}", s(1)));
            }
            if handle(s(0)) && host.ends_with("instagram.com")
                && !reserved(&["explore", "accounts", "direct", "about", "legal", "developer", "web", "api", "challenge", "emails", "graphql", "ajax", "static", "data", "privacy", "session", "oauth"])
            {
                return ("Profil consulte", format!("@{}", s(0)));
            }
        }
        "x" => {
            if s(0) == "messages" && !s(1).is_empty() {
                return ("Conversation", s(1).to_string());
            }
            if s(1) == "status" && !s(2).is_empty() {
                return ("Publication", format!("@{} / {}", s(0), s(2)));
            }
            if handle(s(0)) && !host.contains("twimg") && host != "t.co"
                && !reserved(&["home", "explore", "notifications", "messages", "i", "search", "settings", "login", "logout", "compose", "intent", "share", "hashtag", "account", "tos", "privacy", "signup", "jobs"])
            {
                return ("Profil consulte", format!("@{}", s(0)));
            }
        }
        "tiktok" => {
            if let Some(u) = s(0).strip_prefix('@') {
                return if s(1) == "video" && !s(2).is_empty() { ("Publication", format!("@{u} / {}", s(2))) } else { ("Profil consulte", format!("@{u}")) };
            }
            if s(0) == "messages" {
                return ("Messagerie ouverte", "tiktok.com/messages".into());
            }
        }
        "snapchat" => {
            if s(0) == "add" && !s(1).is_empty() {
                return ("Contact ajoute (lien add)", s(1).to_string());
            }
            if let Some(u) = s(0).strip_prefix('@') {
                return ("Profil consulte", format!("@{u}"));
            }
            if host.starts_with("story.") && s(0) == "u" && !s(1).is_empty() || s(0) == "u" && !s(1).is_empty() {
                return ("Profil consulte", s(1).to_string());
            }
            if host.starts_with("web.") && !s(0).is_empty() && s(0).len() >= 16 {
                return ("Conversation", s(0).to_string());
            }
        }
        "discord" => {
            if host == "discord.gg" && !s(0).is_empty() || s(0) == "invite" && !s(1).is_empty() {
                return ("Invitation serveur", if host == "discord.gg" { s(0) } else { s(1) }.to_string());
            }
            if s(0) == "channels" && s(1) == "@me" && !s(2).is_empty() {
                return ("Conversation privee", s(2).to_string());
            }
            if s(0) == "channels" && !s(1).is_empty() && s(1) != "@me" {
                return ("Serveur / salon", if s(2).is_empty() { s(1).to_string() } else { format!("{} / {}", s(1), s(2)) });
            }
            if s(0) == "users" && !s(1).is_empty() {
                return ("Profil consulte", s(1).to_string());
            }
            if host.starts_with("cdn.") || host.starts_with("media.") {
                if s(0) == "attachments" && !s(1).is_empty() {
                    return ("Fichier partage (piece jointe)", seg.last().cloned().unwrap_or_default());
                }
            }
        }
        "whatsapp" => {
            if host == "wa.me" && !s(0).is_empty() {
                return ("Contact (numero)", format!("+{}", s(0).trim_start_matches('+')));
            }
            if let Some(p) = param(&query, "phone") {
                return ("Contact (numero)", format!("+{}", p.trim_start_matches("%2B").trim_start_matches('+')));
            }
            if host == "chat.whatsapp.com" && !s(0).is_empty() {
                return ("Invitation groupe", s(0).to_string());
            }
        }
        "telegram" => {
            if (host == "t.me" || host == "telegram.me") && !s(0).is_empty() {
                if s(0) == "joinchat" || s(0).starts_with('+') {
                    return ("Invitation groupe", seg.join("/"));
                }
                // t.me/s/<canal> : aperçu web du canal
                let ch = if s(0) == "s" && !s(1).is_empty() { s(1) } else { s(0) };
                return ("Profil / canal", format!("@{ch}"));
            }
            if host.starts_with("web.") && !frag.is_empty() {
                let f = frag.trim_start_matches('/');
                return ("Conversation", if let Some(u) = f.strip_prefix('@') { format!("@{u}") } else { f.to_string() });
            }
        }
        "linkedin" => {
            if s(0) == "in" && !s(1).is_empty() {
                return ("Profil consulte", s(1).to_string());
            }
            if s(0) == "messaging" && s(1) == "thread" && !s(2).is_empty() {
                return ("Conversation", s(2).to_string());
            }
            if s(0) == "company" && !s(1).is_empty() {
                return ("Entreprise", s(1).to_string());
            }
        }
        "reddit" => {
            if matches!(s(0), "user" | "u") && !s(1).is_empty() {
                return ("Profil consulte", format!("u/{}", s(1)));
            }
            if s(0) == "r" && !s(1).is_empty() {
                return ("Communaute", format!("r/{}", s(1)));
            }
            if s(0) == "message" {
                return ("Messagerie ouverte", "reddit.com/message".into());
            }
        }
        _ => {}
    }
    page()
}

/// Valeur d'un cookie d'identifiant : `twid` (« u%3D123 ») → « 123 ».
fn cookie_value(name: &str, v: &str) -> String {
    if v.starts_with('[') {
        return v.to_string(); // valeur chiffrée (Chromium) : seule la présence est attestée
    }
    if name == "twid" {
        return v.replace("u%3D", "").replace("u=", "");
    }
    v.to_string()
}

#[derive(Default)]
struct Agg {
    n: i64,
    first: Option<i64>,
    last: Option<i64>,
    browsers: BTreeSet<String>,
    detail: String,
    url: String,
}

fn text(r: &Row, cols: &[&str]) -> String {
    cols.iter().find_map(|c| r.get(c).map(|v| v.as_search()).filter(|v| !v.is_empty())).unwrap_or_default()
}

/// Éléments d'une application (`key` de `SOCIAL_APPS`) sur toutes les sources.
pub fn build_social_app(arts: &[Artifact], key: &str) -> Vec<Row> {
    let Some(app) = SOCIAL_APPS.iter().find(|a| a.0 == key) else { return vec![] };
    let mut agg: BTreeMap<(&'static str, String), Agg> = BTreeMap::new();
    let mut add = |el: &'static str, val: String, detail: String, date: Option<i64>, browser: &str, url: &str| {
        if val.is_empty() {
            return;
        }
        let a = agg.entry((el, val)).or_default();
        a.n += 1;
        if let Some(d) = date {
            a.first = Some(a.first.map_or(d, |f: i64| f.min(d)));
            if a.last.is_none_or(|l| d >= l) {
                a.last = Some(d);
                if !detail.is_empty() {
                    a.detail = detail.clone();
                }
            }
        }
        if a.detail.is_empty() {
            a.detail = detail;
        }
        if a.url.is_empty() {
            a.url = url.to_string();
        }
        a.browsers.insert(browser.to_string());
    };
    for art in arts {
        let browser = crate::views::browser_label(art);
        for cat in &art.categories {
            let cols = &cat.columns;
            let has = |c: &str| cols.iter().any(|x| x == c);
            let is_cookie = cat.name.starts_with("Cookies") && has("Nom");
            let is_idb = cat.name == crate::indexeddb::IDB_CATEGORY;
            let is_login = has("Nom utilisateur") || cat.name.starts_with("Identifiants");
            let is_dl = cat.name.starts_with("Telechargements") || cat.name == crate::zone::ZONE_CATEGORY;
            for r in &cat.rows {
                let date = crate::views::row_first_time(r, cols);
                if is_cookie {
                    let host = text(r, &["Hote"]);
                    if app_of(&host).map(|a| a.0) != Some(key) {
                        continue;
                    }
                    let name = text(r, &["Nom"]);
                    if let Some((_, meaning)) = app.3.iter().find(|(n, _)| *n == name) {
                        let v = cookie_value(&name, &text(r, &["Valeur", "Valeur / chiffrement"]));
                        let el = if meaning.starts_with("Compte") { "Compte connecte (cookie)" } else { "Session ouverte (cookie)" };
                        let val = if v.starts_with('[') || v.is_empty() || !meaning.starts_with("Compte") { format!("{name} @ {host}") } else { v };
                        add(el, val, meaning.to_string(), date, &browser, &host);
                    }
                    continue;
                }
                if is_idb {
                    let origin = text(r, &["Origine"]);
                    if app_of(&crate::views::host_of(&origin)).map(|a| a.0) != Some(key) {
                        continue;
                    }
                    let (t, v) = (text(r, &["Type"]), text(r, &["Valeur"]));
                    let el = match t.as_str() {
                        "Telephone / compte" => "Contact (numero / compte)",
                        "Email" => "Email (IndexedDB)",
                        "Texte" => "Texte (IndexedDB)",
                        _ => "URL (IndexedDB)",
                    };
                    let n: i64 = r.get("Occurrences").and_then(|c| c.as_search().parse().ok()).unwrap_or(1);
                    add(el, v, format!("{n} occurrence(s) dans la base"), date, &browser, &origin);
                    continue;
                }
                if is_login {
                    let origin = text(r, &["URL origine", "Hote", "Realm"]);
                    if app_of(&crate::views::host_of(&origin)).map(|a| a.0) == Some(key) {
                        let user = text(r, &["Nom utilisateur"]);
                        let val = if user.is_empty() { format!("(identifiant enregistre) {origin}") } else { user };
                        add("Identifiant enregistre", val, origin.clone(), date, &browser, &origin);
                    }
                    continue;
                }
                if is_dl {
                    let url = text(r, &["URL", "URL onglet", "Page d'origine"]);
                    let refr = text(r, &["Page d'origine", "URL onglet"]);
                    let hit = [&url, &refr].iter().any(|u| app_of(&crate::views::host_of(u)).map(|a| a.0) == Some(key));
                    if hit {
                        let file = text(r, &["Fichier", "Fichier cible"]);
                        let name = file.rsplit(['/', '\\']).next().unwrap_or(&file).to_string();
                        add("Fichier telecharge / recu", name, file.clone(), date, &browser, &url);
                    }
                    continue;
                }
                for ucol in ["URL", "URL onglet"] {
                    let url = r.get(ucol).map(|c| c.as_search()).unwrap_or_default();
                    if url.is_empty() || app_of(&crate::views::host_of(&url)).map(|a| a.0) != Some(key) {
                        continue;
                    }
                    let (el, val) = classify(key, &url);
                    add(el, val, text(r, &["Titre"]), date, &browser, &url);
                }
            }
        }
    }
    const ORDER: &[&str] = &[
        "Compte connecte (cookie)", "Identifiant enregistre", "Session ouverte (cookie)", "Contact (numero)",
        "Contact (numero / compte)", "Contact ajoute (lien add)", "Email (IndexedDB)", "Profil consulte", "Profil / canal",
        "Conversation", "Conversation privee", "Messagerie ouverte", "Groupe", "Invitation groupe", "Serveur / salon",
        "Invitation serveur", "Communaute", "Entreprise", "Publication", "Annonce Marketplace",
        "Fichier partage (piece jointe)", "Fichier telecharge / recu", "Texte (IndexedDB)", "URL (IndexedDB)", "Page visitee",
    ];
    let rank = |e: &str| ORDER.iter().position(|o| *o == e).unwrap_or(ORDER.len());
    let mut rows: Vec<((&'static str, String), Agg)> = agg.into_iter().collect();
    rows.sort_by(|a, b| rank(a.0 .0).cmp(&rank(b.0 .0)).then(b.1.last.cmp(&a.1.last)));
    rows.into_iter()
        .map(|((el, val), a)| {
            let mut r = Row::new();
            r.set("Element", Cell::text(el));
            r.set("Valeur", Cell::text(val));
            r.set("Detail", Cell::text(a.detail));
            r.set("Occurrences", Cell::Int(a.n));
            r.set("Premiere date", Cell::opt_time(a.first));
            r.set("Derniere date", Cell::opt_time(a.last));
            r.set("Navigateurs", Cell::text(a.browsers.into_iter().collect::<Vec<_>>().join(", ")));
            r.set("URL (exemple)", Cell::text(a.url));
            r
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classement_des_urls() {
        assert_eq!(classify("facebook", "https://www.facebook.com/profile.php?id=1000123"), ("Profil consulte", "id 1000123".into()));
        assert_eq!(classify("facebook", "https://www.facebook.com/jean.dupont"), ("Profil consulte", "jean.dupont".into()));
        assert_eq!(classify("facebook", "https://www.facebook.com/messages/t/555"), ("Conversation", "555".into()));
        assert_eq!(classify("facebook", "https://www.messenger.com/t/777/"), ("Conversation", "777".into()));
        assert_eq!(classify("facebook", "https://www.facebook.com/watch/?v=1").0, "Page visitee");
        assert_eq!(classify("facebook", "https://www.facebook.com/oidc/?app_id=1").0, "Page visitee");
        assert_eq!(classify("whatsapp", "https://wa.me/33612345678"), ("Contact (numero)", "+33612345678".into()));
        assert_eq!(classify("whatsapp", "https://api.whatsapp.com/send?phone=33600000000&text=x"), ("Contact (numero)", "+33600000000".into()));
        assert_eq!(classify("whatsapp", "https://chat.whatsapp.com/AbCdEf"), ("Invitation groupe", "AbCdEf".into()));
        assert_eq!(classify("discord", "https://discord.com/channels/@me/123"), ("Conversation privee", "123".into()));
        assert_eq!(classify("discord", "https://discord.com/channels/9/8"), ("Serveur / salon", "9 / 8".into()));
        assert_eq!(classify("discord", "https://discord.gg/xyz"), ("Invitation serveur", "xyz".into()));
        assert_eq!(classify("snapchat", "https://www.snapchat.com/add/kevin_33"), ("Contact ajoute (lien add)", "kevin_33".into()));
        assert_eq!(classify("instagram", "https://www.instagram.com/direct/t/4455/"), ("Conversation", "4455".into()));
        assert_eq!(classify("instagram", "https://www.instagram.com/marie.x/"), ("Profil consulte", "@marie.x".into()));
        assert_eq!(classify("telegram", "https://t.me/canal_info"), ("Profil / canal", "@canal_info".into()));
        assert_eq!(classify("telegram", "https://web.telegram.org/k/#@ami"), ("Conversation", "@ami".into()));
        assert_eq!(classify("x", "https://x.com/someone/status/42"), ("Publication", "@someone / 42".into()));
        assert_eq!(classify("telegram", "https://t.me/s/canal_info"), ("Profil / canal", "@canal_info".into()));
        assert_eq!(classify("discord", "https://discord.com/channels/@me").0, "Page visitee");
    }

    #[test]
    fn agregation_cookie_et_idb() {
        use crate::model::Category;
        let mut ck = Row::new();
        ck.set("Hote", Cell::text(".facebook.com"));
        ck.set("Nom", Cell::text("c_user"));
        ck.set("Valeur", Cell::text("1000999"));
        ck.set("Dernier acces", Cell::Time(1_700_000_000_000));
        let mut v1 = Row::new();
        v1.set("URL", Cell::text("https://www.facebook.com/profile.php?id=42"));
        v1.set("Titre", Cell::text("Jean Dupont | Facebook"));
        v1.set("Date visite", Cell::Time(1_700_000_100_000));
        let v2 = v1.clone();
        let mut idb = Row::new();
        idb.set("Origine", Cell::text("https://web.whatsapp.com"));
        idb.set("Type", Cell::text("Telephone / compte"));
        idb.set("Valeur", Cell::text("33612345678@c.us"));
        let art = Artifact {
            evidence: "e".into(), path: "/p".into(), sha256: String::new(), browser: "Firefox".into(), kind: String::new(), notes: vec![],
            categories: vec![
                Category::new("Cookies", &["Hote", "Nom", "Valeur", "Dernier acces"], vec![ck]),
                Category::new("Visites", &["URL", "Titre", "Date visite"], vec![v1, v2]),
                Category::new(crate::indexeddb::IDB_CATEGORY, crate::indexeddb::IDB_COLUMNS, vec![idb]),
            ],
        };
        let fb = build_social_app(std::slice::from_ref(&art), "facebook");
        assert_eq!(fb[0].get("Element").unwrap().as_search(), "Compte connecte (cookie)");
        assert_eq!(fb[0].get("Valeur").unwrap().as_search(), "1000999");
        let p = fb.iter().find(|r| r.get("Valeur").unwrap().as_search() == "id 42").unwrap();
        assert_eq!(p.get("Occurrences").unwrap().as_search(), "2");
        assert_eq!(p.get("Detail").unwrap().as_search(), "Jean Dupont | Facebook");
        let wa = build_social_app(&[art], "whatsapp");
        assert_eq!(wa[0].get("Element").unwrap().as_search(), "Contact (numero / compte)");
    }
}
