//! Cache HTTP Chromium lu par son index : pour chaque élément, l'URL, la date
//! de réponse, le statut, le type, le serveur, la taille et le fichier qui
//! porte le contenu. Deux formats : « blockfile » (`index`, `data_0..3`,
//! `f_xxxxxx`, Windows) et « Simple cache » (`<hash>_0`, Android/Linux/macOS).

use crate::model::{Category, Cell, Row};
use std::path::Path;

pub const CACHE_CATEGORY: &str = "Cache (index : URL, date, type)";
pub const CACHE_COLUMNS: &[&str] = &["URL", "Date", "Statut", "Type", "Taille", "Serveur", "Fichier"];
const BLOCK_MAGIC: u32 = 0xC104_CAC3;
const SIMPLE_MAGIC: u64 = 0xfcfb_6d1b_a772_5c30;
const SIMPLE_EOF: u64 = 0xf4fa_6f45_970d_41d8;
const MAX_FILE: u64 = 64 << 20;

fn u32le(d: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(i..i + 4)?.try_into().ok()?))
}
fn i64le(d: &[u8], i: usize) -> Option<i64> {
    Some(i64::from_le_bytes(d.get(i..i + 8)?.try_into().ok()?))
}

/// URL d'une clé de cache : « 1/0/_dk_<site> <site> <url> » → dernier jeton.
fn key_url(key: &str) -> String {
    key.rsplit(' ').next().unwrap_or(key).to_string()
}

/// En-têtes HTTP (Pickle de HttpResponseInfo) : date de réponse + champs utiles.
struct Info {
    date: Option<i64>,
    status: String,
    ctype: String,
    server: String,
}

fn parse_headers(stream0: &[u8]) -> Info {
    // Pickle : taille u32, flags i32, request_time i64, response_time i64 (µs depuis 1601).
    let date = i64le(stream0, 16).and_then(crate::time::from_webkit).filter(|&ms| ms > 946_684_800_000);
    let mut info = Info { date, status: String::new(), ctype: String::new(), server: String::new() };
    let Some(start) = stream0.windows(5).position(|w| w == b"HTTP/") else { return info };
    let raw = &stream0[start..];
    let end = raw.windows(2).position(|w| w == b"\0\0").unwrap_or(raw.len());
    for (i, h) in raw[..end].split(|&b| b == 0).enumerate() {
        let h = String::from_utf8_lossy(h);
        if i == 0 {
            info.status = h.split_whitespace().nth(1).unwrap_or("").to_string();
        } else if let Some((k, v)) = h.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-type" => info.ctype = v.trim().to_string(),
                "server" => info.server = v.trim().to_string(),
                _ => {}
            }
        }
    }
    info
}

fn row(url: String, info: Info, fallback_date: Option<i64>, size: Option<i64>, file: String) -> Row {
    let mut r = Row::new();
    r.set("URL", Cell::text(url));
    r.set("Date", Cell::opt_time(info.date.or(fallback_date)));
    r.set("Statut", Cell::text(info.status));
    r.set("Type", Cell::text(info.ctype));
    r.set("Taille", Cell::opt_int(size));
    r.set("Serveur", Cell::text(info.server));
    r.set("Fichier", Cell::text(file));
    r
}

// --- Blockfile ---------------------------------------------------------------

struct BlockFiles {
    dir: std::path::PathBuf,
    files: std::collections::HashMap<u32, Vec<u8>>,
}

impl BlockFiles {
    fn file(&mut self, n: u32) -> Option<&Vec<u8>> {
        if !self.files.contains_key(&n) {
            let p = self.dir.join(format!("data_{n}"));
            let d = std::fs::metadata(&p).ok().filter(|m| m.len() <= MAX_FILE).and_then(|_| std::fs::read(&p).ok())?;
            self.files.insert(n, d);
        }
        self.files.get(&n)
    }

    /// Contenu désigné par une adresse de cache (`CacheAddr`) ; (données, nom du fichier).
    fn read(&mut self, addr: u32, len: usize) -> Option<(Vec<u8>, String)> {
        if addr & 0x8000_0000 == 0 {
            return None;
        }
        let ftype = (addr >> 28) & 7;
        if ftype == 0 {
            let name = format!("f_{:06x}", addr & 0x0fff_ffff);
            let p = self.dir.join(&name);
            let m = std::fs::metadata(&p).ok()?;
            if m.len() > MAX_FILE {
                return Some((vec![], name));
            }
            return Some((std::fs::read(p).ok()?, name));
        }
        let bs = match ftype {
            2 => 256,
            3 => 1024,
            4 => 4096,
            _ => return None,
        };
        let n = (addr >> 16) & 0xff;
        let start = 8192 + (addr & 0xffff) as usize * bs;
        let d = self.file(n)?;
        Some((d.get(start..start + len)?.to_vec(), format!("data_{n}")))
    }
}

/// Entrée de l'index blockfile (`data_1`) : clé, date de création, tailles et
/// adresses des flux (0 = en-têtes HTTP, 1 = contenu).
struct BlockEntry {
    key: String,
    created: Option<i64>,
    size: [usize; 2],
    addr: [u32; 2],
}

