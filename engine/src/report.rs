//! Formatage des cellules et exports (CSV, XLSX, rapport HTML).

use crate::model::{Artifact, Cell, Row};
use crate::taxonomy::{build_flagged, sub_category, FLAGGED_COLUMNS, SUBCATEGORY_ORDER};
use crate::views::{
    build_downloads, build_ga_cookies, build_geolocation, build_histogram, build_identity,
    build_online_services, build_recovered, build_search_terms, build_stats, build_vpn,
    DOMAIN_COLUMNS, DOWNLOADS_COLUMNS, GA_COLUMNS, GEO_COLUMNS, HISTO_COLUMNS, IDENTITY_COLUMNS,
    ONLINE_COLUMNS, RECOVERED_COLUMNS, SEARCH_TERMS_COLUMNS, STATS_COLUMNS, TAG_COLUMNS,
    TIMELINE_COLUMNS, VPN_COLUMNS,
};
use chrono::{Local, TimeZone, Utc};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct CaseInfo {
    pub numero: String,
    pub examinateur: String,
    pub service: String,
    pub notes: String,
}

/// Options de génération du rapport (sections à inclure, mode « éléments
/// marqués uniquement »).
#[derive(Clone, Debug, Deserialize)]
#[serde(default)]
pub struct ReportOptions {
    pub only_tagged: bool,
    pub include_tags: bool,
    pub include_stats: bool,
    pub include_histogram: bool,
    pub include_timeline: bool,
    pub include_domains: bool,
    pub include_terms: bool,
    pub include_ga: bool,
    pub include_online: bool,
    pub include_flagged: bool,
    pub include_details: bool,
    pub include_identity: bool,
    pub include_downloads: bool,
    pub include_geolocation: bool,
    pub include_vpn: bool,
    pub include_recovered: bool,
    pub include_crypto: bool,
    pub include_ioc: bool,
    pub include_sync: bool,
    pub include_social: bool,
    pub include_cloud: bool,
    pub include_top_domains: bool,
    pub include_darkweb: bool,
    pub include_syncdevices: bool,
    pub include_cast: bool,
    pub include_medias: bool,
    pub include_passwords: bool,
    pub include_kwresults: bool,
    /// Sections calculées par l'application (mots de passe déchiffrés,
    /// recherches par mots-clés) : non transmises par l'interface.
    #[serde(skip)]
    pub extra_sections: Vec<Section>,
    /// Limites relevées par l'application ; celles des artefacts sont dans leurs notes.
    #[serde(skip)]
    pub extra_limits: Vec<crate::Limit>,
    pub include_extensions: bool,
    pub include_heatmap: bool,
    pub include_map: bool,
    /// Résultats supplémentaires cochés (`view_choices`) : « opentabs »,
    /// « merged:<clé> », « social:<appli> ».
    pub include_views: Vec<String>,
}

impl Default for ReportOptions {
    fn default() -> Self {
        ReportOptions {
            only_tagged: false,
            include_tags: true,
            include_stats: true,
            include_histogram: true,
            include_timeline: true,
            include_domains: true,
            include_terms: true,
            include_ga: true,
            include_online: true,
            include_flagged: true,
            include_details: true,
            include_identity: true,
            include_downloads: true,
            include_geolocation: true,
            include_vpn: true,
            include_recovered: true,
            include_crypto: true,
            include_ioc: true,
            include_sync: true,
            include_social: true,
            include_cloud: true,
            include_top_domains: true,
            include_darkweb: true,
            include_syncdevices: true,
            include_cast: true,
            include_medias: true,
            include_passwords: true,
            include_kwresults: true,
            extra_sections: Vec::new(),
            extra_limits: Vec::new(),
            include_extensions: true,
            include_heatmap: true,
            // Charge Leaflet et les tuiles en ligne à l'ouverture du rapport : sur accord seulement.
            include_map: false,
            include_views: view_choices().into_iter().map(|(k, _)| k).collect(),
        }
    }
}

/// Section tabulaire de la colonne Résultats, commune aux rapports HTML et PDF.
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub id: String,
    pub title: String,
    pub columns: Vec<String>,
    pub rows: Vec<Row>,
    pub note: String,
}

impl Section {
    pub fn new(id: &str, title: &str, columns: &[&str], rows: Vec<Row>, note: &str) -> Section {
        Section {
            id: id.into(),
            title: title.into(),
            columns: columns.iter().map(|c| c.to_string()).collect(),
            rows,
            note: note.into(),
        }
    }
}

/// Lignes maximales d'un résultat supplémentaire dans le rapport HTML / PDF
/// (le classeur XLSX et la base SQLite reprennent tout).
pub const REPORT_VIEW_ROWS: usize = 5000;

/// Résultats supplémentaires proposables à l'export : (clé, titre).
pub fn view_choices() -> Vec<(String, String)> {
    let mut v = vec![
        ("opentabs".to_string(), "Derniers onglets ouverts".to_string()),
        ("opentabs_live".to_string(), "Onglets encore ouverts".to_string()),
        ("uploads".to_string(), "Envois de fichiers (uploads)".to_string()),
        ("p2p".to_string(), "Logiciels P2P (synthese)".to_string()),
        ("comms".to_string(), "Logiciels de communication (synthese)".to_string()),
    ];
    v.extend(crate::MERGED_VIEWS.iter().map(|(k, t, _)| (format!("merged:{k}"), t.to_string())));
    v.extend(crate::social::SOCIAL_APPS.iter().map(|a| (format!("social:{}", a.0), format!("Reseaux sociaux - {}", a.1))));
    v
}

