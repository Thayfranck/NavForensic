//! Images logiques AccessData AD1 (FTK Imager « Custom Content Image »),
//! segments `.ad2`, `.ad3`… compris, lues par la crate `ad1-core`.
//!
//! Un AD1 est un conteneur de fichiers et de dossiers, sans partition ni
//! système de fichiers : les fichiers utiles (bases reconnues par leur nom ou
//! leur en-tête, sidecars, dossiers LevelDB / IndexedDB) sont copiés vers un
//! dossier temporaire en gardant leur arborescence, puis triés par
//! `scan_folder` comme une source « Dossier ».

use crate::deepscan::{FsEntry, VolumeFs};
use ::ad1::{Ad1Entry, Ad1Reader};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

/// Vrai si le fichier est un AD1 (y compris chiffré, pour un message clair).
pub fn is_ad1(path: &Path) -> bool {
    let mut head = [0u8; 15];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok()
        && (&head == b"ADSEGMENTEDFILE" || head.starts_with(b"ADCRYPT"))
}

/// Arborescence d'un AD1, indexée par chemin normalisé (`/`, noms sûrs).
pub struct Ad1Vol {
    r: Ad1Reader,
    by_path: HashMap<String, usize>,
    children: HashMap<String, Vec<usize>>,
    paths: Vec<String>,
}

/// `C:\Users\bob` ou `root/x` -> `C_/Users/bob`, `root/x` (sans traversée).
fn norm(p: &str) -> String {
    p.split(['/', '\\']).filter_map(crate::e01::safe_name).filter(|s| s != "..").collect::<Vec<_>>().join("/")
}

impl Ad1Vol {
    pub fn open(path: &Path) -> R<Ad1Vol> {
        let r = Ad1Reader::open(path).map_err(|e| match e {
            ::ad1::Ad1Error::Unsupported(_) => {
                "AD1 chiffré (ADCRYPT) : non pris en charge, déchiffrez-le d'abord avec FTK Imager.".to_string()
            }
            e => format!("Image AD1 illisible : {e}"),
        })?;
        let paths: Vec<String> = r.entries().iter().map(|e| norm(&e.path)).collect();
        let mut by_path = HashMap::new();
        let mut children: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, p) in paths.iter().enumerate() {
            by_path.entry(p.clone()).or_insert(i);
            let parent = p.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            children.entry(parent.to_string()).or_default().push(i);
        }
        Ok(Ad1Vol { r, by_path, children, paths })
    }

    /// Segments annoncés mais absents (fichiers `.adN` manquants).
    pub fn missing_segments(&self) -> Vec<u32> {
        self.r.missing_segments()
    }

    fn read_entry(&self, e: &Ad1Entry, cap: u64) -> Option<Vec<u8>> {
        if e.is_dir || e.size > cap {
            return None;
        }
        let mut v = vec![0u8; e.size as usize];
        let mut off = 0;
        while off < v.len() {
            match self.r.read_at(e, off as u64, &mut v[off..]) {
                Ok(0) | Err(_) => return None,
                Ok(n) => off += n,
            }
        }
        Some(v)
    }

    fn head(&self, e: &Ad1Entry) -> Vec<u8> {
        let mut b = [0u8; 16];
        let n = self.r.read_at(e, 0, &mut b).unwrap_or(0);
        b[..n].to_vec()
    }
}

impl VolumeFs for Ad1Vol {
    fn list(&mut self, rel: &str) -> Vec<FsEntry> {
        let rel = norm(rel);
        self.children
            .get(&rel)
            .into_iter()
            .flatten()
            .map(|&i| {
                let e = &self.r.entries()[i];
                let name = self.paths[i].rsplit('/').next().unwrap_or_default().to_string();
                FsEntry { name, is_dir: e.is_dir, size: e.size }
            })
            .collect()
    }

    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>> {
        let e = &self.r.entries()[*self.by_path.get(&norm(rel))?];
        self.read_entry(e, cap)
    }

    fn modified(&mut self, rel: &str) -> Option<i64> {
        ad1_time(self.r.entries()[*self.by_path.get(&norm(rel))?].modified.as_deref()?)
    }
}

/// Horodatage AD1 `YYYYMMDDThhmmss[.ffffff]` (UTC) → ms Unix.
fn ad1_time(s: &str) -> Option<i64> {
    let t = chrono::NaiveDateTime::parse_from_str(s.get(..15)?, "%Y%m%dT%H%M%S").ok()?;
    Some(t.and_utc().timestamp_millis())
}

/// Noms de fichiers de profil reconnus sans lire leur contenu.
fn wanted_by_name(path: &str) -> bool {
    let lp = path.to_ascii_lowercase();
    let name = lp.rsplit('/').next().unwrap_or_default();
    lp.split('/').any(|s| s.contains("leveldb") || s == "indexeddb" || s.ends_with(".indexeddb"))
        || ["-wal", "-shm", "-journal", ".localstorage"].iter().any(|s| name.ends_with(s))
        || name.starts_with("webcachev")
        || name.starts_with("torrc")
        || name.starts_with("sitesecurityservicestate")
}

