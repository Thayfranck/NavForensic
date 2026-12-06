//! Ce que l'utilisateur a pu envoyer (uploader) sur Internet. Aucun navigateur
//! ne journalise les envois : on réunit les traces qui en attestent.
//!
//! - **Fort** : dossier ouvert dans le sélecteur de fichiers d'un envoi, par site
//!   (Firefox `content-prefs.sqlite`, `browser.upload.lastDir`, daté) ; dernier
//!   dossier du sélecteur et dossiers accordés aux sites (Chromium `Preferences`).
//! - **Moyen** : pages d'envoi ou d'édition de son propre contenu visitées
//!   (YouTube Studio, TikTok Studio, page d'envoi WeTransfer, VirusTotal…).
//! - **Indice** : liens de partage (WeTransfer, MEGA, Dropbox…, créés ou reçus),
//!   espaces de fichiers personnels, pages génériques « upload ».

use crate::db::ReadOnlyDb;
use crate::model::{Artifact, Category, Cell, Row};
use std::collections::{BTreeMap, BTreeSet};

pub const UPLOAD_DIR_CATEGORY: &str = "Envois de fichiers (dossier choisi par site)";
pub const UPLOAD_DIR_COLUMNS: &[&str] = &["Site", "Dossier", "Date"];
pub const DOWNLOAD_DIR_CATEGORY: &str = "Dossier de telechargement par site";
pub const ZOOM_CATEGORY: &str = "Zoom par site (visite memorisee)";
pub const UPLOADS_COLUMNS: &[&str] = &[
    "Force", "Indice", "Site", "Valeur", "Detail", "Occurrences", "Premiere date", "Derniere date", "Navigateurs", "URL (exemple)",
];

pub fn is_content_prefs(db: &ReadOnlyDb) -> bool {
    let t = db.table_names();
    t.contains("prefs") && t.contains("groups") && t.contains("settings")
}

/// Texte d'une valeur `content-prefs` : UTF-8, sinon Windows-1252 (anciens chemins accentués).
fn pref_text(v: rusqlite::types::Value) -> String {
    use rusqlite::types::Value;
    match v {
        Value::Text(s) => s,
        Value::Blob(b) => String::from_utf8(b.clone()).unwrap_or_else(|_| b.iter().map(|&c| c as char).collect()),
        Value::Integer(i) => i.to_string(),
        Value::Real(f) => f.to_string(),
        Value::Null => String::new(),
    }
}

/// `timestamp` : secondes (réelles) depuis 1970 dans les Firefox récents, ms dans d'autres.
fn pref_time(t: f64) -> Option<i64> {
    let ms = if t > 1e11 { t } else { t * 1000.0 };
    (ms > 946_684_800_000.0).then_some(ms as i64)
}

/// Firefox `content-prefs.sqlite` : dossiers d'envoi et de téléchargement, zoom, par site.
pub fn firefox_content_prefs(db: &ReadOnlyDb) -> Result<Vec<Category>, String> {
    let mut st = db
        .conn
        .prepare(
            "SELECT coalesce(g.name, '(tous sites)'), s.name, p.value, p.timestamp FROM prefs p \
             JOIN settings s ON s.id = p.settingID LEFT JOIN groups g ON g.id = p.groupID ORDER BY p.timestamp DESC",
        )
        .map_err(|e| e.to_string())?;
    let (mut up, mut down, mut zoom) = (Vec::new(), Vec::new(), Vec::new());
    let rows = st
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, rusqlite::types::Value>(2)?, r.get::<_, Option<f64>>(3)?))
        })
        .map_err(|e| e.to_string())?;
    for (site, setting, value, ts) in rows.flatten() {
        let mut x = Row::new();
        x.set("Site", Cell::text(site));
        x.set("Date", Cell::opt_time(ts.and_then(pref_time)));
        match setting.as_str() {
            "browser.upload.lastDir" => {
                x.set("Dossier", Cell::text(pref_text(value)));
                up.push(x);
            }
            "browser.download.lastDir" => {
                x.set("Dossier", Cell::text(pref_text(value)));
                down.push(x);
            }
            "browser.content.full-zoom" => {
                x.set("Zoom", Cell::text(pref_text(value)));
                zoom.push(x);
            }
            _ => {}
        }
    }
    let mut cats = vec![Category::new(UPLOAD_DIR_CATEGORY, UPLOAD_DIR_COLUMNS, up)];
    if !down.is_empty() {
        cats.push(Category::new(DOWNLOAD_DIR_CATEGORY, &["Site", "Dossier", "Date"], down));
    }
    if !zoom.is_empty() {
        cats.push(Category::new(ZOOM_CATEGORY, &["Site", "Zoom", "Date"], zoom));
    }
    Ok(cats)
}