/// Sections des résultats supplémentaires `keys`, limitées à `cap` lignes chacune.
pub fn view_sections(arts: &[Artifact], keys: &[String], cap: Option<usize>) -> Vec<Section> {
    let titles = view_choices();
    let mut out = Vec::new();
    for key in keys {
        let Some((_, title)) = titles.iter().find(|(k, _)| k == key) else { continue };
        let (columns, mut rows): (Vec<String>, Vec<Row>) = if key == "opentabs" {
            (crate::OPEN_TABS_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::build_open_tabs(arts))
        } else if key == "uploads" {
            (crate::uploads::UPLOADS_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::uploads::build_uploads(arts))
        } else if key == "p2p" {
            (crate::p2p::P2P_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::p2p::build_p2p(arts))
        } else if key == "comms" {
            (crate::comms::COMMS_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::comms::build_comms(arts))
        } else if key == "opentabs_live" {
            (crate::OPEN_TABS_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::build_still_open_tabs(arts))
        } else if let Some(k) = key.strip_prefix("merged:") {
            let Some(v) = crate::build_merged(arts, k) else { continue };
            v
        } else if let Some(k) = key.strip_prefix("social:") {
            (crate::social::SOCIAL_COLUMNS.iter().map(|s| s.to_string()).collect(), crate::social::build_social_app(arts, k))
        } else {
            continue;
        };
        let mut note = String::new();
        if let Some(c) = cap.filter(|&c| rows.len() > c) {
            note = format!("{} lignes : seules les {c} premieres figurent ici ; le classeur XLSX et la base SQLite contiennent tout.", rows.len());
            rows.truncate(c);
        }
        out.push(Section { id: key.replace(':', "_"), title: title.clone(), columns, rows, note });
    }
    out
}

/// Données des résultats cochés pour le classeur XLSX et la base SQLite :
/// vues de synthèse cochées, résultats de `result_sections` (sans limite de lignes).
pub fn export_sections(arts: &[Artifact], o: &ReportOptions) -> Vec<Section> {
    let s = |id: &str, title: &str, cols: &[&str], rows: Vec<Row>| Section::new(id, title, cols, rows, "");
    let mut v = Vec::new();
    if o.include_identity {
        v.push(s("identite", "Elements d'identite", crate::IDENTITY_COLUMNS, crate::build_identity(arts)));
    }
    if o.include_downloads {
        v.push(s("telechargements", "Telechargements", crate::DOWNLOADS_COLUMNS, crate::build_downloads(arts)));
    }
    if o.include_geolocation {
        v.push(s("geolocalisations", "Geolocalisations", crate::GEO_COLUMNS, crate::build_geolocation(arts)));
    }
    if o.include_vpn {
        v.push(s("vpn", "VPN", crate::VPN_COLUMNS, crate::build_vpn(arts)));
    }
    if o.include_recovered {
        v.push(s("recuperes", "Enregistrements recuperes", crate::RECOVERED_COLUMNS, crate::build_recovered(arts)));
    }
    if o.include_crypto {
        v.push(s("crypto", "Crypto-actifs", crate::crypto::CRYPTO_COLUMNS, crate::crypto::build_crypto(arts)));
    }
    if o.include_online {
        v.push(s("services", "Services en ligne", ONLINE_COLUMNS, build_online_services(arts)));
    }
    if o.include_sync {
        v.push(s("sync", "Comptes synchronises", crate::SYNC_COLUMNS, crate::build_sync_accounts(arts)));
    }
    if o.include_extensions {
        v.push(s("extensions", "Extensions", crate::EXT_COLUMNS, crate::build_extensions(arts)));
    }
    let mut full = o.clone();
    full.include_views.clear();
    v.extend(result_sections(arts, &full));
    v.extend(view_sections(arts, &o.include_views, None));
    v.retain(|s| !s.rows.is_empty());
    v
}

/// Classeur XLSX : une feuille par section.
pub fn export_xlsx_sections(path: &str, sections: &[Section], tz: &str) -> Result<(), String> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let head = Format::new().set_bold();
    let mut used = std::collections::HashSet::new();
    for sec in sections {
        let base: String = sec.title.chars().map(|c| if "[]:*?/\\".contains(c) { '-' } else { c }).take(28).collect();
        let mut name = base.clone();
        let mut i = 2;
        while !used.insert(name.to_lowercase()) {
            name = format!("{base} {i}");
            i += 1;
        }
        let ws = wb.add_worksheet();
        ws.set_name(&name).map_err(|e| e.to_string())?;
        for (ci, c) in sec.columns.iter().enumerate() {
            ws.write_string_with_format(0, ci as u16, c, &head).map_err(|e| e.to_string())?;
        }
        for (ri, r) in sec.rows.iter().enumerate() {
            for (ci, c) in sec.columns.iter().enumerate() {
                ws.write_string((ri + 1) as u32, ci as u16, fmt_cell(r.get(c), tz)).map_err(|e| e.to_string())?;
            }
        }
        ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
    }
    if sections.is_empty() {
        wb.add_worksheet().write_string(0, 0, "Aucun resultat coche ou aucun element").map_err(|e| e.to_string())?;
    }
    wb.save(path).map_err(|e| e.to_string())
}

/// Nombre maximal de domaines du top repris dans les rapports.
pub const TOP_DOMAINS_REPORT: usize = 100;