/// En-têtes que `detect` sait exploiter (SQLite, SNSS, mozLz4, ESE, plist, JSON, état Tor).
fn wanted_by_head(head: &[u8], size: u64) -> bool {
    let t = head.iter().position(|b| !b.is_ascii_whitespace()).map_or(&[][..], |i| &head[i..]);
    head.starts_with(b"SQLite format 3\0")
        || head.starts_with(b"SNSS")
        || head.starts_with(b"mozLz4")
        || head.starts_with(b"bplist00")
        || (head.len() >= 8 && head[4..8] == [0xef, 0xcd, 0xab, 0x89])
        || ((t.starts_with(b"{") || t.starts_with(b"<?xml") || t.starts_with(b"<plist")) && size < 64 << 20)
        || crate::tor::is_tor_state(head)
}

/// Copie les fichiers de navigateur de l'AD1 sous `out_dir/ad1/` et renvoie
/// ceux que `scan_folder` reconnaît.
pub fn extract(image_path: &str, out_dir: &Path, progress: &dyn Fn(&str)) -> R<Vec<PathBuf>> {
    progress("Ouverture de l'image AD1…");
    let vol = Ad1Vol::open(Path::new(image_path))?;
    let missing = vol.missing_segments();
    if !missing.is_empty() {
        progress(&format!("Segments AD1 absents : {missing:?} (fichiers concernés illisibles)"));
    }
    let root = out_dir.join("ad1");
    let entries = vol.r.entries();
    let total = entries.len();
    let mut copied = 0;
    for (i, e) in entries.iter().enumerate() {
        if crate::cancel::requested() {
            return Err(crate::cancel::MSG.into());
        }
        if i % 5000 == 0 {
            progress(&format!("AD1 : {i}/{total} éléments parcourus…"));
        }
        let p = &vol.paths[i];
        let ext = p.rsplit_once('.').map(|(_, x)| x.to_ascii_lowercase()).unwrap_or_default();
        // Logiciels P2P : artefacts, exécutable (version) et désinstalleur (date).
        let p2p = !e.is_dir && e.size > 0 && (crate::p2p::wanted(p) || crate::comms::wanted(p) || crate::winact::wanted(p));
        if !p2p && (e.is_dir || e.size == 0 || crate::deepscan::EXCLUDED_EXT.contains(&ext.as_str())) {
            continue;
        }
        if !p2p && !wanted_by_name(p) && !wanted_by_head(&vol.head(e), e.size) {
            continue;
        }
        let Some(data) = vol.read_entry(e, crate::e01::MAX_FILE as u64) else { continue };
        let dest = root.join(p);
        if dest.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&dest, data).is_ok() {
            crate::p2p::set_mtime(&dest, e.modified.as_deref().and_then(ad1_time));
            copied += 1;
        }
    }
    let found: Vec<PathBuf> = crate::scan_folder(&root.to_string_lossy()).into_iter().map(PathBuf::from).collect();
    progress(&format!("{copied} fichier(s) copié(s), {} artefact(s) de navigateur ou P2P reconnu(s).", found.len()));
    if found.is_empty() {
        return Err("Aucun artefact de navigateur ni de logiciel P2P dans l'image AD1.".into());
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ::ad1::testfix::{build, Node};

    fn sqlite_with(table: &str) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("db");
        let c = rusqlite::Connection::open(&p).unwrap();
        c.execute_batch(table).unwrap();
        drop(c);
        std::fs::read(p).unwrap()
    }

    #[test]
    fn extrait_un_profil_chrome_d_un_ad1() {
        let history = sqlite_with(
            "CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER);
             CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER, from_visit INTEGER, transition INTEGER);
             CREATE TABLE meta(key TEXT, value TEXT);
             INSERT INTO urls VALUES(1,'https://exemple.fr/','Exemple',1,0,13300000000000000,0);",
        );
        let tree = Node::Dir(
            "C:",
            vec![Node::Dir(
                "Users",
                vec![Node::Dir(
                    "bob",
                    vec![
                        Node::File("photo.jpg", b"SQLite format 3\0 pas lu".to_vec()),
                        Node::File("notes.txt", b"rien".to_vec()),
                        Node::Dir("Google", vec![Node::Dir("Chrome", vec![Node::Dir("Default", vec![Node::File("History", history)])])]),
                    ],
                )],
            )],
        );
        let dir = tempfile::tempdir().unwrap();
        let img = dir.path().join("preuve.ad1");
        std::fs::write(&img, build(tree).bytes).unwrap();
        assert!(is_ad1(&img));

        let mut vol = Ad1Vol::open(&img).unwrap();
        let names: Vec<String> = vol.list("C_/Users/bob").into_iter().map(|e| e.name).collect();
        assert!(names.contains(&"Google".to_string()) && names.contains(&"notes.txt".to_string()), "{names:?}");
        assert_eq!(vol.read("C_/Users/bob/notes.txt", 100).unwrap(), b"rien");

        let out = dir.path().join("out");
        let found = extract(&img.to_string_lossy(), &out, &|_| {}).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0].ends_with("C_/Users/bob/Google/Chrome/Default/History"));
        assert!(!out.join("ad1/C_/Users/bob/photo.jpg").exists(), "extension exclue");
        assert!(!out.join("ad1/C_/Users/bob/notes.txt").exists());
    }

    #[test]
    fn ad1_chiffre_message_clair() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.ad1");
        std::fs::write(&p, [b"ADCRYPT\0".as_slice(), &[0u8; 1024]].concat()).unwrap();
        assert!(is_ad1(&p));
        assert!(Ad1Vol::open(&p).err().unwrap().contains("ADCRYPT"));
    }

    #[test]
    fn norm_sans_traversee() {
        assert_eq!(norm(r"C:\Users\..\bob"), "C_/Users/bob");
        assert_eq!(norm("root//a/"), "root/a");
    }
}
