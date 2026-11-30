//! Analyse approfondie : parcours générique d'un volume (NTFS, ext4, FAT ou dossier local).

use std::path::PathBuf;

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
