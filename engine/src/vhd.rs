//! Lecture seule des disques virtuels Microsoft : VHD (fixe, dynamique,
//! différenciation) et VHDX (fixe, dynamique, différenciation, `.avhdx`).
//!
//! Un disque de différenciation ne contient que les secteurs modifiés : la
//! chaîne de parents est suivie (chemin relatif, absolu, puis même nom de
//! fichier dans le dossier de l'image, cas courant d'une copie de scellé).
//!
//! shortcut: le journal VHDX (écritures non appliquées après un arrêt brutal)
//! n'est pas rejoué ; les quelques blocs concernés sont lus dans leur état
//! antérieur. À rejouer si un cas réel le demande.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type R<T> = Result<T, String>;

/// Profondeur maximale de la chaîne de parents (protège d'une boucle).
const MAX_CHAIN: usize = 64;

/// Disque virtuel ouvert : couches de l'enfant (0) vers la base.
#[derive(Clone)]
pub struct VDisk {
    layers: Arc<Vec<Layer>>,
    size: u64,
    pos: u64,
}

struct Layer {
    file: Mutex<File>,
    kind: Kind,
}

enum Kind {
    /// VHD fixe : données brutes à partir de l'offset 0.
    Flat,
    /// VHD dynamique / différenciation : BAT en secteurs, bitmap avant chaque bloc.
    Vhd { bat: Vec<u32>, block: u64, bitmap: u64, diff: bool },
    /// VHDX : BAT entrelacée (une entrée de bitmap après `ratio` blocs).
    Vhdx { bat: Vec<u64>, block: u64, ratio: u64, sector: u64, diff: bool },
}

/// Origine d'une plage d'octets dans une couche.
enum Src {
    Data(u64),
    Zero,
    Parent,
}

/// Vrai si le fichier est un VHD ou un VHDX (par signature, pas par extension).
pub fn is_virtual_disk(path: &Path) -> bool {
    let Ok(mut f) = File::open(path) else { return false };
    let mut head = [0u8; 8];
    if f.read_exact(&mut head).is_ok() && (&head == b"vhdxfile" || &head == b"conectix") {
        return true;
    }
    vhd_footer(&mut f).is_some()
}

impl VDisk {
    pub fn open(path: &Path) -> R<VDisk> {
        let mut layers = Vec::new();
        let mut size = None;
        let mut next = Some(path.to_path_buf());
        while let Some(p) = next.take() {
            if layers.len() >= MAX_CHAIN {
                return Err("Chaîne de disques parents trop longue (boucle ?)".into());
            }
            let (layer, sz, parent) = open_layer(&p)?;
            size.get_or_insert(sz);
            layers.push(layer);
            if let Some(cands) = parent {
                next = Some(cands.into_iter().find(|c| c.is_file()).ok_or_else(|| {
                    format!("Disque parent introuvable pour {} : placez-le dans le même dossier.", p.display())
                })?);
            }
        }
        Ok(VDisk { layers: Arc::new(layers), size: size.unwrap_or(0), pos: 0 })
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    /// Lit exactement `buf.len()` octets à `off` ; erreur au-delà de la fin.
    pub fn read_at(&self, off: u64, buf: &mut [u8]) -> std::io::Result<()> {
        if off.checked_add(buf.len() as u64).map_or(true, |end| end > self.size) {
            return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "au-delà de la fin du disque virtuel"));
        }
        read_layer(&self.layers, 0, off, buf)
    }
}

fn read_layer(layers: &[Layer], i: usize, mut off: u64, buf: &mut [u8]) -> std::io::Result<()> {
    let Some(layer) = layers.get(i) else {
        buf.fill(0);
        return Ok(());
    };
    let mut done = 0;
    while done < buf.len() {
        let (src, run) = layer.locate(off)?;
        let n = (run.max(1) as usize).min(buf.len() - done);
        let part = &mut buf[done..done + n];
        match src {
            Src::Data(at) => layer.pread(at, part)?,
            Src::Zero => part.fill(0),
            Src::Parent => read_layer(layers, i + 1, off, part)?,
        }
        done += n;
        off += n as u64;
    }
    Ok(())
}

