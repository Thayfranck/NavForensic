//! Analyse approfondie : parcours générique d'un volume (NTFS, ext4, FAT ou dossier local).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub const DEEP_MAX_BYTES: u64 = 32 * 1024 * 1024;
const MAX_DEPTH: usize = 64;
/// Garde-fou contre un volume corrompu : au-delà, le parcours s'arrête.
const MAX_ENTRIES: u64 = 20_000_000;
const EXCLUDED_DIRS: &[&str] = &[
    "windows", "program files", "program files (x86)", "programdata/microsoft",
    "system volume information", "proc", "sys", "system",
];
const EXCLUDED_EXTS: &[&str] = &[
    "exe", "dll", "sys", "mui", "cat", "msi", "cab", "jpg", "jpeg", "png", "gif", "bmp", "ico", "webp", "heic", "tif",
    "tiff", "mp3", "mp4", "m4a", "avi", "mkv", "mov", "wmv", "wav", "flac", "ogg", "iso", "vmdk", "vhd", "vhdx", "pf",
    "etl", "evtx",
];
const EXCLUDED_FILES: &[&str] = &["pagefile.sys", "hiberfil.sys", "swapfile.sys"];

pub struct FsEntry {
    pub name: String,
    pub is_dir: bool,
    pub size: u64,
    /// Identifiant du répertoire sur le volume (cluster FAT, enregistrement MFT) ; `None` si inconnu.
    pub id: Option<u64>,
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
                Some(FsEntry { name: e.file_name().to_string_lossy().into_owned(), is_dir: m.is_dir(), size: m.len(), id: None })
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

/// Visiteur de `walk` : (volume, chemin relatif, entrée, zone exclue).
/// En zone exclue (`Windows`, `Program Files`…), seuls les noms et les fichiers de configuration Tor comptent.
pub type Visit<'a> = dyn FnMut(&mut dyn VolumeFs, &str, &FsEntry, bool) + 'a;

struct WalkState {
    n: u64,
    entries: u64,
    seen_dirs: HashSet<u64>,
    stopped: bool,
}

pub fn walk(fs: &mut dyn VolumeFs, visit: &mut Visit, progress: &dyn Fn(&str)) {
    let mut st = WalkState { n: 0, entries: 0, seen_dirs: HashSet::new(), stopped: false };
    walk_dir(fs, "", 0, false, &mut st, visit, progress);
}

fn walk_dir(
    fs: &mut dyn VolumeFs,
    dir: &str,
    depth: usize,
    excluded: bool,
    st: &mut WalkState,
    visit: &mut Visit,
    progress: &dyn Fn(&str),
) {
    if depth >= MAX_DEPTH {
        return;
    }
    for e in fs.list(dir) {
        if st.stopped {
            return;
        }
        st.entries += 1;
        if st.entries > MAX_ENTRIES {
            st.stopped = true;
            progress(&format!("{MAX_ENTRIES} entrées atteintes — parcours interrompu (volume anormal ?)"));
            return;
        }
        let rel = if dir.is_empty() { e.name.clone() } else { format!("{dir}/{}", e.name) };
        if !e.is_dir && EXCLUDED_FILES.contains(&e.name.to_ascii_lowercase().as_str()) {
            continue;
        }
        let excl = excluded || is_excluded(&rel);
        if e.is_dir {
            // Une entrée corrompue qui pointe vers un ancêtre ferait reparcourir le volume.
            if e.id.is_some_and(|id| !st.seen_dirs.insert(id)) {
                continue;
            }
            walk_dir(fs, &rel, depth + 1, excl, st, visit, progress);
        } else {
            st.n += 1;
            if st.n % 500 == 0 {
                progress(&format!("{} fichiers parcourus — {dir}", st.n));
            }
            visit(fs, &rel, &e, excl);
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

    /// En zone exclue, seuls `prefs.js`, `torrc*` et les fichiers sans extension (`state`) sont lus.
    pub fn visit(&mut self, fs: &mut dyn VolumeFs, rel: &str, entry: &FsEntry, excluded: bool) {
        let name = entry.name.to_ascii_lowercase();
        let wanted = !excluded || name == "prefs.js" || name.starts_with("torrc") || !name.contains('.');
        let cap = if entry.name == "prefs.js" { 4 << 20 } else { 1 << 20 };
        let data = if !wanted || entry.size == 0 || entry.size > cap { None } else { fs.read(rel, entry.size) };
        self.visit_data(fs, rel, entry, data.as_deref());
    }

    /// Comme `visit`, mais avec les octets déjà lus (`None` : seuls les noms sont testés).
    pub fn visit_data(&mut self, fs: &mut dyn VolumeFs, rel: &str, entry: &FsEntry, data: Option<&[u8]>) {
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
        let Some(data) = data else { return };
        if data.is_empty() || data.len() > if is_prefs { 4 << 20 } else { 1 << 20 } {
            return;
        }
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
    walk(fs, &mut |f, rel, e, excl| sc.visit(f, rel, e, excl), progress);
    sc.finish()
}

pub struct DeepScan {
    pub tor: Vec<TorHit>,
    /// (chemin[!sous-partie], adresse trouvée)
    pub onions: Vec<(String, crate::onion::OnionHit)>,
    pub extracted: Vec<PathBuf>,
    pub files_seen: u64,
    pub skipped_large: u64,
}

fn ext_excluded(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, e)| EXCLUDED_EXTS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Un seul parcours : signatures Tor et adresses .onion, chaque fichier lu une seule fois.
pub fn deep_scan_fs(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> DeepScan {
    let mut sc = TorScanner::new(out);
    let (mut onions, mut seen) = (vec![], HashSet::new());
    let (mut files_seen, mut skipped_large) = (0u64, 0u64);
    walk(
        fs,
        &mut |f, rel, e, excluded| {
            files_seen += 1;
            if excluded {
                // Zone système : détection Tor seulement, aucune recherche .onion.
                sc.visit(f, rel, e, true);
                return;
            }
            if e.size > DEEP_MAX_BYTES {
                skipped_large += 1;
                sc.visit_data(f, rel, e, None);
                return;
            }
            // Les extensions exclues ne sont lues que si elles peuvent encore porter une signature (torrc*).
            let skip = ext_excluded(&e.name) && !e.name.to_ascii_lowercase().starts_with("torrc");
            let data = if skip { None } else { f.read(rel, DEEP_MAX_BYTES) };
            sc.visit_data(f, rel, e, data.as_deref());
            let Some(data) = data else { return };
            if skip {
                return;
            }
            for (sub, text) in crate::doctext::texts(&e.name, &data) {
                let file = if sub.is_empty() { rel.to_string() } else { format!("{rel}!{sub}") };
                for h in crate::onion::find_onions(&text) {
                    if seen.insert((file.clone(), h.address.clone(), h.form)) {
                        onions.push((file.clone(), h));
                    }
                }
            }
        },
        progress,
    );
    let (tor, extracted) = sc.finish();
    DeepScan { tor, onions, extracted, files_seen, skipped_large }
}

pub fn deep_scan_image(image_path: &str, out: &Path, progress: &dyn Fn(&str)) -> Result<DeepScan, String> {
    let img = crate::e01::Image::open(Path::new(image_path))?;
    let mut all = DeepScan { tor: vec![], onions: vec![], extracted: vec![], files_seen: 0, skipped_large: 0 };
    for (label, mut fs) in crate::e01::volumes(&img) {
        let dest = out.join(crate::e01::safe_name(&label).unwrap_or_else(|| "volume".into()));
        let s = deep_scan_fs(&mut *fs, &dest, &|m| progress(&format!("{label} — {m}")));
        all.tor.extend(s.tor.into_iter().map(|mut h| {
            h.dir = format!("{label}:{}", h.dir);
            h
        }));
        all.onions.extend(s.onions.into_iter().map(|(f, h)| (format!("{label}:{f}"), h)));
        all.extracted.extend(s.extracted);
        all.files_seen += s.files_seen;
        all.skipped_large += s.skipped_large;
    }
    Ok(all)
}

pub fn deep_scan_artifact(scan: &DeepScan, evidence: &str, source_path: &str) -> crate::model::Artifact {
    use crate::model::{Cell, Category, Row};
    let text = |r: &mut Row, k: &str, v: &str| r.set(k, Cell::Text(v.to_string()));
    let tor_rows = scan
        .tor
        .iter()
        .map(|h| {
            let mut r = Row::new();
            text(&mut r, "Chemin", &h.dir);
            text(&mut r, "Signature", h.signature);
            text(&mut r, "Dissimule", if h.hidden { "Oui" } else { "Non" });
            r
        })
        .collect();
    let onion_rows = scan
        .onions
        .iter()
        .map(|(file, h)| {
            let mut r = Row::new();
            text(&mut r, "Adresse", &h.address);
            text(&mut r, "Forme", h.form);
            text(&mut r, "v3 valide", match h.v3_valid { Some(true) => "Oui", Some(false) => "Non", None => "—" });
            text(&mut r, "Fichier", file);
            text(&mut r, "Contexte", &h.context);
            r
        })
        .collect();
    crate::model::Artifact {
        evidence: evidence.into(),
        path: source_path.into(),
        sha256: "—".into(),
        browser: "Analyse approfondie".into(),
        kind: "Volume complet".into(),
        categories: vec![
            Category::new("Emplacements Tor", &["Chemin", "Signature", "Dissimule"], tor_rows),
            Category::new("Liens .onion (documents)", &["Adresse", "Forme", "v3 valide", "Fichier", "Contexte"], onion_rows),
        ],
        notes: vec![format!("{} fichiers parcourus, {} ignorés (> 32 Mio).", scan.files_seen, scan.skipped_large)],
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
        touch(t.path(), "pagefile.sys", b"x");
        let mut seen = vec![];
        walk(&mut LocalDir(t.path().into()), &mut |_, rel, _, ex| seen.push((rel.to_string(), ex)), &|_| {});
        seen.sort();
        let s = |r: &str, ex| (r.to_string(), ex);
        assert_eq!(seen, [s("Users/u/Desktop/d.docx", false), s("Windows/x.txt", true), s("a/b/c.txt", false)]);
    }

    /// Volume factice : "a/b" contient "loop", répertoire de même identifiant que "a".
    struct Cycle;
    impl VolumeFs for Cycle {
        fn list(&mut self, rel: &str) -> Vec<FsEntry> {
            let d = |n: &str, id| FsEntry { name: n.into(), is_dir: true, size: 0, id: Some(id) };
            let f = |n: &str| FsEntry { name: n.into(), is_dir: false, size: 1, id: None };
            match rel.rsplit('/').next().unwrap() {
                "" => vec![d("a", 1), f("r.txt")],
                "a" | "loop" => vec![d("b", 2), f("x.txt")],
                "b" => vec![d("loop", 1), f("y.txt")],
                _ => vec![],
            }
        }
        fn read(&mut self, _: &str, _: u64) -> Option<Vec<u8>> {
            None
        }
    }

    #[test]
    fn walk_termine_sur_cycle_de_repertoires() {
        let mut seen = vec![];
        walk(&mut Cycle, &mut |_, rel, _, _| seen.push(rel.to_string()), &|_| {});
        seen.sort();
        assert_eq!(seen, ["a/b/y.txt", "a/x.txt", "r.txt"]);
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
