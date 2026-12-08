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