impl Layer {
    fn pread(&self, at: u64, buf: &mut [u8]) -> std::io::Result<()> {
        let mut f = self.file.lock().unwrap_or_else(|e| e.into_inner());
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(buf)
    }

    /// Origine de l'octet `off` et longueur de la plage de même origine.
    fn locate(&self, off: u64) -> std::io::Result<(Src, u64)> {
        Ok(match &self.kind {
            Kind::Flat => (Src::Data(off), u64::MAX),
            Kind::Vhd { bat, block, bitmap, diff } => {
                let (b, within) = (off / block, off % block);
                let rest = block - within;
                let entry = bat.get(b as usize).copied().unwrap_or(u32::MAX);
                if entry == u32::MAX {
                    return Ok((if *diff { Src::Parent } else { Src::Zero }, rest));
                }
                let start = entry as u64 * 512;
                let data = Src::Data(start + bitmap + within);
                if !diff {
                    return Ok((data, rest));
                }
                // Bitmap VHD : bit de poids fort en premier, 1 = secteur présent ici.
                let mut bits = vec![0u8; *bitmap as usize];
                self.pread(start, &mut bits)?;
                let bit = |s: u64| bits.get((s / 8) as usize).is_some_and(|b| b >> (7 - s % 8) & 1 == 1);
                let (here, run) = sector_run(within, 512, block / 512, bit);
                (if here { data } else { Src::Parent }, run)
            }
            Kind::Vhdx { bat, block, ratio, sector, diff } => {
                let (b, within) = (off / block, off % block);
                let rest = block - within;
                let entry = bat.get((b + b / ratio) as usize).copied().unwrap_or(0);
                let at = (entry >> 20) << 20;
                match entry & 7 {
                    6 => (Src::Data(at + within), rest),
                    7 if *diff => {
                        let sb = bat.get(((b / ratio) * (ratio + 1) + ratio) as usize).copied().unwrap_or(0);
                        let per_block = block / sector;
                        let first = (b % ratio) * per_block; // premier secteur du bloc dans le morceau
                        let mut bits = vec![0u8; (per_block / 8) as usize];
                        self.pread(((sb >> 20) << 20) + first / 8, &mut bits)?;
                        // Bitmap VHDX : bit de poids faible en premier.
                        let bit = |s: u64| bits.get((s / 8) as usize).is_some_and(|b| b >> (s % 8) & 1 == 1);
                        let (here, run) = sector_run(within, *sector, per_block, bit);
                        (if here { Src::Data(at + within) } else { Src::Parent }, run)
                    }
                    7 => (Src::Data(at + within), rest),
                    0 if *diff => (Src::Parent, rest),
                    _ => (Src::Zero, rest),
                }
            }
        })
    }
}

/// À partir de l'octet `within` d'un bloc : état du secteur courant et
/// longueur (octets) de la suite de secteurs dans le même état.
fn sector_run(within: u64, sector: u64, sectors: u64, bit: impl Fn(u64) -> bool) -> (bool, u64) {
    let s0 = within / sector;
    let here = bit(s0);
    let mut s = s0 + 1;
    while s < sectors && bit(s) == here {
        s += 1;
    }
    (here, s * sector - within)
}

