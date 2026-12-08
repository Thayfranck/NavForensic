//! Logiciels de communication (messageries, visioconférence, IRC, réseaux anonymes).
//!
//! Même modèle que `p2p` : chaque fichier reconnu devient un artefact ordinaire dont
//! le « navigateur » est le nom du logiciel ; l'interface les range dans un bloc
//! « Communications ». Formats écrits d'après la documentation publique, non validés
//! sur des fichiers réels.

mod session;

use crate::model::Artifact;
use std::path::Path;

pub const SESSION: &str = "Session";

pub const CAT_ACCOUNTS: &str = "Comptes";
pub const CAT_CONVERSATIONS: &str = "Conversations";
pub const CAT_MESSAGES: &str = "Messages";

/// Vrai si `name` est un logiciel de communication (bloc « Communications »).
pub fn is_comm(name: &str) -> bool {
    name == SESSION
}

/// Dossier qui mérite d'être parcouru lors d'une collecte (nom en minuscules).
pub fn software_dir(dir_lower: &str) -> bool {
    dir_lower == "session"
}

fn norm(p: &str) -> String {
    p.replace('\\', "/").to_lowercase()
}

/// Nature d'un fichier d'après son seul chemin.
fn kind_of(lp: &str) -> Option<&'static str> {
    session::kind_of(lp)
}

/// Fichier à copier depuis une image (artefacts et fichiers qui les accompagnent).
pub fn wanted(path: &str) -> bool {
    let lp = norm(path);
    kind_of(&lp).is_some() || session::companion(&lp)
}

/// Reconnaissance d'un fichier (chemin, puis contrôle léger du contenu).
pub fn detect(path: &Path) -> Option<&'static str> {
    let kind = kind_of(&norm(&path.to_string_lossy()))?;
    let mut head = [0u8; 16];
    let n = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).ok()?;
    let ok = match kind {
        "comm_session_config" => head[..n].iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'{'),
        "comm_session_exe" => head[..n].starts_with(b"MZ"),
        _ => n == 16,
    };
    ok.then_some(kind)
}

pub fn load(kind: &str, path_str: &str, evidence: String, sha256: String) -> Result<Artifact, String> {
    let path = Path::new(path_str);
    let (soft, label, categories, mut notes) = match kind {
        k if k.starts_with("comm_session_") => session::load(k, path)?,
        _ => return Err(format!("type inconnu : {kind}")),
    };
    let categories: Vec<_> = categories.into_iter().filter(|c| !c.rows.is_empty()).collect();
    if categories.is_empty() && notes.is_empty() {
        notes.push("Aucune donnee exploitable trouvee.".to_string());
    }
    Ok(Artifact { evidence, path: path_str.to_string(), sha256, browser: soft.to_string(), kind: label, categories, notes })
}

pub const COMMS_COLUMNS: &[&str] = &[
    "Logiciel", "Compte", "Version", "Installation", "Premiere activite", "Derniere activite", "Conversations", "Messages", "Source",
];

/// Synthèse : une ligne par compte trouvé (artefact portant une catégorie « Comptes »),
/// avec l'activité datée et les volumes de ce même artefact ; un logiciel sans compte
/// lisible donne une ligne « compte inconnu » couvrant tous ses artefacts.
pub fn build_comms(arts: &[Artifact]) -> Vec<crate::model::Row> {
    use crate::model::{Cell, Row};
    let count = |set: &[&Artifact], name: &str| -> i64 {
        set.iter().flat_map(|a| &a.categories).filter(|c| c.name == name).map(|c| c.rows.len() as i64).sum()
    };
    let span = |set: &[&Artifact]| {
        let t: Vec<i64> = set
            .iter()
            .flat_map(|a| &a.categories)
            .flat_map(|c| c.rows.iter().flat_map(|r| c.columns.iter().filter_map(|k| r.get(k).and_then(Cell::time_ms))))
            .collect();
        (t.iter().min().copied(), t.iter().max().copied())
    };
    let mut softs: Vec<&str> = Vec::new();
    for a in arts.iter().filter(|a| is_comm(&a.browser)) {
        if !softs.contains(&a.browser.as_str()) {
            softs.push(&a.browser);
        }
    }
    let mut out = Vec::new();
    for soft in softs {
        let all: Vec<&Artifact> = arts.iter().filter(|a| a.browser == soft).collect();
        let (version, installed) = crate::p2p::version_install(arts, soft);
        let mut push = |account: Option<String>, set: &[&Artifact]| {
            let (first, last) = span(set);
            let mut r = Row::new();
            r.set("Logiciel", Cell::text(soft));
            r.set("Compte", Cell::text(account.unwrap_or_else(|| "(compte inconnu)".into())));
            r.set("Version", Cell::opt_text(version.clone()));
            r.set("Installation", Cell::opt_time(installed));
            r.set("Premiere activite", Cell::opt_time(first));
            r.set("Derniere activite", Cell::opt_time(last));
            r.set("Conversations", Cell::Int(count(set, CAT_CONVERSATIONS)));
            r.set("Messages", Cell::Int(count(set, CAT_MESSAGES)));
            r.set("Source", Cell::text(set.iter().map(|a| a.kind.as_str()).collect::<Vec<_>>().join(" ; ")));
            out.push(r);
        };
        let with_account: Vec<&Artifact> = all.iter().copied().filter(|a| a.categories.iter().any(|c| c.name == CAT_ACCOUNTS)).collect();
        if with_account.is_empty() {
            push(None, &all);
        }
        for a in with_account {
            for c in a.categories.iter().filter(|c| c.name == CAT_ACCOUNTS) {
                for r in &c.rows {
                    let id = c.columns.iter().find_map(|k| r.get(k).filter(|v| !matches!(v, Cell::Null)).map(Cell::as_search));
                    push(id, &[a]);
                }
            }
        }
    }
    out
}
