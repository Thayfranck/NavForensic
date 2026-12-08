//! Traces qui survivent souvent à « Effacer l'historique » : engagement et
//! lecture de médias par site (Chromium `Preferences`), prédicteur de saisie
//! (`Network Action Predictor`), saisies de la barre d'adresse Firefox
//! (`moz_inputhistory`), autorisations (`permissions.sqlite`) et sites HTTPS
//! mémorisés (`SiteSecurityServiceState.txt`).

use crate::db::ReadOnlyDb;
use crate::model::{Category, Cell, Row};
use crate::time::{from_unix_ms, from_webkit};
use std::path::Path;

type R<T> = Result<T, String>;

/// Origine « https://site:443,* » des réglages de contenu Chromium → « https://site:443 ».
fn origin(key: &str) -> String {
    key.split(',').next().unwrap_or(key).to_string()
}

fn webkit_val(v: Option<&serde_json::Value>) -> Option<i64> {
    let v = v?;
    let us = v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse::<f64>().ok()))?;
    from_webkit(us as i64)
}

/// Engagement et lecture de médias par site, depuis `Preferences` (JSON déjà lu).
pub fn chromium_site_traces(prefs: &serde_json::Value) -> Vec<Category> {
    let ex = &prefs["profile"]["content_settings"]["exceptions"];
    let mut cats = Vec::new();
    let mut eng = Vec::new();
    if let Some(m) = ex["site_engagement"].as_object() {
        for (k, v) in m {
            let s = &v["setting"];
            let mut r = Row::new();
            r.set("Origine", Cell::text(origin(k)));
            r.set("Score", Cell::text(format!("{:.1}", s["rawScore"].as_f64().unwrap_or(0.0))));
            r.set("Dernier engagement", Cell::opt_time(webkit_val(s.get("lastEngagementTime"))));
            r.set("Derniere modification", Cell::opt_time(webkit_val(v.get("last_modified"))));
            eng.push(r);
        }
    }
    if !eng.is_empty() {
        cats.push(Category::new(
            "Engagement par site (persiste apres effacement)",
            &["Origine", "Score", "Dernier engagement", "Derniere modification"],
            eng,
        ));
    }
    let mut media = Vec::new();
    if let Some(m) = ex["media_engagement"].as_object() {
        for (k, v) in m {
            let s = &v["setting"];
            let mut r = Row::new();
            r.set("Origine", Cell::text(origin(k)));
            r.set("Visites", Cell::opt_int(s["visits"].as_i64()));
            r.set("Lectures", Cell::opt_int(s["mediaPlaybacks"].as_i64()));
            r.set("Derniere lecture", Cell::opt_time(webkit_val(s.get("lastMediaPlaybackTime"))));
            media.push(r);
        }
    }
    if !media.is_empty() {
        cats.push(Category::new("Lecture de medias par site", &["Origine", "Visites", "Lectures", "Derniere lecture"], media));
    }
    cats
}

pub fn is_predictor(db: &ReadOnlyDb) -> bool {
    db.table_names().contains("network_action_predictor")
}

/// Texte tapé dans la barre d'adresse et URL finalement choisie (Chromium).
pub fn chromium_predictor(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let mut st = db
        .conn
        .prepare("SELECT user_text, url, number_of_hits, number_of_misses FROM network_action_predictor ORDER BY number_of_hits DESC")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            let mut x = Row::new();
            x.set("Texte saisi", Cell::opt_text(r.get(0)?));
            x.set("URL", Cell::opt_text(r.get(1)?));
            x.set("Choisie", Cell::opt_int(r.get(2)?));
            x.set("Ignoree", Cell::opt_int(r.get(3)?));
            Ok(x)
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    Ok(vec![Category::new("Saisies barre d'adresse (predicteur)", &["Texte saisi", "URL", "Choisie", "Ignoree"], rows)])
}

/// `moz_inputhistory` : début de saisie et page ouverte (Firefox).
pub fn firefox_inputhistory(db: &ReadOnlyDb) -> Option<Category> {
    if !db.table_names().contains("moz_inputhistory") {
        return None;
    }
    let mut st = db
        .conn
        .prepare(
            "SELECT i.input, p.url, p.title, i.use_count, p.last_visit_date FROM moz_inputhistory i \
             JOIN moz_places p ON p.id = i.place_id ORDER BY i.use_count DESC",
        )
        .ok()?;
    let rows: Vec<Row> = st
        .query_map([], |r| {
            let mut x = Row::new();
            x.set("Texte saisi", Cell::opt_text(r.get(0)?));
            x.set("URL", Cell::opt_text(r.get(1)?));
            x.set("Titre", Cell::opt_text(r.get(2)?));
            x.set("Utilisation", Cell::text(format!("{:.2}", r.get::<_, Option<f64>>(3)?.unwrap_or(0.0))));
            x.set("Derniere visite", Cell::opt_time(r.get::<_, Option<i64>>(4)?.and_then(crate::time::from_prtime)));
            Ok(x)
        })
        .ok()?
        .flatten()
        .collect();
    (!rows.is_empty()).then(|| {
        Category::new("Saisies barre d'adresse (inputhistory)", &["Texte saisi", "URL", "Titre", "Utilisation", "Derniere visite"], rows)
    })
}