impl Read for VDisk {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (self.size.saturating_sub(self.pos)).min(buf.len() as u64) as usize;
        if n == 0 {
            return Ok(0);
        }
        self.read_at(self.pos, &mut buf[..n])?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for VDisk {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let p = match pos {
            SeekFrom::Start(n) => n as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
            SeekFrom::End(d) => self.size as i128 + d as i128,
        };
        if p < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "position négative"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

// ---------------------------------------------------------------- ouverture

/// (couche, taille virtuelle, candidats pour le parent s'il y en a un).
type Opened = (Layer, u64, Option<Vec<PathBuf>>);

fn open_layer(path: &Path) -> R<Opened> {
    let mut f = File::open(path).map_err(|e| format!("{} : {e}", path.display()))?;
    let mut head = [0u8; 8];
    f.read_exact(&mut head).map_err(|e| format!("{} : {e}", path.display()))?;
    let r = if &head == b"vhdxfile" { open_vhdx(&mut f, path) } else { open_vhd(&mut f, path) };
    let (kind, size, parent) = r.map_err(|e| format!("Disque virtuel illisible ({}) : {e}", path.display()))?;
    Ok((Layer { file: Mutex::new(f), kind }, size, parent))
}

/// Lecture d'un entier ; 0 si la tranche dépasse (fichier tronqué ou hostile).
fn int<const N: usize>(b: &[u8], o: usize) -> [u8; N] {
    b.get(o..o + N).and_then(|s| s.try_into().ok()).unwrap_or([0; N])
}
fn be32(b: &[u8], o: usize) -> u32 {
    u32::from_be_bytes(int(b, o))
}
fn be64(b: &[u8], o: usize) -> u64 {
    u64::from_be_bytes(int(b, o))
}
fn le16(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(int(b, o))
}
fn le32(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(int(b, o))
}
fn le64(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(int(b, o))
}

fn read_exact_at(f: &mut File, at: u64, len: usize) -> R<Vec<u8>> {
    // Refuse une longueur absurde avant d'allouer (en-tête corrompu).
    let file_len = f.metadata().map_err(|e| e.to_string())?.len();
    if at.checked_add(len as u64).map_or(true, |end| end > file_len) {
        return Err("structure hors du fichier (image tronquée ?)".into());
    }
    let mut v = vec![0u8; len];
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    f.read_exact(&mut v).map_err(|e| e.to_string())?;
    Ok(v)
}

/// Pied de page VHD (« conectix ») : fin du fichier, à défaut sa copie en tête.
fn vhd_footer(f: &mut File) -> Option<Vec<u8>> {
    let len = f.seek(SeekFrom::End(0)).ok()?;
    let ok = |b: &Vec<u8>| &b[0..8] == b"conectix";
    // Les anciens VHD (Virtual PC) ont un pied de 511 octets.
    for back in [512u64, 511] {
        if len >= back {
            if let Ok(mut b) = read_exact_at(f, len - back, back as usize) {
                b.resize(512, 0);
                if ok(&b) {
                    return Some(b);
                }
            }
        }
    }
    read_exact_at(f, 0, 512).ok().filter(ok)
}

fn open_vhd(f: &mut File, path: &Path) -> R<(Kind, u64, Option<Vec<PathBuf>>)> {
    let foot = vhd_footer(f).ok_or("pied de page VHD absent")?;
    let size = be64(&foot, 48);
    match be32(&foot, 60) {
        2 => Ok((Kind::Flat, size, None)),
        t @ (3 | 4) => {
            let h = read_exact_at(f, be64(&foot, 16), 1024)?;
            if &h[0..8] != b"cxsparse" {
                return Err("en-tête dynamique absent".into());
            }
            let table = be64(&h, 16);
            let entries = be32(&h, 28) as usize;
            let block = be32(&h, 32) as u64;
            if block == 0 || block % 512 != 0 {
                return Err(format!("taille de bloc invalide ({block})"));
            }
            let raw = read_exact_at(f, table, entries * 4)?;
            let bat = raw.chunks_exact(4).map(|c| u32::from_be_bytes(c.try_into().unwrap())).collect();
            let bitmap = (block / 512).div_ceil(8).div_ceil(512) * 512;
            let diff = t == 4;
            let parent = diff.then(|| vhd_parent(f, &h, path));
            Ok((Kind::Vhd { bat, block, bitmap, diff }, size, parent))
        }
        t => Err(format!("type de disque VHD inconnu ({t})")),
    }
}

fn utf16(b: &[u8], big_endian: bool) -> String {
    let units: Vec<u16> = b
        .chunks_exact(2)
        .map(|c| if big_endian { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) })
        .take_while(|&u| u != 0)
        .collect();
    String::from_utf16_lossy(&units)
}

/// Candidats pour le parent d'un VHD : localisateurs W2ru (relatif), W2ku
/// (absolu), puis le nom du parent dans le dossier de l'image.
fn vhd_parent(f: &mut File, h: &[u8], child: &Path) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for i in 0..8 {
        let e = 576 + i * 24;
        let code = &h[e..e + 4];
        let len = be32(h, e + 8) as usize;
        let at = be64(h, e + 16);
        if len == 0 || len > 4096 || !(code == b"W2ru" || code == b"W2ku") {
            continue;
        }
        if let Ok(b) = read_exact_at(f, at, len) {
            paths.push(utf16(&b, false));
        }
    }
    paths.push(utf16(&h[64..576], true));
    candidates(child, &paths)
}

