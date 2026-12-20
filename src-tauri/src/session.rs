//! Dossier temporaire propre à cette fenêtre de NavForensics.
//!
//! Les fichiers extraits (bases, cookies, identifiants du scellé) ne doivent pas rester
//! sur le poste, mais une fenêtre ne doit pas effacer ceux d'une autre. Chaque instance
//! range donc ses extractions dans `navforensics_session_*`, avec un fichier verrouillé
//! tant qu'elle tourne : seul un dossier au verrou libre est abandonné, donc supprimable.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const PREFIX: &str = "navforensics_session_";
const LOCK: &str = ".lock";
/// Délai laissé à une autre fenêtre entre la création de son dossier et son verrou.
const GRACE: Duration = Duration::from_secs(60);

struct Session {
    dir: PathBuf,
    _lock: File,
}

impl Session {
    fn open(base: &Path) -> std::io::Result<Session> {
        let pid = std::process::id();
        for i in 0.. {
            let dir = base.join(format!("{PREFIX}{pid}_{i}"));
            match std::fs::create_dir(&dir) {
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                r => r?,
            }
            let lock = File::create(dir.join(LOCK))?;
            // Verrou pris entre-temps : une autre fenêtre est en train de purger ce dossier.
            if lock.try_lock().is_ok() && dir.join(LOCK).exists() {
                return Ok(Session { dir, _lock: lock });
            }
        }
        unreachable!()
    }

    /// Vide ce dossier, puis supprime les sessions abandonnées et les restes des versions antérieures.
    fn purge(&self, base: &Path) {
        for e in entries(&self.dir).filter(|e| e.file_name() != LOCK) {
            remove(&e.path());
        }
        for e in entries(base) {
            let (p, name) = (e.path(), e.file_name().to_string_lossy().into_owned());
            let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
            let stale = if name.starts_with(PREFIX) {
                is_dir && p != self.dir && abandoned(&p)
            } else {
                is_dir && name.starts_with("navforensics_") || !is_dir && name.starts_with("navforensics_poste_local")
            };
            if stale {
                remove(&p);
            }
        }
    }
}

fn entries(dir: &Path) -> impl Iterator<Item = std::fs::DirEntry> {
    std::fs::read_dir(dir).into_iter().flatten().flatten()
}

fn remove(p: &Path) {
    let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
}

fn abandoned(dir: &Path) -> bool {
    match File::open(dir.join(LOCK)) {
        Ok(f) => f.try_lock().is_ok(),
        // Sans verrou : session en cours de création, sauf si le dossier est ancien.
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::metadata(dir).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|d| d > GRACE))
        }
        Err(_) => false,
    }
}

fn current() -> Result<&'static Session, String> {
    static SESSION: OnceLock<Result<Session, String>> = OnceLock::new();
    SESSION
        .get_or_init(|| Session::open(&std::env::temp_dir()).map_err(|e| format!("Dossier temporaire indisponible : {e}")))
        .as_ref()
        .map_err(Clone::clone)
}

/// Emplacement `name` dans le dossier de cette fenêtre (non créé).
pub fn scratch(name: &str) -> Result<PathBuf, String> {
    Ok(current()?.dir.join(name))
}

/// Supprime les extractions de cette fenêtre et celles laissées par une fenêtre fermée. Appelé
/// quand plus aucune source ne les référence (démarrage, « Tout effacer », ouverture d'un cas).
pub fn purge() {
    if let Ok(s) = current() {
        s.purge(&std::env::temp_dir());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn purge_epargne_une_autre_fenetre_ouverte() {
        let t = tempfile::tempdir().unwrap();
        let fill = |s: &Session| {
            let d = s.dir.join("navforensics_src_1_0");
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("History"), "x").unwrap();
            d
        };
        let (a, b) = (Session::open(t.path()).unwrap(), Session::open(t.path()).unwrap());
        let (da, db) = (fill(&a), fill(&b));
        let legacy = t.path().join("navforensics_e01_17");
        std::fs::create_dir(&legacy).unwrap();
        let born = t.path().join("navforensics_session_99_0"); // pas encore verrouillée
        std::fs::create_dir(&born).unwrap();
        let other = t.path().join("autre_logiciel");
        std::fs::create_dir(&other).unwrap();

        a.purge(t.path());
        assert!(!da.exists() && a.dir.exists(), "ses propres extractions seulement");
        assert!(db.join("History").exists(), "l'autre fenêtre garde les siennes");
        assert!(!legacy.exists() && born.exists() && other.exists());

        let dir_b = b.dir.clone();
        drop(b); // fenêtre fermée, ou arrêtée brutalement : le système libère le verrou
        a.purge(t.path());
        assert!(!dir_b.exists());
    }

    #[test]
    fn compte_windows_reconnu_sous_le_dossier_de_session() {
        let p = scratch("navforensics_src_17_0").unwrap().join("alice/Chrome/Default/History");
        assert_eq!(navforensics_engine::user_of(&p.to_string_lossy()).as_deref(), Some("alice"));
    }
}
