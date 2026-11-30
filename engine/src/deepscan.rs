//! Analyse approfondie : parcours générique d'un volume (NTFS, ext4, FAT ou dossier local).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const DEEP_MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
const EXCLUDED_DIRS: &[&str] = &[
    "windows", "program files", "program files (x86)", "programdata/microsoft",
    "system volume information", "proc", "sys", "system",
];
const EXCLUDED_FILES: &[&str] = &["pagefile.sys", "hiberfil.sys", "swapfile.sys"];

pub struct FsEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
}

pub trait VolumeFs {
    /// `rel` : "" = racine, séparateur "/".
    fn list(&mut self, rel: &str) -> Vec<FsEntry>;
    /// `None` si absent ou si la taille dépasse `cap` (rien n'est alors lu).
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>>;
}

/// Dossier local (tests et sources hors image).
pub struct LocalDir(pub PathBuf);

impl VolumeFs for LocalDir {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let Ok(rd) = std::fs::read_dir(self.0.join(rel)) else { return vec![] };
        rd.flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some(FsEntry { name: e.file_name().to_string_lossy().into_owned(), is_dir: m.is_dir(), size: m.len() })
            })
            .collect()
    }
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let p = self.0.join(rel);
        if std::fs::metadata(&p).ok()?.len() > cap {
            return None;
        }
        std::fs::read(p).ok()
    }
}

/// Dossiers (relatifs à la racine du volume) et fichiers système ignorés.
pub fn is_excluded(rel: &str) -> bool {
    let low = rel.to_ascii_lowercase();
    let low = low.trim_matches('/');
    let last = low.rsplit('/').next().unwrap_or("");
    EXCLUDED_FILES.contains(&last)
        || EXCLUDED_DIRS.iter().any(|d| low == *d || low.strip_prefix(d).is_some_and(|r| r.starts_with('/')))
}

pub fn walk(
    fs: &mut dyn VolumeFs,
    visit: &mut dyn FnMut(&mut dyn VolumeFs, &str, &FsEntry),
    progress: &dyn Fn(&str),
) {
    let mut n = 0usize;
    walk_dir(fs, "", 0, &mut n, visit, progress);
}

fn walk_dir(
    fs: &mut dyn VolumeFs,
    dir: &str,
    depth: usize,
    n: &mut usize,
    visit: &mut dyn FnMut(&mut dyn VolumeFs, &str, &FsEntry),
    progress: &dyn Fn(&str),
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for e in fs.list(dir) {
        let rel = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
        if is_excluded(&rel) {
            continue;
        }
        if e.is_dir {
            walk_dir(fs, &rel, depth + 1, n, visit, progress);
        } else {
            *n += 1;
            if *n % 500 == 0 {
                progress(&format!("{n} fichiers parcourus — {dir}"));
            }
            visit(fs, &rel, &e);
        }
    }
}

pub struct TorHit {
    pub dir: String,
    pub signature: &'static str,
    /// Aucun composant du chemin ne ressemble à Tor Browser : dossier renommé ou déplacé.
    pub hidden: bool,
}

/// Visiteur de `walk` : détecte les signatures Tor et copie les dossiers concernés sous `out/deep/`.
pub struct TorScanner {
    out: PathBuf,
    hits: Vec<TorHit>,
    seen: HashSet<(String, &'static str)>,
    copied_dirs: HashSet<String>,
    copied: Vec<PathBuf>,
}

fn is_hidden(dir: &str) -> bool {
    !dir.split('/').any(crate::e01::is_tor_dir) && !dir.to_ascii_lowercase().contains("torbrowser")
}

impl TorScanner {
    pub fn new(out: &Path) -> Self {
        Self { out: out.into(), hits: vec![], seen: HashSet::new(), copied_dirs: HashSet::new(), copied: vec![] }
    }

    fn hit(&mut self, dir: &str, signature: &'static str) -> bool {
        if !self.seen.insert((dir.to_string(), signature)) {
            return false;
        }
        self.hits.push(TorHit { dir: dir.to_string(), signature, hidden: is_hidden(dir) });
        true
    }