/// Résout les chemins notés dans l'enfant ; ajoute toujours le simple nom de
/// fichier dans le dossier de l'enfant (les chemins absolus sont ceux du poste
/// d'origine, rarement valides sur le poste d'analyse).
fn candidates(child: &Path, paths: &[String]) -> Vec<PathBuf> {
    let dir = child.parent().unwrap_or(Path::new("."));
    let mut out = Vec::new();
    for p in paths.iter().filter(|p| !p.is_empty()) {
        let norm = p.replace('\\', "/");
        let pb = PathBuf::from(&norm);
        out.push(if pb.is_absolute() { pb } else { dir.join(norm.trim_start_matches("./")) });
    }
    for p in paths {
        if let Some(name) = p.replace('\\', "/").rsplit('/').next().filter(|n| !n.is_empty()) {
            out.push(dir.join(name));
        }
    }
    out.retain(|c| c != child);
    out
}

/// GUID textuel -> 16 octets dans l'ordre disque (champs 1 à 3 en petit-boutiste).
fn guid(s: &str) -> [u8; 16] {
    let h = hex::decode(s.replace('-', "")).expect("GUID constant");
    let mut g = [0u8; 16];
    g.copy_from_slice(&h);
    g[0..4].reverse();
    g[4..6].reverse();
    g[6..8].reverse();
    g
}

