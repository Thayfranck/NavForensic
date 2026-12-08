//! Clichés instantanés de volume (Volume Shadow Copies, VSS) d'un volume NTFS.
//!
//! Format (documentation libvshadow, J. Metz) : en-tête à 0x1E00 du volume,
//! catalogue des clichés, puis pour chaque cliché (« store ») une liste de blocs
//! de 16 Kio : bloc d'origine → copie de son ancien contenu.
//!
//! Le cliché n°i se reconstitue bloc par bloc : la copie du store i, sinon celle
//! des stores plus récents (i+1…), sinon le volume actuel (bloc jamais modifié).
//! Lecture seule : rien n'est écrit dans l'image.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

const VSS_ID: [u8; 16] = [0x6B, 0x87, 0x08, 0x38, 0x76, 0xC1, 0x48, 0x4E, 0xB7, 0xAE, 0x04, 0x04, 0x6E, 0x6C, 0xC7, 0x52];
const HEADER_AT: u64 = 0x1E00;
const BLOCK: u64 = 0x4000;
/// Garde-fou : chaînes de blocs corrompues ou bouclées.
const MAX_BLOCKS: usize = 1 << 20;

const FORWARDER: u32 = 0x1;
const OVERLAY: u32 = 0x2;
const NOT_USED: u32 = 0x4;

/// Un cliché trouvé sur le volume.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Date de création (ms Unix).
    pub created: Option<i64>,
    pub id: String,
    /// Taille du volume au moment du cliché.
    pub size: u64,
}

#[derive(Clone, Copy, Debug)]
struct Desc {
    store: u64,
    relative: u64,
    flags: u32,
    bitmap: u32,
}

/// Blocs sauvegardés d'un store : complets, et superpositions partielles (secteurs).
#[derive(Default, Debug)]
struct Store {
    full: HashMap<u64, Desc>,
    overlay: HashMap<u64, Desc>,
}

fn rd<R: Read + Seek>(r: &mut R, off: u64, n: usize) -> Option<Vec<u8>> {
    let mut b = vec![0u8; n];
    r.seek(SeekFrom::Start(off)).ok()?;
    r.read_exact(&mut b).ok()?;
    Some(b)
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
}
fn u64_at(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn guid(b: &[u8]) -> String {
    format!(
        "{:08X}-{:04X}-{:04X}-{}-{}",
        u32_at(b, 0),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        hex::encode_upper(&b[8..10]),
        hex::encode_upper(&b[10..16])
    )
}

/// Blocs de 16 Kio chaînés (catalogue, liste de blocs) : (offset, contenu).
fn chain<R: Read + Seek>(r: &mut R, mut off: u64, record: u32) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    while off != 0 && out.len() < MAX_BLOCKS {
        let Some(b) = rd(r, off, BLOCK as usize) else { break };
        if b[..16] != VSS_ID || u32_at(&b, 20) != record {
            break;
        }
        off = u64_at(&b, 40);
        out.push(b);
    }
    out
}

/// Clichés du volume, du plus ancien au plus récent, avec l'offset de leur liste de blocs.
fn catalog<R: Read + Seek>(r: &mut R) -> Vec<(Snapshot, u64)> {
    let Some(h) = rd(r, HEADER_AT, 128) else { return vec![] };
    if h[..16] != VSS_ID || u32_at(&h, 20) != 1 {
        return vec![];
    }
    let cat_off = u64_at(&h, 48);
    let mut info: HashMap<[u8; 16], Snapshot> = HashMap::new();
    let mut lists: HashMap<[u8; 16], u64> = HashMap::new();
    for b in chain(r, cat_off, 2) {
        for e in b[128..].chunks_exact(128) {
            let id: [u8; 16] = e[16..32].try_into().unwrap();
            match u64_at(e, 0) {
                2 => {
                    let created = crate::time::from_filetime(u64_at(e, 48) as i64);
                    info.insert(id, Snapshot { created, id: guid(&id), size: u64_at(e, 8) });
                }
                3 => {
                    lists.insert(id, u64_at(e, 8));
                }
                _ => {}
            }
        }
    }
    let mut v: Vec<(Snapshot, u64)> = info.into_iter().filter_map(|(id, s)| Some((s, *lists.get(&id)?))).collect();
    v.sort_by_key(|(s, _)| s.created);
    v
}