/// Chemins de fichiers ou dossiers contenus dans une valeur JSON quelconque.
fn json_paths(v: &serde_json::Value, out: &mut Vec<String>) {
    match v {
        serde_json::Value::String(s) if s.len() > 2 && (s.as_bytes().get(1) == Some(&b':') || s.starts_with('/') || s.starts_with("\\\\")) => out.push(s.clone()),
        serde_json::Value::Array(a) => a.iter().for_each(|x| json_paths(x, out)),
        serde_json::Value::Object(m) => m.values().for_each(|x| json_paths(x, out)),
        _ => {}
    }
}

/// Chromium `Preferences` : dernier dossier du sélecteur de fichiers (envoi ou
/// ouverture) et dossiers accordés aux sites (API d'accès aux fichiers).
pub fn chromium_upload_prefs(prefs: &serde_json::Value) -> Option<Category> {
    let mut rows = Vec::new();
    if let Some(d) = prefs["selectfile"]["last_directory"].as_str().filter(|d| !d.is_empty()) {
        let mut x = Row::new();
        x.set("Site", Cell::text("(tous sites : dernier dossier du selecteur de fichiers)"));
        x.set("Dossier", Cell::text(d));
        rows.push(x);
    }
    let ex = &prefs["profile"]["content_settings"]["exceptions"];
    for key in ["file_system_last_picked_directory", "file_system_access_chooser_data", "file_system_access_extended_permission"] {
        if let Some(m) = ex[key].as_object() {
            for (origin, v) in m {
                let mut paths = Vec::new();
                json_paths(&v["setting"], &mut paths);
                let ms = v["last_modified"].as_str().and_then(|s| s.parse::<i64>().ok()).and_then(crate::time::from_webkit);
                for p in paths {
                    let mut x = Row::new();
                    x.set("Site", Cell::text(origin.split(',').next().unwrap_or(origin)));
                    x.set("Dossier", Cell::text(p));
                    x.set("Date", Cell::opt_time(ms));
                    rows.push(x);
                }
            }
        }
    }
    (!rows.is_empty()).then(|| Category::new(UPLOAD_DIR_CATEGORY, UPLOAD_DIR_COLUMNS, rows))
}