/// Sections « Résultats » cochées, calculées depuis les artefacts, suivies des
/// sections fournies par l'application (`extra_sections`). Vides exclues.
pub fn result_sections(arts: &[Artifact], o: &ReportOptions) -> Vec<Section> {
    use crate::views::{build_darkweb, build_top_domains, build_viewed_media, DARKWEB_COLUMNS,
        MEDIA_VIEW_COLUMNS, TOP_DOMAIN_COLUMNS};
    let online = |types: &[&str]| -> Vec<Row> {
        build_online_services(arts)
            .into_iter()
            .filter(|r| types.contains(&r.get("Type").map(|c| c.as_search()).unwrap_or_default().as_str()))
            .collect()
    };
    let mut v = Vec::new();
    if o.include_top_domains {
        let mut top = build_top_domains(arts);
        top.truncate(TOP_DOMAINS_REPORT);
        v.push(Section::new("topdom", "Top des domaines visites (tous navigateurs)", TOP_DOMAIN_COLUMNS, top,
            "Classement par nombre de visites cumulees, detail par navigateur."));
    }
    if o.include_social {
        v.push(Section::new("social", "Reseaux sociaux / messageries", ONLINE_COLUMNS,
            online(&["Reseau social", "Messagerie"]), ""));
    }
    // Sous-vues par application, juste après les réseaux sociaux.
    let (social_views, other_views): (Vec<String>, Vec<String>) =
        o.include_views.iter().cloned().partition(|k| k.starts_with("social:"));
    v.extend(view_sections(arts, &social_views, Some(REPORT_VIEW_ROWS)));
    if o.include_cloud {
        v.push(Section::new("cloud", "Stockage cloud", ONLINE_COLUMNS, online(&["Stockage cloud"]), ""));
    }
    if o.include_darkweb {
        v.push(Section::new("darkweb", "Dark web (.onion / .i2p)", DARKWEB_COLUMNS, build_darkweb(arts),
            "Adresses relevees dans toutes les donnees ; Tor Browser est identifie par le chemin du profil. Dates = premiere et derniere date des enregistrements contenant l'adresse."));
    }
    if o.include_syncdevices {
        v.push(Section::new("syncdev", "Appareils synchronises (Sync Data)", crate::SYNC_DEVICE_COLUMNS,
            crate::build_sync_devices(arts), ""));
    }
    if o.include_cast {
        v.push(Section::new("cast", "Appareils Cast decouverts (Media Router)", crate::CAST_COLUMNS,
            crate::build_cast_devices(arts),
            "Appareils de diffusion memorises par l'extension Chrome Media Router (Local Storage). Les IP sans modele proviennent d'une extraction textuelle : a recouper."));
    }
    if o.include_medias {
        v.push(Section::new("medias", "Medias consultes", MEDIA_VIEW_COLUMNS, build_viewed_media(arts), ""));
    }
    v.extend(view_sections(arts, &other_views, Some(REPORT_VIEW_ROWS)));
    v.extend(o.extra_sections.iter().cloned());
    v.retain(|s| !s.rows.is_empty());
    v
}

pub fn fmt_cell(cell: Option<&Cell>, tz: &str) -> String {
    match cell {
        None | Some(Cell::Null) => String::new(),
        Some(Cell::Text(s)) => s.clone(),
        Some(Cell::Int(n)) => n.to_string(),
        Some(Cell::Time(ms)) => fmt_time(*ms, tz),
    }
}

pub fn fmt_time(ms: i64, tz: &str) -> String {
    match Utc.timestamp_millis_opt(ms).single() {
        None => String::new(),
        Some(dt) => {
            if tz == "Local" {
                dt.with_timezone(&Local).format("%Y-%m-%d %H:%M:%S %Z").to_string()
            } else {
                dt.format("%Y-%m-%d %H:%M:%S UTC").to_string()
            }
        }
    }
}