/// Entrées de l'index blockfile de `bf.dir` (vide si ce n'en est pas un).
fn block_entries(bf: &mut BlockFiles) -> Vec<BlockEntry> {
    let Some(d1) = bf.file(1).cloned() else { return vec![] };
    if u32le(&d1, 0) != Some(BLOCK_MAGIC) {
        return vec![];
    }
    let mut out = Vec::new();
    let mut i = 8192;
    while i + 256 <= d1.len() {
        let e = &d1[i..];
        i += 256;
        let key_len = u32le(e, 32).unwrap_or(0) as usize;
        let created = i64le(e, 24).and_then(crate::time::from_webkit);
        if key_len == 0 || key_len > 4096 || created.is_none_or(|t| t < 946_684_800_000) {
            continue;
        }
        let long_key = u32le(e, 36).unwrap_or(0);
        let key = if long_key != 0 {
            bf.read(long_key, key_len).map(|(k, _)| k)
        } else {
            d1.get(i - 256 + 96..i - 256 + 96 + key_len).map(<[u8]>::to_vec)
        };
        let Some(key) = key.filter(|k| k.iter().all(|&b| (0x20..0x7f).contains(&b))) else { continue };
        let key = String::from_utf8_lossy(&key).into_owned();
        if !key.contains("://") {
            continue;
        }
        let size = |k: usize| u32le(e, 40 + 4 * k).unwrap_or(0) as usize;
        let addr = |k: usize| u32le(e, 56 + 4 * k).unwrap_or(0);
        out.push(BlockEntry { key, created, size: [size(0), size(1)], addr: [addr(0), addr(1)] });
    }
    out
}

fn blockfile(dir: &Path) -> Vec<Row> {
    let mut bf = BlockFiles { dir: dir.to_path_buf(), files: Default::default() };
    let mut out = Vec::new();
    for e in block_entries(&mut bf) {
        let info = bf.read(e.addr[0], e.size[0]).map(|(h, _)| parse_headers(&h)).unwrap_or(Info { date: None, status: String::new(), ctype: String::new(), server: String::new() });
        let a = e.addr[1];
        let file = if a & 0x8000_0000 != 0 {
            if (a >> 28) & 7 == 0 { format!("f_{:06x}", a & 0x0fff_ffff) } else { format!("data_{}", (a >> 16) & 0xff) }
        } else {
            String::new()
        };
        out.push(row(key_url(&e.key), info, e.created, Some(e.size[1] as i64), file));
    }
    out
}

/// Contenu (flux 1) des entrées blockfile de `folder` et de ses sous-dossiers dont
/// l'URL figure dans `wanted` ; (URL, octets, au plus `max_bytes`). Sert aux vignettes :
/// sous Windows, le fichier `f_xxxxxx` ne porte pas l'URL, seul l'index la donne.
pub fn blockfile_bodies(folder: &Path, wanted: &std::collections::HashSet<String>, max_bytes: usize) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for d in cache_dirs(folder) {
        let mut bf = BlockFiles { dir: d, files: Default::default() };
        for e in block_entries(&mut bf) {
            let url = key_url(&e.key);
            if !wanted.contains(&url) {
                continue;
            }
            if let Some((mut body, _)) = bf.read(e.addr[1], e.size[1].min(max_bytes)) {
                body.truncate(max_bytes);
                out.push((url, body));
            }
        }
    }
    out
}

/// `folder` et ses sous-dossiers (profondeur 6), où chercher des caches.
fn cache_dirs(folder: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(folder.to_path_buf(), 0)];
    while let Some((d, depth)) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            if depth < 6 && e.file_type().is_ok_and(|t| t.is_dir()) {
                stack.push((e.path(), depth + 1));
            }
        }
        out.push(d);
    }
    out
}

// --- Simple cache ------------------------------------------------------------

fn simple_entry(path: &Path) -> Option<Row> {
    let d = std::fs::read(path).ok()?;
    if i64le(&d, 0)? as u64 != SIMPLE_MAGIC {
        return None;
    }
    let key_len = u32le(&d, 12)? as usize;
    let key = String::from_utf8_lossy(d.get(20..20 + key_len)?).into_owned();
    // Fin de fichier : [en-têtes][sha256 de la clé ?][EOF du flux 0 (24 octets)].
    let eof = d.len().checked_sub(24)?;
    let stream0 = if i64le(&d, eof)? as u64 == SIMPLE_EOF {
        let flags = u32le(&d, eof + 8)?;
        let size = u32le(&d, eof + 16)? as usize;
        let end = eof - if flags & 2 != 0 { 32 } else { 0 };
        d.get(end.checked_sub(size)?..end)?.to_vec()
    } else {
        d[20 + key_len..].to_vec()
    };
    // Corps : de la fin de la clé au premier EOF.
    let body = d[20 + key_len..].windows(8).position(|w| u64::from_le_bytes(w.try_into().unwrap()) == SIMPLE_EOF);
    let name = path.file_name()?.to_string_lossy().into_owned();
    Some(row(key_url(&key), parse_headers(&stream0), None, body.map(|b| b as i64), name))
}