/// Page ou lien d'envoi désigné par une URL : (force, indice, valeur).
pub fn classify_url(url: &str) -> Option<(&'static str, &'static str, String)> {
    let host = crate::views::host_of(url);
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let (rest, frag) = rest.split_once('#').unwrap_or((rest, ""));
    let (path_part, query) = rest.split_once('?').unwrap_or((rest, ""));
    let seg: Vec<&str> = path_part.split('/').skip(1).filter(|s| !s.is_empty()).collect();
    let s = |i: usize| seg.get(i).copied().unwrap_or("");
    let on = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    let id = |i: usize| s(i).to_string();
    let page = |label: &'static str| Some(("Moyen", label, host.clone()));
    let link = |label: &'static str, v: String| Some(("Indice", label, v));
    if on("studio.youtube.com") {
        if s(0) == "video" && !s(1).is_empty() {
            return Some(("Moyen", "Video mise en ligne ou editee (YouTube Studio)", id(1)));
        }
        return page("YouTube Studio (gestion de sa chaine)");
    }
    if on("youtube.com") && s(0) == "upload" {
        return page("Page d'envoi de video (YouTube)");
    }
    if on("tiktok.com") && (seg.contains(&"upload") || s(0) == "tiktokstudio") {
        return page("Page d'envoi (TikTok Studio)");
    }
    if on("instagram.com") && s(0) == "create" {
        return page("Creation de publication (Instagram)");
    }
    if (on("x.com") || on("twitter.com")) && s(0) == "compose" {
        return page("Redaction de publication (X)");
    }
    if on("reddit.com") && seg.contains(&"submit") {
        return page("Publication (Reddit)");
    }
    if on("facebook.com") && (seg.contains(&"composer") || s(1) == "create" || s(0) == "reel" && s(1) == "create") {
        return page("Creation de publication (Facebook)");
    }
    if on("github.com") && s(2) == "upload" {
        return Some(("Moyen", "Envoi de fichiers sur un depot (GitHub)", format!("{}/{}", s(0), s(1))));
    }
    if on("gist.github.com") && seg.is_empty() {
        return page("Creation de gist (GitHub)");
    }
    if on("virustotal.com") {
        if seg.contains(&"upload") {
            return page("Fichier soumis a l'analyse (VirusTotal)");
        }
        if s(0) == "gui" && s(1) == "file" && !s(2).is_empty() {
            return link("Fichier analyse (VirusTotal, empreinte)", id(2));
        }
    }
    if on("mail.google.com") && (frag.contains("compose") || query.contains("compose")) {
        return page("Redaction de courriel (Gmail : piece jointe possible)");
    }
    if (on("outlook.live.com") || on("outlook.office.com")) && seg.contains(&"compose") {
        return page("Redaction de courriel (Outlook : piece jointe possible)");
    }
    if on("wetransfer.com") {
        if s(0) == "downloads" && !s(1).is_empty() {
            return link("Lien de transfert WeTransfer (cree ou recu)", id(1));
        }
        if seg.is_empty() {
            return page("Page d'envoi (WeTransfer)");
        }
    }
    if on("we.tl") && !s(0).is_empty() {
        return link("Lien de transfert WeTransfer (cree ou recu)", id(0));
    }
    if on("swisstransfer.com") {
        if s(0) == "d" && !s(1).is_empty() {
            return link("Lien de transfert SwissTransfer (cree ou recu)", id(1));
        }
        if seg.is_empty() {
            return page("Page d'envoi (SwissTransfer)");
        }
    }
    if on("fromsmash.com") || on("grosfichiers.com") || on("filetransfer.io") || on("transfer.sh") || on("uploadnow.io") || on("file.io") {
        return if seg.is_empty() { page("Page d'envoi (service de transfert)") } else { link("Lien de transfert (cree ou recu)", url.to_string()) };
    }
    if on("gofile.io") {
        return if s(0) == "d" { link("Lien de transfert Gofile (cree ou recu)", id(1)) } else { page("Page d'envoi (Gofile)") };
    }
    if on("1fichier.com") {
        return if query.is_empty() || seg.is_empty() && query.is_empty() { page("Page d'envoi (1fichier)") } else { link("Lien 1fichier (cree ou recu)", query.to_string()) };
    }
    if on("mega.nz") || on("mega.io") {
        if s(0) == "fm" {
            return Some(("Indice", "Espace de fichiers personnel (MEGA)", host.clone()));
        }
        if matches!(s(0), "file" | "folder") && !s(1).is_empty() {
            return link("Lien de partage MEGA (cree ou recu)", id(1));
        }
    }
    if on("drive.google.com") {
        if s(0) == "drive" && matches!(s(1), "my-drive" | "folders" | "u" | "recent" | "shared-drives") {
            return Some(("Indice", "Espace de fichiers personnel (Google Drive)", host.clone()));
        }
        if s(0) == "file" && s(1) == "d" && !s(2).is_empty() {
            return link("Fichier Google Drive (partage ou consulte)", id(2));
        }
    }
    if on("dropbox.com") {
        if s(0) == "home" {
            return Some(("Indice", "Espace de fichiers personnel (Dropbox)", host.clone()));
        }
        if s(0) == "request" {
            return page("Demande de fichiers (Dropbox)");
        }
        if matches!(s(0), "s" | "scl" | "sh") {
            return link("Lien de partage Dropbox (cree ou recu)", url.to_string());
        }
    }
    if on("onedrive.live.com") || host.ends_with("-my.sharepoint.com") {
        return Some(("Indice", "Espace de fichiers personnel (OneDrive)", host.clone()));
    }
    if on("1drv.ms") {
        return link("Lien de partage OneDrive (cree ou recu)", url.to_string());
    }
    if on("icloud.com") && s(0) == "iclouddrive" {
        return Some(("Indice", "Espace de fichiers personnel (iCloud Drive)", host.clone()));
    }
    if on("imgur.com") {
        if s(0) == "upload" {
            return page("Page d'envoi d'image (imgur)");
        }
        if s(0) == "a" && !s(1).is_empty() {
            return link("Album imgur (cree ou consulte)", id(1));
        }
    }
    if on("postimages.org") || on("imgbb.com") || on("pixhost.to") {
        return page("Page d'envoi d'image (hebergeur)");
    }
    if on("pastebin.com") || on("paste.ee") || on("justpaste.it") || on("rentry.co") || on("ghostbin.site") {
        return if seg.is_empty() { page("Page de publication de texte (paste)") } else { link("Texte publie ou consulte (paste)", url.to_string()) };
    }
    // Générique : segment « upload(s) » dans le chemin, quel que soit le site.
    if seg.iter().any(|x| matches!(x.to_ascii_lowercase().as_str(), "upload" | "uploads" | "upload.php" | "televerser" | "envoi")) {
        return Some(("Indice", "Page d'envoi (generique)", host.clone()));
    }
    None
}