fn csv_field(s: &str) -> String {
    if s.contains(';') || s.contains('"') || s.contains('\n') || s.contains('\r') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// Chronologie au format CSV de Timesketch / Plaso (`message`, `datetime` ISO 8601 UTC,
/// `timestamp` en µs, `timestamp_desc`), virgule comme séparateur. Renvoie le nombre d'évènements.
pub fn export_timesketch(path: &str, timeline: &[Row]) -> Result<usize, String> {
    let q = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut s = String::from("message,datetime,timestamp,timestamp_desc,browser,evidence,source,data_type\n");
    let mut n = 0;
    for r in timeline {
        let Some(ms) = r.get("Date").and_then(|c| c.time_ms()) else { continue };
        let Some(dt) = Utc.timestamp_millis_opt(ms).single() else { continue };
        let g = |k: &str| r.get(k).map(|c| c.as_search()).unwrap_or_default();
        let kind = g("Type");
        let line = [
            q(&format!("{kind} : {}", g("Detail"))),
            dt.format("%Y-%m-%dT%H:%M:%S%.3f+00:00").to_string(),
            (ms * 1000).to_string(),
            q(&kind),
            q(&g("Navigateur")),
            q(&g("Scelle")),
            q(&g("Source")),
            q("navforensics:timeline"),
        ];
        s.push_str(&line.join(","));
        s.push('\n');
        n += 1;
    }
    std::fs::write(path, s).map_err(|e| e.to_string())?;
    Ok(n)
}

pub fn export_csv(path: &str, columns: &[String], rows: &[Row], tz: &str) -> Result<(), String> {
    let mut s = String::new();
    s.push('\u{feff}');
    s.push_str(&columns.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(";"));
    s.push_str("\r\n");
    for r in rows {
        let line: Vec<String> = columns
            .iter()
            .map(|c| csv_field(&fmt_cell(r.get(c), tz)))
            .collect();
        s.push_str(&line.join(";"));
        s.push_str("\r\n");
    }
    std::fs::write(path, s).map_err(|e| e.to_string())
}

pub fn export_xlsx(
    path: &str,
    columns: &[String],
    rows: &[Row],
    tz: &str,
    sheet: &str,
) -> Result<(), String> {
    use rust_xlsxwriter::{Format, Workbook};
    let mut wb = Workbook::new();
    let ws = wb.add_worksheet();
    let title: String = sheet.chars().take(31).collect();
    ws.set_name(if title.is_empty() { "Donnees" } else { &title })
        .map_err(|e| e.to_string())?;
    let head = Format::new().set_bold();
    for (i, c) in columns.iter().enumerate() {
        ws.write_string_with_format(0, i as u16, c, &head)
            .map_err(|e| e.to_string())?;
    }
    for (ri, r) in rows.iter().enumerate() {
        for (ci, c) in columns.iter().enumerate() {
            ws.write_string((ri + 1) as u32, ci as u16, fmt_cell(r.get(c), tz))
                .map_err(|e| e.to_string())?;
        }
    }
    ws.set_freeze_panes(1, 0).map_err(|e| e.to_string())?;
    wb.save(path).map_err(|e| e.to_string())
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Échappe une chaîne pour l'insérer dans une chaîne JavaScript simple quote.
fn js_esc(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('\'', "\\'")
        .replace('<', "\\u003c")
        .replace(['\n', '\r'], " ")
}

/// Rend la heatmap jour x heure sous forme de tableau coloré (intensité).
fn render_heatmap(hm: &[Row]) -> String {
    let max = hm
        .iter()
        .flat_map(|r| (0..24).filter_map(move |h| r.get(crate::HEATMAP_COLUMNS[h + 1]).and_then(|c| c.int_val())))
        .max()
        .unwrap_or(0)
        .max(1);
    let mut s = String::from("<table class='data' style='table-layout:auto'><tr><th>Jour</th>");
    for h in 0..24 {
        s.push_str(&format!("<th style='text-align:center'>{:02}h</th>", h));
    }
    s.push_str("</tr>");
    for r in hm {
        let jour = r.get("Jour").map(|c| c.as_search()).unwrap_or_default();
        s.push_str(&format!("<tr><td><b>{}</b></td>", esc(&jour)));
        for h in 0..24 {
            let n = r.get(crate::HEATMAP_COLUMNS[h + 1]).and_then(|c| c.int_val()).unwrap_or(0);
            let ratio = n as f64 / max as f64;
            // Dégradé blanc -> bleu nuit.
            let bg = if n == 0 {
                "#f8fafc".to_string()
            } else {
                let light = (236.0 - ratio * 180.0) as u32;
                format!("rgb({},{},{})", light.min(236), (light + 8).min(244), 255)
            };
            let col = if ratio > 0.55 { "#fff" } else { "#111" };
            let cell = if n == 0 { String::new() } else { n.to_string() };
            s.push_str(&format!(
                "<td style='text-align:center;background:{};color:{}'>{}</td>",
                bg, col, cell
            ));
        }
        s.push_str("</tr>");
    }
    s.push_str("</table>");
    s
}

/// Rend une carte Leaflet (tuiles OpenStreetMap) avec les points géolocalisés.
fn render_map(pts: &[Row]) -> String {
    let mut markers = String::new();
    for p in pts {
        let lat = p.get("Latitude").map(|c| c.as_search()).unwrap_or_default();
        let lon = p.get("Longitude").map(|c| c.as_search()).unwrap_or_default();
        if lat.is_empty() || lon.is_empty() {
            continue;
        }
        let lieu = p.get("Lieu").map(|c| c.as_search()).unwrap_or_default();
        let url = p.get("URL").map(|c| c.as_search()).unwrap_or_default();
        let label = if lieu.is_empty() { url.clone() } else { lieu };
        markers.push_str(&format!(
            "P([{},{}],'{}');",
            lat,
            lon,
            // bindPopup affiche du HTML : échapper aussi pour HTML (lieu tiré d'une URL du scellé).
            js_esc(&esc(&label.chars().take(120).collect::<String>()))
        ));
    }
    format!(
        "<div class='note'>Carte interactive (OpenStreetMap). Une connexion Internet est requise pour l'affichage des tuiles ; hors ligne, le tableau des coordonnées ci-dessous reste exploitable.</div>\
<link rel='stylesheet' href='https://unpkg.com/leaflet@1.9.4/dist/leaflet.css'/>\
<div id='nfmap' style='height:460px;margin:8px 0;border:1px solid #cbd5e1'></div>\
<script src='https://unpkg.com/leaflet@1.9.4/dist/leaflet.js'></script>\
<script>(function(){{try{{var m=L.map('nfmap');var g=[];L.tileLayer('https://tile.openstreetmap.org/{{z}}/{{x}}/{{y}}.png',{{maxZoom:19,attribution:'© OpenStreetMap'}}).addTo(m);function P(c,t){{var k=L.marker(c).addTo(m);k.bindPopup(t);g.push(c);}}{markers}if(g.length){{m.fitBounds(g,{{padding:[30,30],maxZoom:14}});}}else{{m.setView([20,0],2);}}}}catch(e){{var d=document.getElementById('nfmap');if(d)d.innerHTML='<p style=\"padding:10px\">Carte indisponible (hors ligne). Voir le tableau des coordonnées.</p>';}}}})();</script>"
    )
}

const CSS: &str = "body{font-family:Segoe UI,Arial,sans-serif;margin:24px;color:#111;background:#fff;font-size:13px}h1{font-size:20px;margin:0 0 4px}h2{font-size:16px;margin:26px 0 6px;border-bottom:2px solid #1F2937;padding-bottom:3px}h3{font-size:14px;margin:16px 0 4px;color:#1F2937;border-bottom:1px solid #cbd5e1;padding-bottom:2px}h4{font-size:12.5px;margin:10px 0 3px;color:#475569;font-weight:600}.meta{border-collapse:collapse;margin:8px 0}.meta td{border:1px solid #cbd5e1;padding:4px 8px;vertical-align:top}.meta td.k{background:#f1f5f9;font-weight:bold;white-space:nowrap}table.data{border-collapse:collapse;width:100%;margin:6px 0;table-layout:fixed}table.data th{background:#1F2937;color:#fff;text-align:left;padding:4px 6px;font-size:12px}table.data td{border:1px solid #e2e8f0;padding:3px 6px;font-size:12px;word-break:break-word;vertical-align:top}table.data tr:nth-child(even) td{background:#f8fafc}.hash{font-family:Consolas,monospace;font-size:11px;word-break:break-all}.count{color:#475569}.note{background:#fef3c7;border:1px solid #f59e0b;border-radius:4px;padding:7px 10px;margin:6px 0;font-size:11.5px;color:#7c2d12}.browser{background:#eff6ff;border-left:4px solid #1F2937;padding:4px 10px;margin:30px 0 4px;font-size:17px;font-weight:700}.foot{margin-top:30px;color:#64748b;font-size:11px;border-top:1px solid #cbd5e1;padding-top:8px}.layout{display:flex;align-items:flex-start;gap:20px}.toc{position:sticky;top:0;flex:0 0 240px;max-height:100vh;overflow:auto;font-size:12px;border-right:1px solid #cbd5e1;padding:4px 10px 10px 0}.toc .tochdr{font-weight:700;color:#1F2937;margin:0 0 6px}.toc a{display:block;color:#1d4ed8;text-decoration:none;padding:2px 0;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.toc a:hover{text-decoration:underline}.toc a.l2{padding-left:14px;color:#475569;font-size:11px}.content{flex:1;min-width:0}.totop{position:fixed;right:18px;bottom:18px;background:#1F2937;color:#fff;border-radius:50%;width:40px;height:40px;line-height:40px;text-align:center;text-decoration:none;font-size:18px;box-shadow:0 2px 6px rgba(0,0,0,.3)}@media print{.toc,.totop{display:none}.layout{display:block}}";

const FLAGGED_NOTE: &str = "<div class='note'><b>Avertissement :</b> signalements automatiques fondes sur des motifs d'URL (Tor .onion, domaines et mots-cles a caractere adulte, indicateurs suspects). Ce sont des pistes de tri a VERIFIER, et non une preuve d'infraction. L'identification de contenus illegaux, en particulier impliquant des mineurs, releve d'outils certifies (correspondance d'empreintes) et du cadre judiciaire.</div>";

fn html_table(out: &mut String, columns: &[&str], rows: &[Row], tz: &str) {
    out.push_str("<table class='data'><thead><tr>");
    for c in columns {
        out.push_str(&format!("<th>{}</th>", esc(c)));
    }
    out.push_str("</tr></thead><tbody>");
    for r in rows {
        out.push_str("<tr>");
        for c in columns {
            out.push_str(&format!("<td>{}</td>", esc(&fmt_cell(r.get(c), tz))));
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

/// Variante de html_table pour les elements marques : colore la cellule
/// "Marqueur" avec la couleur de la balise (valeur cachee "_couleur").
fn html_tags_table(out: &mut String, columns: &[&str], rows: &[Row], tz: &str) {
    out.push_str("<table class='data'><thead><tr>");
    for c in columns {
        out.push_str(&format!("<th>{}</th>", esc(c)));
    }
    out.push_str("</tr></thead><tbody>");
    for r in rows {
        let color = r.get("_couleur").map(|c| c.as_search()).unwrap_or_default();
        out.push_str("<tr>");
        for c in columns {
            let val = esc(&fmt_cell(r.get(c), tz));
            if *c == "Marqueur" && !color.is_empty() {
                out.push_str(&format!(
                    "<td><span style='display:inline-block;width:10px;height:10px;border-radius:2px;background:{};margin-right:6px;vertical-align:middle'></span>{}</td>",
                    esc(&color), val
                ));
            } else {
                out.push_str(&format!("<td>{}</td>", val));
            }
        }
        out.push_str("</tr>");
    }
    out.push_str("</tbody></table>");
}

#[allow(clippy::too_many_arguments)]
pub fn build_html_report(
    path: &str,
    case: &CaseInfo,
    arts: &[Artifact],
    tz: &str,
    timeline: Option<&[Row]>,
    domains: Option<&[Row]>,
    tags: Option<&[Row]>,
    identity_pick: Option<&[Row]>,
    ioc: Option<&[Row]>,
    options: &ReportOptions,
) -> Result<(), String> {
    let gen = Utc::now().format("%Y-%m-%d %H:%M:%S UTC").to_string();

    // Entrees du sommaire : (niveau 1|2, id d'ancre, libelle)
    let mut toc: Vec<(u8, String, String)> = Vec::new();
    // Corps principal (a droite du sommaire)
    let mut c = String::new();

    toc.push((1, "sources".into(), "Sources & empreintes".into()));
    c.push_str("<h2 id='sources'>Sources analysees &amp; empreintes</h2>");
    c.push_str("<table class='meta'><tr><td class='k'>Scelle / libelle</td><td class='k'>Navigateur</td><td class='k'>Version</td><td class='k'>Installe</td><td class='k'>Base</td><td class='k'>SHA-256</td></tr>");
    for a in arts {
        let (ver, inst) = crate::source_version_install(arts, a);
        let inst_txt = inst
            .map(|ms| fmt_cell(Some(&Cell::Time(ms)), tz))
            .unwrap_or_else(|| "—".into());
        c.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class='hash'>{}</td></tr>",
            esc(&a.evidence),
            esc(&a.browser),
            esc(ver.as_deref().unwrap_or("—")),
            esc(&inst_txt),
            esc(&a.kind),
            esc(&a.sha256)
        ));
    }
    c.push_str("</table>");

    // Toujours présente, quelles que soient les cases cochées.
    let limits = crate::build_limits(arts, &options.extra_limits);
    toc.push((1, "limites".into(), "Limites rencontrées".into()));
    c.push_str(&format!("<h2 id='limites'>Limites rencontrées <span class='count'>({})</span></h2>", limits.len()));
    if limits.is_empty() {
        c.push_str(&format!("<div class='note'>{}</div>", esc(crate::limits::NO_LIMIT)));
    } else {
        html_table(&mut c, crate::LIMITS_COLUMNS, &limits, tz);
    }

    // Mode « éléments marqués uniquement » : rapport restreint aux tags,
    // regroupés par contexte (leur catégorie d'origine), + données du dossier.
    if options.only_tagged {
        let tg = tags.unwrap_or(&[]);
        toc.push((1, "tags".into(), "Elements marques".into()));
        c.push_str(&format!(
            "<h2 id='tags'>Elements marques <span class='count'>({} entrees)</span></h2>",
            tg.len()
        ));
        if tg.is_empty() {
            c.push_str("<div class='note'>Aucun element marque.</div>");
        } else {
            let mut contexts: Vec<String> = Vec::new();
            for r in tg {
                let ctx = r.get("Contexte").map(|x| x.as_search()).unwrap_or_default();
                if !contexts.iter().any(|x| x == &ctx) {
                    contexts.push(ctx);
                }
            }
            for ctx in &contexts {
                let subset: Vec<Row> = tg
                    .iter()
                    .filter(|r| r.get("Contexte").map(|x| x.as_search()).unwrap_or_default() == *ctx)
                    .cloned()
                    .collect();
                let label = if ctx.is_empty() { "(sans contexte)" } else { ctx.as_str() };
                c.push_str(&format!("<h3>{}</h3>", esc(label)));
                html_tags_table(&mut c, TAG_COLUMNS, &subset, tz);
            }
        }
    } else {
        // --- Statistiques (synthese) ---
        if options.include_stats {
            let stats = build_stats(arts);
            if !stats.is_empty() {
                toc.push((1, "stats".into(), "Statistiques".into()));
                c.push_str("<h2 id='stats'>Statistiques</h2>");
                html_table(&mut c, STATS_COLUMNS, &stats, tz);
            }
        }

        // --- Elements marques (tagging d'investigation) ---
        if options.include_tags {
            if let Some(tg) = tags {
                if !tg.is_empty() {
                    toc.push((1, "tags".into(), "Elements marques".into()));
                    c.push_str(&format!(
                        "<h2 id='tags'>Elements marques <span class='count'>({} entrees)</span></h2>",
                        tg.len()
                    ));
                    html_tags_table(&mut c, TAG_COLUMNS, tg, tz);
                }
            }
        }

        // --- Mots-cles marques (recherches a reponse positive) ---
        if let Some(tg) = tags {
            let kw: Vec<Row> = tg
                .iter()
                .filter(|r| {
                    r.get("_contexte")
                        .map(|c| c.as_search().to_lowercase().contains("mots-cl"))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !kw.is_empty() {
                toc.push((1, "kwtags".into(), "Mots-cles marques".into()));
                c.push_str(&format!(
                    "<h2 id='kwtags'>Mots-cles recherches, marques (reponses positives) <span class='count'>({} entrees)</span></h2>",
                    kw.len()
                ));
                c.push_str("<div class='note'>Resultats de recherche par mots-cles que l'examinateur a marques. L'element reprend le mot-cle, la liste, la colonne et la valeur trouvee.</div>");
                html_tags_table(&mut c, TAG_COLUMNS, &kw, tz);
            }
        }

        // --- Histogramme d'activite (heure / jour) ---
        if options.include_histogram {
            let histo = build_histogram(arts);
            let histo_any = histo
                .iter()
                .any(|r| matches!(r.get("Evenements"), Some(Cell::Int(n)) if *n > 0));
            if histo_any {
                toc.push((1, "histo".into(), "Histogramme d'activite".into()));
                c.push_str("<h2 id='histo'>Histogramme d'activite <span class='count'>(par heure / jour, UTC)</span></h2>");
                html_table(&mut c, HISTO_COLUMNS, &histo, tz);
            }
        }

        if options.include_timeline {
            if let Some(rows) = timeline {
                if !rows.is_empty() {
                    toc.push((1, "timeline".into(), "Timeline unifiee".into()));
                    c.push_str(&format!(
                        "<h2 id='timeline'>Timeline unifiee <span class='count'>({} evenements)</span></h2>",
                        rows.len()
                    ));
                    html_table(&mut c, TIMELINE_COLUMNS, rows, tz);
                }
            }
        }
        if options.include_domains {
            if let Some(rows) = domains {
                if !rows.is_empty() {
                    toc.push((1, "domains".into(), "Regroupement par domaine".into()));
                    c.push_str(&format!(
                        "<h2 id='domains'>Regroupement par domaine <span class='count'>({} domaines)</span></h2>",
                        rows.len()
                    ));
                    html_table(&mut c, DOMAIN_COLUMNS, rows, tz);
                }
            }
        }

        // --- Termes de recherche extraits ---
        if options.include_terms {
            let terms = build_search_terms(arts);
            if !terms.is_empty() {
                toc.push((1, "terms".into(), "Termes recherches".into()));
                c.push_str(&format!(
                    "<h2 id='terms'>Termes recherches <span class='count'>({} termes)</span></h2>",
                    terms.len()
                ));
                html_table(&mut c, SEARCH_TERMS_COLUMNS, &terms, tz);
            }
        }

        // --- Services en ligne (cloud, webmail, reseaux) ---
        if options.include_online {
            let online = build_online_services(arts);
            if !online.is_empty() {
                toc.push((1, "online".into(), "Services en ligne".into()));
                c.push_str(&format!(
                    "<h2 id='online'>Services en ligne <span class='count'>({} acces)</span></h2>",
                    online.len()
                ));
                html_table(&mut c, ONLINE_COLUMNS, &online, tz);
            }
        }

        // --- Elements d'identite retenus (selection de l'enqueteur) ---
        if let Some(idp) = identity_pick {
            if !idp.is_empty() {
                toc.push((1, "idpick".into(), "Identite retenue".into()));
                c.push_str(&format!(
                    "<h2 id='idpick'>Elements d'identite retenus <span class='count'>({} elements)</span></h2>",
                    idp.len()
                ));
                html_table(&mut c, IDENTITY_COLUMNS, idp, tz);
            }
        }
        // --- Elements d'identite (complet, autofill) ---
        if options.include_identity {
            let ids = build_identity(arts);
            if !ids.is_empty() {
                toc.push((1, "identity".into(), "Identite (autofill)".into()));
                c.push_str(&format!(
                    "<h2 id='identity'>Elements d'identite (autofill) <span class='count'>({} elements)</span></h2>",
                    ids.len()
                ));
                html_table(&mut c, IDENTITY_COLUMNS, &ids, tz);
            }
        }
        // --- Telechargements ---
        if options.include_downloads {
            let dls = build_downloads(arts);
            if !dls.is_empty() {
                toc.push((1, "downloads".into(), "Telechargements".into()));
                c.push_str(&format!(
                    "<h2 id='downloads'>Telechargements <span class='count'>({} entrees)</span></h2>",
                    dls.len()
                ));
                html_table(&mut c, DOWNLOADS_COLUMNS, &dls, tz);
            }
        }
        // --- Geolocalisations ---
        if options.include_geolocation {
            let geo = build_geolocation(arts);
            if !geo.is_empty() {
                toc.push((1, "geo".into(), "Geolocalisations".into()));
                c.push_str(&format!(
                    "<h2 id='geo'>Geolocalisations / adresses recherchees <span class='count'>({} entrees)</span></h2>",
                    geo.len()
                ));
                html_table(&mut c, GEO_COLUMNS, &geo, tz);
            }
        }
        // --- VPN / anonymiseurs ---
        if options.include_vpn {
            let vpns = build_vpn(arts);
            if !vpns.is_empty() {
                toc.push((1, "vpn".into(), "VPN".into()));
                c.push_str(&format!(
                    "<h2 id='vpn'>VPN / anonymiseurs <span class='count'>({} services)</span></h2>",
                    vpns.len()
                ));
                html_table(&mut c, VPN_COLUMNS, &vpns, tz);
            }
        }

        // --- Enregistrements supprimes recuperes (carving) ---
        if options.include_recovered {
            let rec = build_recovered(arts);
            if !rec.is_empty() {
                toc.push((1, "recovered".into(), "Enregistrements supprimes".into()));
                c.push_str(&format!(
                    "<h2 id='recovered'>Enregistrements supprimes recuperes <span class='count'>({} entrees)</span></h2>",
                    rec.len()
                ));
                c.push_str("<div class='note'>Donnees reconstituees par carving de l'espace libre SQLite (freelist, freeblocks, zone non allouee, journal -wal). A recouper avec les artefacts bruts.</div>");
                html_table(&mut c, RECOVERED_COLUMNS, &rec, tz);
            }
        }

        // --- Crypto-actifs ---
        if options.include_crypto {
            let cr = crate::crypto::build_crypto(arts);
            if !cr.is_empty() {
                toc.push((1, "crypto".into(), "Crypto-actifs".into()));
                c.push_str(&format!(
                    "<h2 id='crypto'>Crypto-actifs <span class='count'>({} elements)</span></h2>",
                    cr.len()
                ));
                c.push_str("<div class='note'>Adresses, plateformes et phrases mnemoniques possibles. Indices a recouper ; adresses validees par motif, non confrontees a la chaine.</div>");
                html_table(&mut c, crate::crypto::CRYPTO_COLUMNS, &cr, tz);
            }
        }

        // --- Correspondances IOC (liste de surveillance) ---
        if options.include_ioc {
            if let Some(rows) = ioc {
                if !rows.is_empty() {
                    toc.push((1, "ioc".into(), "Correspondances IOC".into()));
                    c.push_str(&format!(
                        "<h2 id='ioc'>Correspondances IOC (liste de surveillance) <span class='count'>({} entrees)</span></h2>",
                        rows.len()
                    ));
                    html_table(&mut c, crate::ioc::IOC_COLUMNS, rows, tz);
                }
            }
        }

        // --- Comptes synchronises ---
        if options.include_sync {
            let sync = crate::build_sync_accounts(arts);
            if !sync.is_empty() {
                toc.push((1, "sync".into(), "Comptes synchronises".into()));
                c.push_str(&format!(
                    "<h2 id='sync'>Comptes synchronises <span class='count'>({} entrees)</span></h2>",
                    sync.len()
                ));
                html_table(&mut c, crate::SYNC_COLUMNS, &sync, tz);
            }
        }

        // --- Sections de la colonne Resultats (cochees) ---
        for sec in result_sections(arts, options) {
            toc.push((1, sec.id.clone(), sec.title.clone()));
            c.push_str(&format!(
                "<h2 id='{}'>{} <span class='count'>({} entrees)</span></h2>",
                esc(&sec.id),
                esc(&sec.title),
                sec.rows.len()
            ));
            if !sec.note.is_empty() {
                c.push_str(&format!("<div class='note'>{}</div>", esc(&sec.note)));
            }
            let cols: Vec<&str> = sec.columns.iter().map(|x| x.as_str()).collect();
            html_table(&mut c, &cols, &sec.rows, tz);
        }

        // --- Extensions installees ---
        if options.include_extensions {
            let ext = crate::build_extensions(arts);
            if !ext.is_empty() {
                toc.push((1, "ext".into(), "Extensions".into()));
                c.push_str(&format!(
                    "<h2 id='ext'>Extensions installees <span class='count'>({} entrees)</span></h2>",
                    ext.len()
                ));
                html_table(&mut c, crate::EXT_COLUMNS, &ext, tz);
            }
        }

        // --- Heatmap « pattern of life » (jour x heure) ---
        if options.include_heatmap {
            let hm = crate::build_heatmap(arts, tz);
            let total: i64 = hm
                .iter()
                .flat_map(|r| (0..24).filter_map(move |h| r.get(crate::HEATMAP_COLUMNS[h + 1]).and_then(|c| c.int_val())))
                .sum();
            if total > 0 {
                let zone = if tz == "Local" { "heure locale" } else { "UTC" };
                toc.push((1, "heatmap".into(), "Pattern of life".into()));
                c.push_str(&format!(
                    "<h2 id='heatmap'>Pattern of life — activite par jour et heure ({})</h2>",
                    zone
                ));
                c.push_str(&render_heatmap(&hm));
            }
        }

        // --- Carte des geolocalisations ---
        if options.include_map {
            let pts = crate::build_geopoints(arts);
            if !pts.is_empty() {
                toc.push((1, "carte".into(), "Carte des geolocalisations".into()));
                c.push_str(&format!(
                    "<h2 id='carte'>Carte des geolocalisations <span class='count'>({} points)</span></h2>",
                    pts.len()
                ));
                // Le détail des points figure dans la section Géolocalisations.
                c.push_str(&render_map(&pts));
            }
        }

        // --- Cookies Google Analytics (horodatages decodes) ---
        if options.include_ga {
            let ga = build_ga_cookies(arts);
            if !ga.is_empty() {
                toc.push((1, "ga".into(), "Cookies Google Analytics".into()));
                c.push_str(&format!(
                    "<h2 id='ga'>Cookies Google Analytics <span class='count'>({} horodatages)</span></h2>",
                    ga.len()
                ));
                html_table(&mut c, GA_COLUMNS, &ga, tz);
            }
        }

        // --- Synthese globale des liens signales (tous navigateurs) ---
        if options.include_flagged {
            let flagged_all = build_flagged(arts, None);
            if !flagged_all.is_empty() {
                toc.push((1, "flagged".into(), "Liens signales (synthese)".into()));
                c.push_str(&format!(
                    "<h2 id='flagged'>Liens signales — synthese <span class='count'>({} liens, tous navigateurs)</span></h2>",
                    flagged_all.len()
                ));
                c.push_str(FLAGGED_NOTE);
                html_table(&mut c, FLAGGED_COLUMNS, &flagged_all, tz);
            }
        }

        // --- Detail par navigateur, puis par sous-categorie ---
        if options.include_details {
            let mut browsers: Vec<&str> = Vec::new();
            for a in arts {
                if !browsers.contains(&a.browser.as_str()) {
                    browsers.push(a.browser.as_str());
                }
            }
            for (bi, b) in browsers.iter().copied().enumerate() {
                let bid = format!("b{}", bi);
                // Logiciels P2P et de communication : toutes leurs catégories sous un seul titre.
                let comm = crate::comms::is_comm(b);
                let p2p = crate::p2p::is_p2p(b) || comm;
                let kind = if comm { "Logiciel de communication" } else { "Logiciel P2P" };
                let (v, i) = crate::p2p::version_install(arts, b);
                let head = if p2p && (v.is_some() || i.is_some()) {
                    format!(
                        "{kind} : {b} — version {} — installe le {}",
                        v.unwrap_or_else(|| "?".into()),
                        i.map_or("?".to_string(), |ms| fmt_time(ms, tz))
                    )
                } else if p2p {
                    format!("{kind} : {b}")
                } else {
                    format!("Navigateur : {}", b)
                };
                toc.push((1, bid.clone(), head.clone()));
                c.push_str(&format!("<div class='browser' id='{}'>{}</div>", bid, esc(&head)));
                let mut subidx = 0;
                let subs: &[&str] = if comm { &["Artefacts"] } else if p2p { &["Artefacts P2P"] } else { SUBCATEGORY_ORDER };
                for sub in subs {
                    let mut shown = false;
                    for a in arts {
                        if a.browser.as_str() != b {
                            continue;
                        }
                        for cat in &a.categories {
                            if !p2p && sub_category(&cat.name) != *sub {
                                continue;
                            }
                            if !shown {
                                let sid = format!("{}-{}", bid, subidx);
                                subidx += 1;
                                toc.push((2, sid.clone(), sub.to_string()));
                                c.push_str(&format!("<h3 id='{}'>{}</h3>", sid, esc(sub)));
                                shown = true;
                            }
                            c.push_str(&format!(
                                "<h4>{} — {} <span class='count'>({} entrees)</span></h4>",
                                esc(&a.evidence),
                                esc(&cat.name),
                                cat.rows.len()
                            ));
                            let cols: Vec<&str> = cat.columns.iter().map(|s| s.as_str()).collect();
                            html_table(&mut c, &cols, &cat.rows, tz);
                        }
                    }
                }
                let flagged_b = build_flagged(arts, Some(b));
                if !flagged_b.is_empty() {
                    let sid = format!("{}-{}", bid, subidx);
                    toc.push((2, sid.clone(), "Liens signales".to_string()));
                    c.push_str(&format!(
                        "<h3 id='{}'>Liens signales <span class='count'>({} liens)</span></h3>",
                        sid,
                        flagged_b.len()
                    ));
                    html_table(&mut c, FLAGGED_COLUMNS, &flagged_b, tz);
                }
            }
        }
    }

    // --- Assemblage final : en-tete + (sommaire | contenu) ---
    let mut o = String::new();
    o.push_str("<!DOCTYPE html><html lang='fr'><head><meta charset='utf-8'><title>Rapport NavForensics</title><style>");
    o.push_str(CSS);
    o.push_str("</style></head><body id='top'>");
    o.push_str("<h1>Rapport d'analyse des navigateurs</h1>");
    o.push_str(&format!(
        "<div class='count'>NavForensics v{} — genere le {} — fuseau : {}</div>",
        env!("CARGO_PKG_VERSION"),
        esc(&gen),
        esc(tz)
    ));
    o.push_str("<table class='meta'>");
    for (k, v) in [
        ("Numero de dossier", &case.numero),
        ("Examinateur", &case.examinateur),
        ("Service", &case.service),
        ("Observations", &case.notes),
    ] {
        o.push_str(&format!("<tr><td class='k'>{}</td><td>{}</td></tr>", esc(k), esc(v)));
    }
    o.push_str("</table>");

    o.push_str("<div class='layout'><nav class='toc'><div class='tochdr'>Sommaire</div>");
    for (level, id, label) in &toc {
        o.push_str(&format!(
            "<a class='{}' href='#{}'>{}</a>",
            if *level == 2 { "l2" } else { "l1" },
            id,
            esc(label)
        ));
    }
    o.push_str("</nav><div class='content'>");
    o.push_str(&c);
    o.push_str("<div class='foot'>Rapport genere par NavForensics. Bases ouvertes en lecture seule sur copie (-wal/-shm inclus). Aucun secret dechiffre. Horodatages convertis depuis les referentiels propres a chaque navigateur. Les liens signales sont des indicateurs automatiques a verifier.</div>");
    o.push_str("</div></div>");
    o.push_str("<a class='totop' href='#top' title='Haut de page'>&#8593;</a>");
    o.push_str("</body></html>");
    std::fs::write(path, o).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn map_popup_label_is_html_escaped() {
        let mut p = Row::new();
        p.set("Latitude", Cell::text("48.8"));
        p.set("Longitude", Cell::text("2.3"));
        p.set("Lieu", Cell::text("<img src=x onerror=alert(1)>"));
        let html = render_map(&[p]);
        assert!(!html.contains("<img"));
        assert!(html.contains("&lt;img"));
    }
}