fn store<R: Read + Seek>(r: &mut R, list_off: u64) -> Store {
    let mut s = Store::default();
    for b in chain(r, list_off, 3) {
        for e in b[128..].chunks_exact(32) {
            let orig = u64_at(e, 0);
            let d = Desc { relative: u64_at(e, 8), store: u64_at(e, 16), flags: u32_at(e, 24), bitmap: u32_at(e, 28) };
            if orig == 0 && d.store == 0 && d.relative == 0 {
                continue;
            }
            if d.flags & NOT_USED != 0 {
                continue;
            }
            if d.flags & OVERLAY != 0 {
                // Plusieurs superpositions possibles : on cumule leurs secteurs.
                s.overlay.entry(orig).and_modify(|o| o.bitmap |= d.bitmap).or_insert(d);
            } else {
                s.full.entry(orig).or_insert(d);
            }
        }
    }
    s
}

/// Clichés d'un volume NTFS (lecteur positionné sur le volume).
pub fn list<R: Read + Seek>(vol: &mut R) -> Vec<Snapshot> {
    catalog(vol).into_iter().map(|(s, _)| s).collect()
}

/// Lecteur du volume tel qu'il était au cliché `index` (0 = le plus ancien).
pub struct SnapshotReader<R> {
    vol: R,
    /// Stores du cliché demandé puis des plus récents.
    stores: Vec<Store>,
    size: u64,
    pos: u64,
    /// Dernier bloc reconstitué : NTFS lit souvent par 4 Kio dans le même bloc.
    cache: Option<(u64, Vec<u8>)>,
}

impl<R: Read + Seek> SnapshotReader<R> {
    pub fn open(mut vol: R, index: usize) -> Option<Self> {
        let cat = catalog(&mut vol);
        let (snap, _) = cat.get(index)?.clone();
        let stores = cat[index..].iter().map(|(_, off)| store(&mut vol, *off)).collect();
        Some(SnapshotReader { vol, stores, size: snap.size, pos: 0, cache: None })
    }

    /// Contenu du bloc `blk` (aligné sur 16 Kio) vu depuis le store `from`.
    fn block(&mut self, mut blk: u64, from: usize) -> std::io::Result<Vec<u8>> {
        let mut out = vec![0u8; BLOCK as usize];
        // Secteurs de 512 octets encore à fournir (bit à 1 = à résoudre).
        let mut todo: u32 = u32::MAX;
        for i in from..self.stores.len() {
            let st = &self.stores[i];
            if let Some(o) = st.overlay.get(&blk).copied() {
                let take = o.bitmap & todo;
                if take != 0 {
                    let data = rd(&mut self.vol, o.store, BLOCK as usize).ok_or_else(eof)?;
                    for s in (0..32).filter(|s| take & (1 << s) != 0) {
                        out[s * 512..(s + 1) * 512].copy_from_slice(&data[s * 512..(s + 1) * 512]);
                    }
                    todo &= !take;
                }
            }
            if let Some(d) = st.full.get(&blk).copied() {
                if d.flags & FORWARDER != 0 {
                    // Bloc déplacé : son ancien contenu se lit à l'offset relatif, dans les stores suivants.
                    blk = d.relative;
                    continue;
                }
                let data = rd(&mut self.vol, d.store, BLOCK as usize).ok_or_else(eof)?;
                merge(&mut out, &data, todo);
                return Ok(out);
            }
        }
        let data = rd(&mut self.vol, blk, BLOCK as usize).unwrap_or_else(|| vec![0u8; BLOCK as usize]);
        merge(&mut out, &data, todo);
        Ok(out)
    }
}