    pub fn visit(&mut self, fs: &mut dyn VolumeFs, rel: &str, entry: &FsEntry) {
        static TREE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        static EXE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        let tree = TREE.get_or_init(|| {
            regex::Regex::new(r"(?i)(?:^|/)(?:browser/torbrowser/data/(?:browser|tor)|torbrowser-data)(?:/|$)").unwrap()
        });
        let exe = EXE.get_or_init(|| {
            regex::Regex::new(r"(?i)^(?:tor|lyrebird|obfs4proxy|snowflake-client|conjure-client)(?:\.exe)?$").unwrap()
        });
        let dir = rel.rsplit_once('/').map_or("", |(d, _)| d);
        let name = entry.name.as_str();

        // Le dossier signalé est le plus court préfixe qui vérifie la règle (un hit par arborescence).
        if let Some(m) = tree.find(dir) {
            self.hit(dir[..m.end()].trim_end_matches('/'), "Arborescence Tor Browser");
        }
        if exe.is_match(name) {
            self.hit(dir, "Executable Tor / transport");
        }
        let is_prefs = name == "prefs.js";
        // shortcut: VolumeFs n'a pas de lecture partielle, tout fichier <= 1 Mio est lu en entier ; à revoir si le parcours est lent.
        if entry.size == 0 || entry.size > if is_prefs { 4 << 20 } else { 1 << 20 } {
            return;
        }
        let Some(data) = fs.read(rel, entry.size) else { return };
        let mut found = false;
        if is_prefs && crate::is_tor_prefs(&String::from_utf8_lossy(&data)) {
            found |= self.hit(dir, "Profil Tor Browser (prefs.js)");
        }
        if data.len() <= 1 << 20 && crate::tor::is_tor_state(&data[..data.len().min(16)]) {
            found |= self.hit(dir, "Fichier state Tor");
        }
        if data.len() <= 64 * 1024
            && (name.to_ascii_lowercase().starts_with("torrc") || !name.contains('.'))
            && crate::tor::is_torrc_text(&String::from_utf8_lossy(&data))
        {
            found |= self.hit(dir, "Configuration torrc");
        }
        if found {
            self.copy_dir(fs, dir);
        }
    }

    fn copy_dir(&mut self, fs: &mut dyn VolumeFs, dir: &str) {
        if !self.copied_dirs.insert(dir.to_string()) {
            return;
        }
        let mut dest = self.out.join("deep");
        for c in dir.split('/').filter(|c| !c.is_empty()) {
            dest.push(crate::e01::safe_name(c).unwrap_or_else(|| "_".into()));
        }
        for e in fs.list(dir) {
            let base = e.name.strip_suffix("-wal").or_else(|| e.name.strip_suffix("-shm")).unwrap_or(&e.name);
            let sidecar = base != e.name;
            if e.is_dir || !(crate::e01::FIREFOX_FILES.contains(&base) || crate::e01::TOR_FILES.contains(&base)) {
                continue;
            }
            let src = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
            let (Some(data), Some(n)) = (fs.read(&src, DEEP_MAX_BYTES), crate::e01::safe_name(&e.name)) else { continue };
            let _ = std::fs::create_dir_all(&dest);
            if std::fs::write(dest.join(&n), data).is_ok() && !sidecar {
                self.copied.push(dest.join(n));
            }
        }
    }

    pub fn finish(self) -> (Vec<TorHit>, Vec<PathBuf>) {
        (self.hits, self.copied)
    }
}

pub fn scan_tor(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> (Vec<TorHit>, Vec<PathBuf>) {
    let mut sc = TorScanner::new(out);
    walk(fs, &mut |f, rel, e| sc.visit(f, rel, e), progress);
    sc.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(root: &std::path::Path, rel: &str, data: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    #[test]
    fn walk_visite_tout_sauf_exclus() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "a/b/c.txt", b"x");
        touch(t.path(), "Windows/x.txt", b"x");
        touch(t.path(), "Users/u/Desktop/d.docx", b"x");
        let mut seen = vec![];
        walk(&mut LocalDir(t.path().into()), &mut |_, rel, _| seen.push(rel.to_string()), &|_| {});
        seen.sort();
        assert_eq!(seen, ["Users/u/Desktop/d.docx", "a/b/c.txt"]);
    }

    #[test]
    fn read_refuse_au_dela_du_plafond() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "f", &[0u8; 10]);
        let mut fs = LocalDir(t.path().into());
        assert!(fs.read("f", 5).is_none());
        assert_eq!(fs.read("f", 10).unwrap().len(), 10);
    }

    #[test]
    fn exclusions() {
        for p in ["windows/system32", "Program Files (x86)/x", "pagefile.sys"] {
            assert!(is_excluded(p), "{p}");
        }
        for p in ["$Recycle.Bin/S-1/x", "Users/u/Documents"] {
            assert!(!is_excluded(p), "{p}");
        }
    }
}