pub fn is_permissions(db: &ReadOnlyDb) -> bool {
    db.table_names().contains("moz_perms")
}

/// Autorisations accordées ou refusées par site (Firefox `permissions.sqlite`).
pub fn firefox_permissions(db: &ReadOnlyDb) -> R<Vec<Category>> {
    let mut st = db
        .conn
        .prepare("SELECT origin, type, permission, modificationTime FROM moz_perms ORDER BY modificationTime DESC")
        .map_err(|e| e.to_string())?;
    let rows = st
        .query_map([], |r| {
            let mut x = Row::new();
            x.set("Origine", Cell::opt_text(r.get(0)?));
            x.set("Autorisation", Cell::opt_text(r.get(1)?));
            let v: Option<i64> = r.get(2)?;
            x.set("Decision", Cell::text(match v {
                Some(1) => "Autorisee",
                Some(2) => "Bloquee",
                Some(3) => "Demander",
                _ => "?",
            }));
            x.set("Date", Cell::opt_time(r.get::<_, Option<i64>>(3)?.and_then(from_unix_ms)));
            Ok(x)
        })
        .map_err(|e| e.to_string())?
        .flatten()
        .collect();
    Ok(vec![Category::new("Autorisations par site", &["Origine", "Autorisation", "Decision", "Date"], rows)])
}

fn hsts_row(host: &str, kind: &str, score: Option<i64>, day: Option<i64>) -> Row {
    let mut x = Row::new();
    x.set("Hote", Cell::text(host));
    x.set("Type", Cell::text(kind));
    x.set("Score (visites)", Cell::opt_int(score));
    x.set("Dernier acces", Cell::opt_time(day.filter(|&d| d > 0).and_then(|d| from_unix_ms(d * 86_400_000))));
    x
}

/// `SiteSecurityServiceState.bin` (Firefox récent) : entrées de 286 octets —
/// somme de contrôle u16, score u16, jour du dernier accès u16 (gros-boutistes),
/// hôte sur 256 octets, valeur « expiration,état,sous-domaines » sur 24 octets.
fn hsts_bin(d: &[u8]) -> Vec<Row> {
    let be = |c: &[u8], i: usize| u16::from_be_bytes([c[i], c[i + 1]]) as i64;
    d.chunks_exact(286)
        .filter_map(|c| {
            let host = String::from_utf8_lossy(&c[6..262]).trim_end_matches('\0').to_string();
            (!host.is_empty() && host.is_ascii()).then(|| hsts_row(&host, "HSTS", Some(be(c, 2)), Some(be(c, 4))))
        })
        .collect()
}

/// `SiteSecurityServiceState.txt` : « hôte:HSTS\tscore\tjour\texpiration,... » ; `.bin` récent.
pub fn firefox_hsts(path: &Path) -> R<Vec<Category>> {
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let cols = &["Hote", "Type", "Score (visites)", "Dernier acces"];
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin")) {
        return Ok(vec![Category::new("Sites HTTPS memorises (HSTS)", cols, hsts_bin(&data))]);
    }
    let txt = String::from_utf8_lossy(&data);
    let mut rows = Vec::new();
    for line in txt.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        let Some((host, kind)) = f.first().and_then(|h| h.rsplit_once(':')) else { continue };
        let day = f.get(2).and_then(|d| d.trim().parse::<i64>().ok());
        rows.push(hsts_row(host, kind, f.get(1).and_then(|s| s.trim().parse().ok()), day));
    }
    Ok(vec![Category::new("Sites HTTPS memorises (HSTS)", cols, rows)])
}

// --- Réglages d'effacement et navigation privée ------------------------------------

pub const CLEAR_CATEGORY: &str = "Effacement et navigation privee (reglages)";
// « Date » = date d'un effacement (chronologie) ; « Date fichier » = date de prefs.js, sans en être un.
pub const CLEAR_COLUMNS: &[&str] = &["Reglage", "Valeur", "Signification", "Date", "Date fichier"];

fn clear_row(key: &str, value: String, meaning: String, date: Option<i64>) -> Row {
    let mut r = Row::new();
    r.set("Reglage", Cell::text(key));
    r.set("Valeur", Cell::text(value));
    r.set("Signification", Cell::text(meaning));
    r.set("Date", Cell::opt_time(date));
    r
}