fn eof() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::UnexpectedEof, "bloc de cliché VSS illisible")
}

/// Copie dans `out` les secteurs de `data` encore à fournir.
fn merge(out: &mut [u8], data: &[u8], todo: u32) {
    for s in (0..32).filter(|s| todo & (1 << s) != 0) {
        out[s * 512..(s + 1) * 512].copy_from_slice(&data[s * 512..(s + 1) * 512]);
    }
}

impl<R: Read + Seek> Read for SnapshotReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.pos >= self.size || buf.is_empty() {
            return Ok(0);
        }
        let blk = self.pos & !(BLOCK - 1);
        let within = (self.pos - blk) as usize;
        let n = buf.len().min(BLOCK as usize - within).min((self.size - self.pos) as usize);
        if self.cache.as_ref().map(|c| c.0) != Some(blk) {
            self.cache = Some((blk, self.block(blk, 0)?));
        }
        let data = &self.cache.as_ref().unwrap().1;
        buf[..n].copy_from_slice(&data[within..within + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

impl<R: Read + Seek> Seek for SnapshotReader<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let p = match pos {
            SeekFrom::Start(p) => p as i128,
            SeekFrom::End(d) => self.size as i128 + d as i128,
            SeekFrom::Current(d) => self.pos as i128 + d as i128,
        };
        if p < 0 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "position negative"));
        }
        self.pos = p as u64;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn put(d: &mut [u8], at: u64, b: &[u8]) {
        d[at as usize..at as usize + b.len()].copy_from_slice(b);
    }
    fn hdr(d: &mut [u8], at: u64, record: u32, next: u64) {
        put(d, at, &VSS_ID);
        put(d, at + 16, &1u32.to_le_bytes());
        put(d, at + 20, &record.to_le_bytes());
        put(d, at + 40, &next.to_le_bytes());
    }

    /// Volume de 1 Mio, deux clichés :
    /// - bloc 0x10000 : « V0 » au 1er cliché, « V1 » au 2e, « LIVE » aujourd'hui ;
    /// - bloc 0x14000 : modifié après le 2e cliché seulement (« V1b »), « LIVE » aujourd'hui ;
    /// - bloc 0x18000 : secteur 0 superposé (« OV ») dans le store 0, reste du volume actuel ;
    /// - bloc 0x1C000 : redirigé (forwarder) vers 0x20000 dans le store 0, copié par le store 1.
    fn volume() -> Vec<u8> {
        let mut d = vec![0u8; 0x100000];
        for b in [0x10000u64, 0x14000, 0x18000, 0x1C000] {
            put(&mut d, b, b"LIVE");
            put(&mut d, b + 512, b"LIVE2");
        }
        put(&mut d, 0x1E00, &VSS_ID);
        put(&mut d, 0x1E00 + 16, &1u32.to_le_bytes());
        put(&mut d, 0x1E00 + 20, &1u32.to_le_bytes());
        put(&mut d, 0x1E00 + 48, &0x40000u64.to_le_bytes());
        // Catalogue : 2 clichés (entrées de type 2 puis 3).
        hdr(&mut d, 0x40000, 2, 0);
        let mut e = 0x40000 + 128;
        for (i, ft) in [(0u8, 133_000_000_000_000_000u64), (1, 134_000_000_000_000_000)] {
            put(&mut d, e, &2u64.to_le_bytes());
            put(&mut d, e + 8, &0x100000u64.to_le_bytes());
            put(&mut d, e + 16, &[i + 1; 16]);
            put(&mut d, e + 48, &ft.to_le_bytes());
            e += 128;
            put(&mut d, e, &3u64.to_le_bytes());
            put(&mut d, e + 8, &(0x50000u64 + u64::from(i) * 0x4000).to_le_bytes());
            put(&mut d, e + 16, &[i + 1; 16]);
            e += 128;
        }
        let desc = |d: &mut Vec<u8>, at: u64, orig: u64, rel: u64, store: u64, flags: u32, bitmap: u32| {
            put(d, at, &orig.to_le_bytes());
            put(d, at + 8, &rel.to_le_bytes());
            put(d, at + 16, &store.to_le_bytes());
            put(d, at + 24, &flags.to_le_bytes());
            put(d, at + 28, &bitmap.to_le_bytes());
        };
        // Store 0 (plus ancien).
        hdr(&mut d, 0x50000, 3, 0);
        desc(&mut d, 0x50080, 0x10000, 0, 0x80000, 0, 0);
        desc(&mut d, 0x500A0, 0x18000, 0, 0x84000, OVERLAY, 0b1);
        desc(&mut d, 0x500C0, 0x1C000, 0x20000, 0, FORWARDER, 0);
        // Store 1.
        hdr(&mut d, 0x54000, 3, 0);
        desc(&mut d, 0x54080, 0x10000, 0, 0x88000, 0, 0);
        desc(&mut d, 0x540A0, 0x14000, 0, 0x8C000, 0, 0);
        desc(&mut d, 0x540C0, 0x20000, 0, 0x90000, 0, 0);
        put(&mut d, 0x80000, b"V0");
        put(&mut d, 0x84000, b"OV");
        put(&mut d, 0x88000, b"V1");
        put(&mut d, 0x8C000, b"V1b");
        put(&mut d, 0x90000, b"FWD");
        d
    }

    fn at(r: &mut SnapshotReader<Cursor<Vec<u8>>>, off: u64, n: usize) -> Vec<u8> {
        let mut b = vec![0u8; n];
        r.seek(SeekFrom::Start(off)).unwrap();
        r.read_exact(&mut b).unwrap();
        b
    }

    #[test]
    fn catalogue() {
        let s = list(&mut Cursor::new(volume()));
        assert_eq!(s.len(), 2);
        assert!(s[0].created < s[1].created);
        assert_eq!(s[0].id, "01010101-0101-0101-0101-010101010101");
        assert_eq!(s[0].size, 0x100000);
        assert!(list(&mut Cursor::new(vec![0u8; 0x10000])).is_empty());
    }

    #[test]
    fn reconstitution_des_blocs() {
        let mut old = SnapshotReader::open(Cursor::new(volume()), 0).unwrap();
        let mut new = SnapshotReader::open(Cursor::new(volume()), 1).unwrap();
        // Copie propre à chaque cliché.
        assert_eq!(at(&mut old, 0x10000, 2), b"V0");
        assert_eq!(at(&mut new, 0x10000, 2), b"V1");
        // Modifié après le 2e cliché : le 1er voit la copie du store suivant.
        assert_eq!(at(&mut old, 0x14000, 3), b"V1b");
        // Superposition : secteur 0 du store, secteur 1 du volume actuel.
        assert_eq!(at(&mut old, 0x18000, 2), b"OV");
        assert_eq!(at(&mut old, 0x18000 + 512, 5), b"LIVE2");
        assert_eq!(at(&mut new, 0x18000, 4), b"LIVE");
        // Redirection : bloc 0x1C000 du 1er cliché = ancien 0x20000 copié par le store 1.
        assert_eq!(at(&mut old, 0x1C000, 3), b"FWD");
        // Jamais modifié : volume actuel ; lecture à cheval sur deux blocs.
        assert_eq!(at(&mut old, 0x30000, 4), [0; 4]);
        assert_eq!(at(&mut old, 0x14000 - 2, 5), [0, 0, b'V', b'1', b'b']);
        // Fin du volume.
        old.seek(SeekFrom::Start(0x100000)).unwrap();
        assert_eq!(old.read(&mut [0u8; 8]).unwrap(), 0);
    }
}