fn simple(dir: &Path) -> Vec<Row> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        let is_entry = n.len() == 18 && n.ends_with("_0") && n[..16].bytes().all(|b| b.is_ascii_hexdigit());
        if is_entry && e.metadata().is_ok_and(|m| m.len() <= MAX_FILE) {
            out.extend(simple_entry(&e.path()));
        }
    }
    out
}

/// Éléments du cache trouvés dans `folder` et ses sous-dossiers (`Cache_Data`…).
pub fn cache_index(folder: &Path) -> Option<Category> {
    let mut rows = Vec::new();
    for d in cache_dirs(folder) {
        rows.extend(blockfile(&d));
        rows.extend(simple(&d));
    }
    rows.sort_by_key(|r| std::cmp::Reverse(r.get("Date").and_then(|c| c.time_ms())));
    (!rows.is_empty()).then(|| Category::new(CACHE_CATEGORY, CACHE_COLUMNS, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pickle_headers(resp_us: i64, raw: &str) -> Vec<u8> {
        let mut p = vec![0u8; 4];
        p.extend(0i32.to_le_bytes());
        p.extend((resp_us - 1).to_le_bytes());
        p.extend(resp_us.to_le_bytes());
        let h = raw.replace('\n', "\0") + "\0";
        p.extend((h.len() as i32).to_le_bytes());
        p.extend(h.as_bytes());
        p
    }
    const T: i64 = (1_793_611_353 + 11_644_473_600) * 1_000_000;

    #[test]
    fn simple_cache_entree() {
        let key = "1/0/_dk_https://a.fr https://a.fr https://a.fr/img.png";
        let mut d = SIMPLE_MAGIC.to_le_bytes().to_vec();
        d.extend(5u32.to_le_bytes());
        d.extend((key.len() as u32).to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend(key.as_bytes());
        d.extend(b"PNGDATA");
        // EOF du flux 1
        d.extend(SIMPLE_EOF.to_le_bytes());
        d.extend([0u8; 16]);
        let h = pickle_headers(T, "HTTP/1.1 200 OK\nContent-Type: image/png\nServer: nginx");
        d.extend(&h);
        d.extend(SIMPLE_EOF.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend(0u32.to_le_bytes());
        d.extend((h.len() as u32).to_le_bytes());
        d.extend(0u32.to_le_bytes());
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("0123456789abcdef_0"), d).unwrap();
        let c = cache_index(t.path()).unwrap();
        let r = &c.rows[0];
        assert_eq!(r.get("URL").unwrap().as_search(), "https://a.fr/img.png");
        assert_eq!(r.get("Type").unwrap().as_search(), "image/png");
        assert_eq!(r.get("Statut").unwrap().as_search(), "200");
        assert_eq!(r.get("Serveur").unwrap().as_search(), "nginx");
        assert_eq!(r.get("Date").unwrap().time_ms(), Some(1_793_611_353_000));
        assert_eq!(r.get("Taille").unwrap().as_search(), "7");
    }

    #[test]
    fn blockfile_entree() {
        let mut d1 = vec![0u8; 8192];
        d1[..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
        let mut d2 = vec![0u8; 8192];
        d2[..4].copy_from_slice(&BLOCK_MAGIC.to_le_bytes());
        let h = pickle_headers(T, "HTTP/1.1 304 Not Modified\nContent-Type: text/html");
        let mut blk = h.clone();
        blk.resize(1024, 0);
        d2.extend(blk);
        let key = "https://b.fr/page";
        let mut e = vec![0u8; 256];
        e[24..32].copy_from_slice(&(T - 5).to_le_bytes());
        e[32..36].copy_from_slice(&(key.len() as u32).to_le_bytes());
        e[40..44].copy_from_slice(&(h.len() as u32).to_le_bytes());
        e[44..48].copy_from_slice(&1234u32.to_le_bytes());
        // flux 0 : data_2, bloc 0, 1 bloc ; flux 1 : fichier externe f_00002a
        e[56..60].copy_from_slice(&(0x8000_0000u32 | (3 << 28) | (2 << 16)).to_le_bytes());
        e[60..64].copy_from_slice(&(0x8000_0000u32 | 0x2a).to_le_bytes());
        e[96..96 + key.len()].copy_from_slice(key.as_bytes());
        d1.extend(e);
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("data_1"), d1).unwrap();
        std::fs::write(t.path().join("data_2"), d2).unwrap();
        let c = cache_index(t.path()).unwrap();
        let r = &c.rows[0];
        assert_eq!(r.get("URL").unwrap().as_search(), key);
        assert_eq!(r.get("Statut").unwrap().as_search(), "304");
        assert_eq!(r.get("Fichier").unwrap().as_search(), "f_00002a");
        assert_eq!(r.get("Taille").unwrap().as_search(), "1234");
        assert_eq!(r.get("Date").unwrap().time_ms(), Some(1_793_611_353_000));
    }
}