/// Élément effacé désigné par la fin d'un nom de réglage (Chromium et Firefox).
fn cleared_item(name: &str) -> Option<&'static str> {
    let n = name.rsplit('.').next().unwrap_or(name).to_ascii_lowercase();
    let n = n.trim_end_matches("_basic");
    Some(match n {
        "browsing_history" | "history" | "browsinghistoryanddownloads" | "historyformdataanddownloads" => "historique de navigation",
        "download_history" | "downloads" => "historique des telechargements",
        "cookies" | "cookiesandstorage" | "offlineapps" => "cookies et donnees de sites",
        "cache" => "images et fichiers en cache",
        "form_data" | "formdata" => "saisie automatique / formulaires",
        "passwords" => "mots de passe",
        "site_settings" | "sitesettings" => "parametres des sites",
        "hosted_apps_data" => "donnees d'applications hebergees",
        "sessions" => "sessions ouvertes (connexions actives)",
        _ => return None,
    })
}

fn chrome_period(v: i64) -> &'static str {
    match v {
        0 => "Derniere heure",
        1 => "Dernieres 24 heures",
        2 => "7 derniers jours",
        3 => "4 dernieres semaines",
        4 => "Depuis toujours",
        5 => "Plus de 30 jours",
        6 => "15 dernieres minutes",
        _ => "?",
    }
}

/// Date du dernier « Effacer les données de navigation » et réglages de la fenêtre
/// d'effacement (`browser.*clear*`), cookies effacés à la fermeture, historique désactivé.
pub fn chromium_clear_settings(prefs: &serde_json::Value) -> Option<Category> {
    fn walk(path: &str, v: &serde_json::Value, out: &mut Vec<Row>) {
        match v {
            serde_json::Value::Object(m) => m.iter().for_each(|(k, x)| walk(&format!("{path}.{k}"), x, out)),
            _ if !path.contains("clear") || path.ends_with("last_clear_browsing_data_time") => {}
            serde_json::Value::Bool(b) => {
                let meaning = match cleared_item(path) {
                    Some(item) => format!("Fenetre d'effacement : {item} {}", if *b { "coche" } else { "non coche" }),
                    None => String::new(),
                };
                out.push(clear_row(path, b.to_string(), meaning, None));
            }
            serde_json::Value::Number(n) if path.contains("time_period") => {
                let p = n.as_i64().map_or("?", chrome_period);
                out.push(clear_row(path, n.to_string(), format!("Periode choisie dans la fenetre d'effacement : {p}"), None));
            }
            serde_json::Value::Number(_) | serde_json::Value::String(_) => out.push(clear_row(path, v.to_string(), String::new(), None)),
            _ => {}
        }
    }
    let mut rows = Vec::new();
    let last = prefs.pointer("/browser/last_clear_browsing_data_time");
    if let Some(ms) = webkit_val(last) {
        let raw = last.map(|v| v.to_string()).unwrap_or_default();
        rows.push(clear_row("browser.last_clear_browsing_data_time", raw, "Dernier « Effacer les donnees de navigation »".into(), Some(ms)));
    }
    walk("browser", &prefs["browser"], &mut rows);
    match prefs.pointer("/profile/default_content_setting_values/cookies").and_then(|v| v.as_i64()) {
        Some(4) => rows.push(clear_row("profile.default_content_setting_values.cookies", "4".into(), "Cookies et donnees de sites effaces a chaque fermeture".into(), None)),
        Some(2) => rows.push(clear_row("profile.default_content_setting_values.cookies", "2".into(), "Cookies bloques".into(), None)),
        _ => {}
    }
    if prefs.pointer("/history/saving_disabled").and_then(|v| v.as_bool()) == Some(true) {
        rows.push(clear_row("history.saving_disabled", "true".into(), "Historique de navigation non enregistre".into(), None));
    }
    (!rows.is_empty()).then(|| Category::new(CLEAR_CATEGORY, CLEAR_COLUMNS, rows))
}