fn open_vhdx(f: &mut File, path: &Path) -> R<(Kind, u64, Option<Vec<PathBuf>>)> {
    // Table des régions à 192 Kio, copie de secours à 256 Kio.
    let regions = [192 * 1024, 256 * 1024]
        .into_iter()
        .filter_map(|at| read_exact_at(f, at, 64 * 1024).ok())
        .find(|r| &r[0..4] == b"regi")
        .ok_or("table des régions absente")?;
    let (bat_id, meta_id) = (guid("2DC27766-F623-4200-9D64-115E9BFD4A08"), guid("8B7CA206-4790-4B9A-B8FE-575F050F886E"));
    let (mut bat_at, mut meta_at) = (None, None);
    for i in 0..(le32(&regions, 8) as usize).min((64 * 1024 - 16) / 32) {
        let e = 16 + i * 32;
        let region = (le64(&regions, e + 16), le32(&regions, e + 24) as usize);
        if regions[e..e + 16] == bat_id {
            bat_at = Some(region);
        } else if regions[e..e + 16] == meta_id {
            meta_at = Some(region);
        }
    }
    let (bat_off, bat_len) = bat_at.ok_or("région BAT absente")?;
    let (meta_off, meta_len) = meta_at.ok_or("région des métadonnées absente")?;
    let meta = read_exact_at(f, meta_off, meta_len)?;
    if meta.get(0..8) != Some(b"metadata".as_slice()) {
        return Err("métadonnées invalides".into());
    }
    let item = |id: &str| -> Option<&[u8]> {
        let g = guid(id);
        (0..le16(&meta, 10) as usize).map(|i| 32 + i * 32).take_while(|&e| e + 32 <= meta.len()).find(|&e| meta[e..e + 16] == g).and_then(|e| {
            let (o, l) = (le32(&meta, e + 16) as usize, le32(&meta, e + 20) as usize);
            meta.get(o..o.checked_add(l)?)
        })
    };
    let params = item("CAA16737-FA36-4D43-B3B6-33F0AA44E76B").ok_or("paramètres absents")?;
    let block = le32(params, 0) as u64;
    let diff = le32(params, 4) & 2 != 0;
    let size = le64(item("2FA54224-CD1B-4876-B211-5DBED83BF4B8").ok_or("taille absente")?, 0);
    let sector = le32(item("8141BF1D-A96F-4709-BA47-F233A8FAAB5F").ok_or("taille de secteur absente")?, 0) as u64;
    if block == 0 || sector == 0 || block % sector != 0 {
        return Err(format!("géométrie invalide (bloc {block}, secteur {sector})"));
    }
    let ratio = (1u64 << 23) * sector / block;
    let raw = read_exact_at(f, bat_off, bat_len)?;
    let bat = raw.chunks_exact(8).map(|c| u64::from_le_bytes(c.try_into().unwrap())).collect();
    let parent = diff.then(|| {
        let mut paths = Vec::new();
        if let Some(loc) = item("A8D35F2D-B30B-454D-ABF7-D3D84834AB0C") {
            let text = |o: usize, l: usize| loc.get(o..o + l).map(|b| utf16(b, false)).unwrap_or_default();
            let mut kv = Vec::new();
            for i in 0..le16(loc, 18) as usize {
                let e = 20 + i * 12;
                if e + 12 > loc.len() {
                    break;
                }
                let key = text(le32(loc, e) as usize, le16(loc, e + 8) as usize);
                let val = text(le32(loc, e + 4) as usize, le16(loc, e + 10) as usize);
                kv.push((key, val));
            }
            for k in ["relative_path", "absolute_win32_path", "volume_path"] {
                paths.extend(kv.iter().filter(|(key, _)| key == k).map(|(_, v)| v.clone()));
            }
        }
        candidates(path, &paths)
    });
    Ok((Kind::Vhdx { bat, block, ratio, sector, diff }, size, parent))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const MB: u64 = 1 << 20;

    fn pattern(seed: u8, len: usize) -> Vec<u8> {
        (0..len).map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed)).collect()
    }

    // ----- VHD : base dynamique (bloc 0 présent) + enfant (secteur 1 du bloc 0 et bloc 1)

    fn vhd_footer_bytes(size: u64, kind: u32, data_off: u64) -> Vec<u8> {
        let mut f = vec![0u8; 512];
        f[0..8].copy_from_slice(b"conectix");
        f[16..24].copy_from_slice(&data_off.to_be_bytes());
        f[48..56].copy_from_slice(&size.to_be_bytes());
        f[60..64].copy_from_slice(&kind.to_be_bytes());
        f
    }

    /// Bloc de 2 Mio, 2 blocs. `blocks` : (index, bitmap, données de 2 Mio).
    fn write_vhd(path: &Path, diff: bool, blocks: &[(u32, Vec<u8>, Vec<u8>)], parent: &str) {
        let size = 4 * MB;
        let foot = vhd_footer_bytes(size, if diff { 4 } else { 3 }, 512);
        let mut h = vec![0u8; 1024];
        h[0..8].copy_from_slice(b"cxsparse");
        h[16..24].copy_from_slice(&1536u64.to_be_bytes()); // BAT
        h[28..32].copy_from_slice(&2u32.to_be_bytes());
        h[32..36].copy_from_slice(&(2 * MB as u32).to_be_bytes());
        let name: Vec<u8> = parent.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
        h[64..64 + name.len()].copy_from_slice(&name);
        let mut bat = vec![0xFFu8; 512];
        let mut body = Vec::new();
        let mut next = 4u32; // secteur 4 = après pied, en-tête, BAT
        for (i, bitmap, data) in blocks {
            bat[*i as usize * 4..*i as usize * 4 + 4].copy_from_slice(&next.to_be_bytes());
            let mut bm = bitmap.clone();
            bm.resize(512, 0);
            body.extend(bm);
            body.extend(data);
            next += (512 + data.len() as u32) / 512;
        }
        let mut f = File::create(path).unwrap();
        for part in [&foot, &h, &bat, &body, &foot] {
            f.write_all(part).unwrap();
        }
    }

    #[test]
    fn vhd_dynamique_et_differenciation() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.vhd");
        let child = dir.path().join("enfant.vhd");
        let b0 = pattern(1, 2 * MB as usize);
        write_vhd(&base, false, &[(0, vec![0xFF; 512], b0.clone())], "");
        let c0 = pattern(9, 2 * MB as usize);
        let c1 = pattern(5, 2 * MB as usize);
        // Enfant : seul le secteur 1 du bloc 0 est à lui (bit 6 du 1er octet, MSB d'abord).
        write_vhd(&child, true, &[(0, vec![0b0100_0000], c0.clone()), (1, vec![0xFF; 512], c1.clone())], r"C:\VMs\base.vhd");

        let d = VDisk::open(&base).unwrap();
        assert_eq!(d.size(), 4 * MB);
        let mut buf = vec![0u8; 1024];
        d.read_at(0, &mut buf).unwrap();
        assert_eq!(buf, b0[..1024]);
        d.read_at(2 * MB, &mut buf).unwrap();
        assert!(buf.iter().all(|&b| b == 0), "bloc absent d'un disque dynamique = zéros");

        let d = VDisk::open(&child).unwrap();
        let mut buf = vec![0u8; 1536];
        d.read_at(0, &mut buf).unwrap();
        assert_eq!(buf[..512], b0[..512]); // parent
        assert_eq!(buf[512..1024], c0[512..1024]); // enfant
        assert_eq!(buf[1024..], b0[1024..1536]); // parent
        d.read_at(2 * MB, &mut buf).unwrap();
        assert_eq!(buf, c1[..1536]);
        assert!(d.read_at(4 * MB - 10, &mut buf).is_err());
    }

    #[test]
    fn vhd_fixe() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("fixe.vhd");
        let data = pattern(3, 4096);
        let mut f = File::create(&p).unwrap();
        f.write_all(&data).unwrap();
        f.write_all(&vhd_footer_bytes(4096, 2, u64::MAX)).unwrap();
        drop(f);
        assert!(is_virtual_disk(&p));
        let mut d = VDisk::open(&p).unwrap();
        let mut all = Vec::new();
        d.read_to_end(&mut all).unwrap();
        assert_eq!(all, data);
    }

    #[test]
    fn parent_manquant_message_clair() {
        let dir = tempfile::tempdir().unwrap();
        let child = dir.path().join("enfant.vhd");
        write_vhd(&child, true, &[], "absent.vhd");
        let e = VDisk::open(&child).err().unwrap();
        assert!(e.contains("parent introuvable"), "{e}");
    }

    // ----- VHDX : bloc de 1 Mio, secteur 512, disque de 2 Mio.

    fn put_guid(b: &mut [u8], at: usize, id: &str) {
        b[at..at + 16].copy_from_slice(&guid(id));
    }

    /// `entries` : BAT brute ; `data` : (offset fichier, octets) ; `parent` : relative_path.
    fn write_vhdx(path: &Path, diff: bool, bat: &[u64], data: &[(u64, Vec<u8>)], parent: &str) {
        let mut img = vec![0u8; 4 * MB as usize];
        img[0..8].copy_from_slice(b"vhdxfile");
        let r = 192 * 1024;
        img[r..r + 4].copy_from_slice(b"regi");
        img[r + 8..r + 12].copy_from_slice(&2u32.to_le_bytes());
        put_guid(&mut img, r + 16, "2DC27766-F623-4200-9D64-115E9BFD4A08");
        img[r + 32..r + 40].copy_from_slice(&MB.to_le_bytes());
        img[r + 40..r + 44].copy_from_slice(&(MB as u32).to_le_bytes());
        put_guid(&mut img, r + 48, "8B7CA206-4790-4B9A-B8FE-575F050F886E");
        img[r + 64..r + 72].copy_from_slice(&(2 * MB).to_le_bytes());
        img[r + 72..r + 76].copy_from_slice(&(MB as u32).to_le_bytes());
        for (i, e) in bat.iter().enumerate() {
            let at = MB as usize + i * 8;
            img[at..at + 8].copy_from_slice(&e.to_le_bytes());
        }
        // Métadonnées
        let m = 2 * MB as usize;
        img[m..m + 8].copy_from_slice(b"metadata");
        let mut items: Vec<(&str, Vec<u8>)> = vec![
            ("CAA16737-FA36-4D43-B3B6-33F0AA44E76B", [(MB as u32).to_le_bytes(), (if diff { 2u32 } else { 0 }).to_le_bytes()].concat()),
            ("2FA54224-CD1B-4876-B211-5DBED83BF4B8", (2 * MB).to_le_bytes().to_vec()),
            ("8141BF1D-A96F-4709-BA47-F233A8FAAB5F", 512u32.to_le_bytes().to_vec()),
        ];
        if diff {
            let k: Vec<u8> = "relative_path".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            let v: Vec<u8> = parent.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
            let mut loc = vec![0u8; 32];
            loc[18..20].copy_from_slice(&1u16.to_le_bytes());
            loc[20..24].copy_from_slice(&32u32.to_le_bytes());
            loc[24..28].copy_from_slice(&(32 + k.len() as u32).to_le_bytes());
            loc[28..30].copy_from_slice(&(k.len() as u16).to_le_bytes());
            loc[30..32].copy_from_slice(&(v.len() as u16).to_le_bytes());
            loc.extend(k);
            loc.extend(v);
            items.push(("A8D35F2D-B30B-454D-ABF7-D3D84834AB0C", loc));
        }
        img[m + 10..m + 12].copy_from_slice(&(items.len() as u16).to_le_bytes());
        let mut off = 64 * 1024;
        for (i, (id, val)) in items.iter().enumerate() {
            let e = m + 32 + i * 32;
            put_guid(&mut img, e, id);
            img[e + 16..e + 20].copy_from_slice(&(off as u32).to_le_bytes());
            img[e + 20..e + 24].copy_from_slice(&(val.len() as u32).to_le_bytes());
            img[m + off..m + off + val.len()].copy_from_slice(val);
            off += 4096;
        }
        for (at, bytes) in data {
            let at = *at as usize;
            if img.len() < at + bytes.len() {
                img.resize(at + bytes.len(), 0);
            }
            img[at..at + bytes.len()].copy_from_slice(bytes);
        }
        std::fs::write(path, img).unwrap();
    }

    #[test]
    fn vhdx_dynamique_et_differenciation() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.vhdx");
        let child = dir.path().join("enfant.avhdx");
        let b0 = pattern(2, MB as usize);
        let b1 = pattern(4, MB as usize);
        // ratio = 2^23 * 512 / 1 Mio = 4096 : BAT = [bloc0, bloc1, …] ; bloc 0 à 3 Mio, bloc 1 absent.
        write_vhdx(&base, false, &[(3 * MB) | 6, 0], &[(3 * MB, b0.clone())], "");
        let d = VDisk::open(&base).unwrap();
        assert_eq!(d.size(), 2 * MB);
        let mut buf = vec![0u8; 2048];
        d.read_at(MB - 1024, &mut buf).unwrap();
        assert_eq!(buf[..1024], b0[MB as usize - 1024..]);
        assert!(buf[1024..].iter().all(|&b| b == 0));

        // Enfant : bloc 0 partiel (secteur 2 seulement), bloc 1 complet.
        // Entrée de bitmap du morceau 0 : indice 4096 de la BAT.
        let c0 = pattern(7, MB as usize);
        let mut bat = vec![0u64; 4097];
        bat[0] = (3 * MB) | 7;
        bat[1] = (4 * MB) | 6;
        bat[4096] = (5 * MB) | 6;
        let mut bitmap = vec![0u8; MB as usize];
        bitmap[0] = 0b0000_0100; // secteur 2, LSB d'abord
        write_vhdx(&child, true, &bat, &[(3 * MB, c0.clone()), (4 * MB, b1.clone()), (5 * MB, bitmap)], r".\base.vhdx");
        let d = VDisk::open(&child).unwrap();
        let mut buf = vec![0u8; 2048];
        d.read_at(0, &mut buf).unwrap();
        assert_eq!(buf[..1024], b0[..1024]);
        assert_eq!(buf[1024..1536], c0[1024..1536]);
        assert_eq!(buf[1536..], b0[1536..2048]);
        d.read_at(MB, &mut buf).unwrap();
        assert_eq!(buf, b1[..2048]);
    }

    #[test]
    fn candidats_parent() {
        let c = candidates(Path::new("D:/scelle/enfant.avhdx"), &[r".\base.vhdx".into(), r"C:\VMs\base.vhdx".into()]);
        assert_eq!(c[0], PathBuf::from("D:/scelle/base.vhdx"));
        assert!(c.contains(&PathBuf::from("C:/VMs/base.vhdx")));
    }
}