#[derive(Default)]
struct Agg {
    force: &'static str,
    n: i64,
    first: Option<i64>,
    last: Option<i64>,
    browsers: BTreeSet<String>,
    detail: String,
    url: String,
}

/// Envois de fichiers (uploads) établis ou probables, toutes sources.
pub fn build_uploads(arts: &[Artifact]) -> Vec<Row> {
    let mut agg: BTreeMap<(&'static str, String, String), Agg> = BTreeMap::new();
    let mut add = |force: &'static str, ind: &'static str, site: String, val: String, detail: String, date: Option<i64>, browser: &str, url: &str| {
        let a = agg.entry((ind, site, val)).or_default();
        a.force = force;
        a.n += 1;
        if let Some(d) = date {
            a.first = Some(a.first.map_or(d, |f: i64| f.min(d)));
            if a.last.is_none_or(|l| d >= l) {
                a.last = Some(d);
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
            if cat.name == UPLOAD_DIR_CATEGORY {
                for r in &cat.rows {
                    let site = r.get("Site").map(|c| c.as_search()).unwrap_or_default();
                    let dir = r.get("Dossier").map(|c| c.as_search()).unwrap_or_default();
                    add("Fort", "Dossier ouvert pour un envoi", site, dir, "Selecteur de fichiers (envoi)".into(), r.get("Date").and_then(|c| c.time_ms()), &browser, "");
                }
                continue;
            }
            // Historique, visites, sessions, favoris : pas les cookies, le cache ni IndexedDB.
            if !cols.iter().any(|c| c == "URL") || cat.name.starts_with("Cookies") || cat.name.starts_with("Cache") || cat.name == crate::indexeddb::IDB_CATEGORY {
                continue;
            }
            for r in &cat.rows {
                let url = r.get("URL").map(|c| c.as_search()).unwrap_or_default();
                if url.is_empty() {
                    continue;
                }
                if let Some((force, ind, val)) = classify_url(&url) {
                    let title = r.get("Titre").map(|c| c.as_search()).unwrap_or_default();
                    add(force, ind, crate::views::host_of(&url), val, title, crate::views::row_first_time(r, cols), &browser, &url);
                }
            }
        }
    }
    let rank = |f: &str| match f {
        "Fort" => 0,
        "Moyen" => 1,
        _ => 2,
    };
    let mut rows: Vec<_> = agg.into_iter().collect();
    rows.sort_by(|a, b| rank(a.1.force).cmp(&rank(b.1.force)).then(b.1.last.cmp(&a.1.last)));
    rows.into_iter()
        .map(|((ind, site, val), a)| {
            let mut r = Row::new();
            r.set("Force", Cell::text(a.force));
            r.set("Indice", Cell::text(ind));
            r.set("Site", Cell::text(site));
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
    fn urls_d_envoi() {
        assert_eq!(classify_url("https://studio.youtube.com/video/abc123/edit").unwrap().2, "abc123");
        assert_eq!(classify_url("https://www.tiktok.com/tiktokstudio/upload?from=webapp").unwrap().1, "Page d'envoi (TikTok Studio)");
        assert_eq!(classify_url("https://wetransfer.com/downloads/7f3a/9b2c").unwrap(), ("Indice", "Lien de transfert WeTransfer (cree ou recu)", "7f3a".into()));
        assert_eq!(classify_url("https://wetransfer.com/").unwrap().1, "Page d'envoi (WeTransfer)");
        assert_eq!(classify_url("https://github.com/moi/depot/upload/main").unwrap().2, "moi/depot");
        assert_eq!(classify_url("https://www.virustotal.com/gui/home/upload").unwrap().0, "Moyen");
        assert_eq!(classify_url("https://mail.google.com/mail/u/0/#inbox?compose=new").unwrap().1, "Redaction de courriel (Gmail : piece jointe possible)");
        assert_eq!(classify_url("https://mega.nz/fm/abcd").unwrap().1, "Espace de fichiers personnel (MEGA)");
        assert_eq!(classify_url("https://exemple.fr/admin/upload").unwrap().1, "Page d'envoi (generique)");
        assert!(classify_url("https://www.youtube.com/watch?v=x").is_none());
        assert!(classify_url("https://www.instagram.com/someone/").is_none());
    }

    #[test]
    fn content_prefs_et_preferences() {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("content-prefs.sqlite");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(
            "CREATE TABLE groups (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE settings (id INTEGER PRIMARY KEY, name TEXT NOT NULL);
             CREATE TABLE prefs (id INTEGER PRIMARY KEY, groupID INTEGER, settingID INTEGER NOT NULL, value BLOB, timestamp INTEGER NOT NULL DEFAULT 0);
             INSERT INTO groups VALUES (1, 'www.linkedin.com');
             INSERT INTO settings VALUES (1, 'browser.upload.lastDir'), (2, 'browser.content.full-zoom');
             INSERT INTO prefs VALUES (1, 1, 1, 'G:\\DIPLOMES', 1796464676.682), (2, 1, 2, 1.1, 1796464000);",
        )
        .unwrap();
        drop(c);
        let art = crate::load_artifact(p.to_str().unwrap(), None).unwrap();
        let up = art.categories.iter().find(|c| c.name == UPLOAD_DIR_CATEGORY).unwrap();
        assert_eq!(up.rows[0].get("Dossier").unwrap().as_search(), "G:\\DIPLOMES");
        assert_eq!(up.rows[0].get("Date").unwrap().time_ms(), Some(1_796_464_676_682));
        assert!(art.categories.iter().any(|c| c.name == ZOOM_CATEGORY));
        let rows = build_uploads(&[art]);
        assert_eq!(rows[0].get("Force").unwrap().as_search(), "Fort");
        assert_eq!(rows[0].get("Site").unwrap().as_search(), "www.linkedin.com");

        let prefs = serde_json::json!({"selectfile": {"last_directory": "C:\\Users\\u\\Pictures"},
            "profile": {"content_settings": {"exceptions": {"file_system_last_picked_directory": {
                "https://app.exemple.fr:443,*": {"last_modified": "13380000000000000", "setting": {"default-id": {"path": "C:\\Users\\u\\Projet"}}}}}}}});
        let c = chromium_upload_prefs(&prefs).unwrap();
        assert_eq!(c.rows.len(), 2);
        assert_eq!(c.rows[1].get("Site").unwrap().as_search(), "https://app.exemple.fr:443");
        assert_eq!(c.rows[1].get("Dossier").unwrap().as_search(), "C:\\Users\\u\\Projet");
    }
}