/// Réglages d'effacement et de navigation privée de Firefox (`prefs.js` du profil).
/// prefs.js ne contient que les valeurs modifiées : un réglage absent garde sa valeur par défaut.
pub fn firefox_clear_settings(prefs_js: &Path) -> Option<Category> {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r#"^\s*user_pref\("([^"]+)",\s*(.*)\);\s*$"#).unwrap());
    let text = std::fs::read_to_string(prefs_js).ok()?;
    let mut rows = Vec::new();
    for c in text.lines().filter_map(|l| re.captures(l)) {
        let (name, val) = (&c[1], c[2].trim().trim_matches('"'));
        let on = val == "true";
        let meaning = if name == "privacy.sanitize.sanitizeOnShutdown" {
            if on { "Effacement automatique a la fermeture de Firefox".into() } else { "Pas d'effacement automatique a la fermeture".into() }
        } else if name.starts_with("privacy.clearOnShutdown") {
            cleared_item(name).map_or(String::new(), |i| format!("A la fermeture : {i} {}", if on { "efface" } else { "conserve" }))
        } else if name.starts_with("privacy.cpd.") || name.starts_with("privacy.clearHistory.") {
            cleared_item(name).map_or(String::new(), |i| format!("Fenetre « Effacer l'historique recent » : {i} {}", if on { "coche" } else { "non coche" }))
        } else if name == "privacy.sanitize.timeSpan" || name == "privacy.clearHistory.timeSpan" {
            let p = match val { "0" => "Tout", "1" => "Derniere heure", "2" => "2 dernieres heures", "3" => "4 dernieres heures", "4" => "Aujourd'hui", "5" => "5 dernieres minutes", "6" => "24 dernieres heures", _ => "?" };
            format!("Periode choisie dans la fenetre d'effacement : {p}")
        } else if name.starts_with("privacy.sanitize.") {
            String::new()
        } else {
            match (name, val) {
                ("browser.privatebrowsing.autostart", "true") => "Toujours en navigation privee : aucun historique conserve".into(),
                ("places.history.enabled", "false") => "Historique desactive (« Ne jamais conserver l'historique »)".into(),
                ("privacy.history.custom", "true") => "Parametres d'historique personnalises".into(),
                ("browser.formfill.enable", "false") => "Saisies de formulaires non conservees".into(),
                ("signon.rememberSignons", "false") => "Mots de passe non enregistres".into(),
                ("network.cookie.lifetimePolicy", "2") => "Cookies supprimes a la fermeture".into(),
                _ => continue,
            }
        };
        rows.push(clear_row(name, val.to_string(), meaning, None));
    }
    if rows.is_empty() {
        return None;
    }
    let mtime = std::fs::metadata(prefs_js).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
    let mut f = clear_row(
        "prefs.js",
        String::new(),
        "Dernier enregistrement des preferences, souvent la fermeture de Firefox. Reglage absent = valeur par defaut.".into(),
        None,
    );
    f.set("Date fichier", Cell::opt_time(mtime.and_then(|d| crate::time::from_unix_ms(d.as_millis() as i64))));
    rows.push(f);
    Some(Category::new(CLEAR_CATEGORY, CLEAR_COLUMNS, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn engagement_et_medias() {
        let p = serde_json::json!({"profile": {"content_settings": {"exceptions": {
            "site_engagement": {"https://exemple.fr:443,*": {"last_modified": "13300000000000000",
                "setting": {"rawScore": 12.5, "lastEngagementTime": 13300000000000000.0}}},
            "media_engagement": {"https://video.fr:443,*": {"setting": {"visits": 3, "mediaPlaybacks": 2,
                "lastMediaPlaybackTime": 13300000000000000.0}}}
        }}}});
        let c = chromium_site_traces(&p);
        assert_eq!(c.len(), 2);
        let r = &c[0].rows[0];
        assert_eq!(r.get("Origine").unwrap().as_search(), "https://exemple.fr:443");
        assert_eq!(r.get("Score").unwrap().as_search(), "12.5");
        // 13300000000000000 µs depuis 1601 = 2022-06-14 ~ (ms Unix 1655526400000)
        assert_eq!(r.get("Dernier engagement").unwrap().time_ms(), from_webkit(13_300_000_000_000_000));
        assert_eq!(c[1].rows[0].get("Lectures").unwrap().as_search(), "2");
    }

    #[test]
    fn hsts_texte() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("SiteSecurityServiceState.txt");
        std::fs::write(&p, "www.exemple.fr:HSTS\t5\t19700\t1800000000000,1,0\n").unwrap();
        let c = firefox_hsts(&p).unwrap();
        let r = &c[0].rows[0];
        assert_eq!(r.get("Hote").unwrap().as_search(), "www.exemple.fr");
        assert_eq!(r.get("Dernier acces").unwrap().time_ms(), Some(19700 * 86_400_000));
    }

    #[test]
    fn hsts_binaire() {
        let mut e = vec![0x24, 0x49, 0x00, 0x14, 0x51, 0x36];
        let mut host = b"www.exemple.fr".to_vec();
        host.resize(256, 0);
        e.extend(host);
        let mut val = b"1827225568375,1,0".to_vec();
        val.resize(24, 0);
        e.extend(val);
        e.extend(vec![0u8; 286]); // entrée vide ignorée
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("SiteSecurityServiceState.bin");
        std::fs::write(&p, e).unwrap();
        let rows = &firefox_hsts(&p).unwrap()[0].rows;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].get("Hote").unwrap().as_search(), "www.exemple.fr");
        assert_eq!(rows[0].get("Score (visites)").unwrap().as_search(), "20");
        assert_eq!(rows[0].get("Dernier acces").unwrap().time_ms(), Some(0x5136 * 86_400_000));
    }
}
