//! Lecteur FAT12/16/32 et exFAT minimal, en lecture seule (aucune écriture
//! possible : seul `Read + Seek` est exigé). Sert à extraire les profils de
//! navigateurs des volumes FAT/exFAT d'une image E01 (clés USB, cartes SD,
//! navigateurs portables).
//!
//! Seuls les fichiers présents sont lus : les entrées supprimées sont ignorées.

use std::io::{Read, Seek, SeekFrom};

type R<T> = Result<T, String>;

/// Taille maximale d'un répertoire selon la spécification : 65 536 entrées de
/// 32 o en FAT, 256 Mio en exFAT. Borne la lecture d'une chaîne corrompue/cyclique.
const MAX_DIR_FAT: u64 = 65_536 * 32;
const MAX_DIR_EXFAT: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Fat12,
    Fat16,
    Fat32,
    ExFat,
}

/// Entrée de répertoire.
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub is_dir: bool,
    pub(crate) first: u32,
    pub size: u64,
    /// Dernière modification (ms Unix) ; FAT ne stocke pas de fuseau : heure de l'appareil lue comme UTC.
    pub modified: Option<i64>,
    /// exFAT « NoFatChain » : clusters contigus, la FAT n'est pas consultée.
    contig: bool,
}

pub struct FatFs<T: Read + Seek> {
    r: T,
    kind: Kind,
    csize: u64,
    fat_off: u64,
    data_off: u64,
    /// Numéro de cluster maximal valide (exclu).
    max_cluster: u32,
    /// FAT12/16 : répertoire racine en zone fixe (offset, longueur).
    root_fixed: Option<(u64, u64)>,
    root_cluster: u32,
}

fn le16(b: &[u8], o: usize) -> u64 {
    u16::from_le_bytes([b[o], b[o + 1]]) as u64
}
fn le32(b: &[u8], o: usize) -> u64 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]) as u64
}

/// Vrai si le secteur de démarrage ressemble à un volume FAT ou exFAT.
pub fn is_fat_boot(b: &[u8; 512]) -> bool {
    if &b[3..11] == b"EXFAT   " {
        return true;
    }
    let bps = le16(b, 11);
    let spc = b[13];
    b[510] == 0x55
        && b[511] == 0xAA
        && matches!(b[0], 0xEB | 0xE9)
        && matches!(bps, 512 | 1024 | 2048 | 4096)
        && spc != 0
        && spc.is_power_of_two()
        && le16(b, 14) > 0
        && matches!(b[16], 1 | 2)
        && &b[3..11] != b"NTFS    "
}

impl<T: Read + Seek> FatFs<T> {
    pub fn open(mut r: T) -> R<Self> {
        let mut b = [0u8; 512];
        r.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        r.read_exact(&mut b).map_err(|e| e.to_string())?;
        if !is_fat_boot(&b) {
            return Err("pas un volume FAT/exFAT".into());
        }
        if &b[3..11] == b"EXFAT   " {
            let bps_shift = b[108] as u32;
            let spc_shift = b[109] as u32;
            if !(9..=12).contains(&bps_shift) || bps_shift + spc_shift > 25 {
                return Err("secteur de démarrage exFAT invalide".into());
            }
            return Ok(FatFs {
                r,
                kind: Kind::ExFat,
                csize: 1 << (bps_shift + spc_shift),
                fat_off: le32(&b, 80) << bps_shift,
                data_off: le32(&b, 88) << bps_shift,
                max_cluster: (le32(&b, 92) as u32).saturating_add(2),
                root_fixed: None,
                root_cluster: le32(&b, 96) as u32,
            });
        }
        let bps = le16(&b, 11);
        let spc = b[13] as u64;
        let reserved = le16(&b, 14);
        let nfats = b[16] as u64;
        let root_entries = le16(&b, 17);
        let fatsz = if le16(&b, 22) != 0 { le16(&b, 22) } else { le32(&b, 36) };
        let total = if le16(&b, 19) != 0 { le16(&b, 19) } else { le32(&b, 32) };
        let root_secs = (root_entries * 32).div_ceil(bps);
        let meta = reserved + nfats * fatsz + root_secs;
        let clusters = total.checked_sub(meta).ok_or("géométrie FAT invalide")? / spc;
        let kind = match clusters {
            0..=4084 => Kind::Fat12,
            4085..=65524 => Kind::Fat16,
            _ => Kind::Fat32,
        };
        let fat_off = reserved * bps;
        let root_off = fat_off + nfats * fatsz * bps;
        Ok(FatFs {
            r,
            kind,
            csize: spc * bps,
            fat_off,
            data_off: root_off + root_secs * bps,
            max_cluster: (clusters as u32).saturating_add(2),
            root_fixed: (kind != Kind::Fat32).then_some((root_off, root_secs * bps)),
            root_cluster: le32(&b, 44) as u32,
        })
    }

    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> R<()> {
        self.r.seek(SeekFrom::Start(off)).map_err(|e| e.to_string())?;
        self.r.read_exact(buf).map_err(|e| e.to_string())
    }

    /// Cluster suivant, ou None en fin de chaîne (EOC, cluster défectueux ou libre).
    fn next(&mut self, c: u32) -> Option<u32> {
        let mut b = [0u8; 4];
        let n = match self.kind {
            Kind::Fat12 => {
                let off = c as u64 + c as u64 / 2;
                self.read_at(self.fat_off + off, &mut b[..2]).ok()?;
                let v = le16(&b, 0) as u32;
                if c & 1 == 1 { v >> 4 } else { v & 0xFFF }
            }
            Kind::Fat16 => {
                self.read_at(self.fat_off + c as u64 * 2, &mut b[..2]).ok()?;
                le16(&b, 0) as u32
            }
            Kind::Fat32 => {
                self.read_at(self.fat_off + c as u64 * 4, &mut b).ok()?;
                le32(&b, 0) as u32 & 0x0FFF_FFFF
            }
            Kind::ExFat => {
                self.read_at(self.fat_off + c as u64 * 4, &mut b).ok()?;
                le32(&b, 0) as u32
            }
        };
        (n >= 2 && n < self.max_cluster).then_some(n)
    }

    /// Lit une chaîne de clusters, tronquée à `limit` octets.
    fn read_chain(&mut self, first: u32, contig: bool, limit: u64) -> R<Vec<u8>> {
        let mut out = Vec::new();
        if first < 2 || first >= self.max_cluster {
            return Ok(out);
        }
        if contig {
            out.resize(limit as usize, 0);
            let off = self.data_off + (first as u64 - 2) * self.csize;
            self.read_at(off, &mut out)?;
            return Ok(out);
        }
        let mut c = Some(first);
        let mut steps = 0u32;
        while let Some(cl) = c {
            if out.len() as u64 >= limit || steps >= self.max_cluster {
                break; // garde-fou contre une chaîne cyclique
            }
            let take = self.csize.min(limit - out.len() as u64) as usize;
            let start = out.len();
            out.resize(start + take, 0);
            let off = self.data_off + (cl as u64 - 2) * self.csize;
            self.read_at(off, &mut out[start..])?;
            c = self.next(cl);
            steps += 1;
        }
        Ok(out)
    }

    pub fn root(&mut self) -> R<Vec<Entry>> {
        let raw = match self.root_fixed {
            Some((off, len)) => {
                let mut v = vec![0u8; len as usize];
                self.read_at(off, &mut v)?;
                v
            }
            None => {
                let cap = if self.kind == Kind::ExFat { MAX_DIR_EXFAT } else { MAX_DIR_FAT };
                self.read_chain(self.root_cluster, false, cap)?
            }
        };
        Ok(self.parse_dir(&raw))
    }

    pub fn list(&mut self, dir: &Entry) -> R<Vec<Entry>> {
        if !dir.is_dir {
            return Ok(vec![]);
        }
        let limit = if self.kind == Kind::ExFat { dir.size.min(MAX_DIR_EXFAT) } else { MAX_DIR_FAT };
        let raw = self.read_chain(dir.first, dir.contig, limit)?;
        Ok(self.parse_dir(&raw))
    }

    pub fn read(&mut self, f: &Entry, cap: u64) -> R<Vec<u8>> {
        self.read_chain(f.first, f.contig, f.size.min(cap))
    }

    fn parse_dir(&self, raw: &[u8]) -> Vec<Entry> {
        if self.kind == Kind::ExFat {
            parse_exfat(raw)
        } else {
            parse_fat(raw, self.kind == Kind::Fat32)
        }
    }
}

/// Date + heure DOS (FAT, exFAT) → ms Unix, décalage UTC en minutes.
pub(crate) fn dos_ms(date: u64, time: u64, offset_min: i64) -> Option<i64> {
    let d = chrono::NaiveDate::from_ymd_opt(1980 + (date >> 9) as i32, ((date >> 5) & 0xF) as u32, (date & 0x1F) as u32)?;
    let t = d.and_hms_opt((time >> 11) as u32, ((time >> 5) & 0x3F) as u32, ((time & 0x1F) * 2) as u32)?;
    Some(t.and_utc().timestamp_millis() - offset_min * 60_000)
}

fn utf16(units: &[u16]) -> String {
    let end = units.iter().position(|&u| u == 0 || u == 0xFFFF).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn parse_fat(raw: &[u8], fat32: bool) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut lfn: Vec<Vec<u16>> = Vec::new();
    for e in raw.as_chunks::<32>().0 {
        match e[0] {
            0x00 => break,
            0xE5 => {
                lfn.clear();
                continue;
            }
            _ => {}
        }
        let attr = e[11];
        if attr == 0x0F {
            // Nom long : stocké en ordre inverse, juste avant l'entrée courte.
            let mut part = Vec::with_capacity(13);
            for &(o, n) in &[(1usize, 5usize), (14, 6), (28, 2)] {
                for i in 0..n {
                    part.push(le16(e, o + i * 2) as u16);
                }
            }
            lfn.push(part);
            continue;
        }
        if attr & 0x08 != 0 {
            lfn.clear();
            continue; // étiquette de volume
        }
        let name = if lfn.is_empty() {
            let lower = |s: &[u8], f: bool| {
                let s = String::from_utf8_lossy(s).trim_end().to_string();
                if f { s.to_ascii_lowercase() } else { s }
            };
            let base = lower(&e[0..8], e[12] & 0x08 != 0);
            let ext = lower(&e[8..11], e[12] & 0x10 != 0);
            if ext.is_empty() { base } else { format!("{base}.{ext}") }
        } else {
            let units: Vec<u16> = lfn.iter().rev().flatten().copied().collect();
            utf16(&units)
        };
        lfn.clear();
        if name == "." || name == ".." {
            continue;
        }
        let hi = if fat32 { le16(e, 20) << 16 } else { 0 };
        out.push(Entry {
            name,
            is_dir: attr & 0x10 != 0,
            first: (hi | le16(e, 26)) as u32,
            size: le32(e, 28),
            modified: dos_ms(le16(e, 24), le16(e, 22), 0),
            contig: false,
        });
    }
    out
}

fn parse_exfat(raw: &[u8]) -> Vec<Entry> {
    let mut out = Vec::new();
    let ents = raw.as_chunks::<32>().0;
    let mut i = 0;
    while i < ents.len() {
        let e = &ents[i];
        if e[0] == 0x00 {
            break;
        }
        if e[0] != 0x85 || i + 1 >= ents.len() || ents[i + 1][0] != 0xC0 {
            i += 1;
            continue;
        }
        let secondary = e[1] as usize;
        let s = &ents[i + 1];
        let name_len = s[3] as usize;
        let mut units = Vec::with_capacity(name_len);
        for n in ents.iter().skip(i + 2).take(secondary.saturating_sub(1)) {
            if n[0] != 0xC1 {
                break;
            }
            for k in 0..15 {
                units.push(le16(n, 2 + k * 2) as u16);
            }
        }
        units.truncate(name_len);
        out.push(Entry {
            name: String::from_utf16_lossy(&units),
            is_dir: le16(e, 4) & 0x10 != 0,
            first: le32(s, 20) as u32,
            size: le32(s, 24) | (le32(s, 28) << 32),
            // Horodatage de modification (offset 12) ; octet 23 : décalage UTC par quarts d'heure si bit 7.
            modified: dos_ms(le32(e, 12) >> 16, le32(e, 12) & 0xFFFF, if e[23] & 0x80 != 0 { ((((e[23] & 0x7F) << 1) as i8) >> 1) as i64 * 15 } else { 0 }),
            contig: s[1] & 0x02 != 0,
        });
        i += 1 + secondary;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn put16(b: &mut [u8], o: usize, v: u16) {
        b[o..o + 2].copy_from_slice(&v.to_le_bytes());
    }
    fn put32(b: &mut [u8], o: usize, v: u32) {
        b[o..o + 4].copy_from_slice(&v.to_le_bytes());
    }

    /// FAT12 : 512 o/secteur, 1 secteur/cluster, 1 FAT d'un secteur, 16 entrées racine.
    /// Racine : sous-dossier « Default » (nom long) → fichier « History » sur 2 clusters
    /// non contigus (3 → 5), pour vérifier le décodage pair/impair de la FAT12.
    #[test]
    fn fat12_dossier_nom_long_et_chaine() {
        let mut img = vec![0u8; 512 * 40];
        let b = &mut img[..512];
        b[0] = 0xEB;
        b[3..11].copy_from_slice(b"MSDOS5.0");
        put16(b, 11, 512);
        b[13] = 1;
        put16(b, 14, 1);
        b[16] = 1;
        put16(b, 17, 16);
        put16(b, 19, 40);
        put16(b, 22, 1);
        b[510] = 0x55;
        b[511] = 0xAA;
        // FAT au secteur 1 : 2 → EOC (dossier), 3 → 5, 5 → EOC.
        let set12 = |img: &mut Vec<u8>, c: usize, v: u16| {
            let o = 512 + c + c / 2;
            let cur = u16::from_le_bytes([img[o], img[o + 1]]);
            let nv = if c & 1 == 1 { (cur & 0x000F) | (v << 4) } else { (cur & 0xF000) | v };
            img[o..o + 2].copy_from_slice(&nv.to_le_bytes());
        };
        set12(&mut img, 2, 0xFFF);
        set12(&mut img, 3, 5);
        set12(&mut img, 5, 0xFFF);
        // Racine au secteur 2 (1 secteur) ; données (cluster 2) au secteur 3.
        let root = 1024;
        let lfn = &mut img[root..root + 32];
        lfn[0] = 0x41;
        for (i, ch) in "Default".encode_utf16().chain([0u16]).chain([0xFFFF; 5]).enumerate() {
            let o = [1, 3, 5, 7, 9, 14, 16, 18, 20, 22, 24, 28, 30][i];
            put16(lfn, o, ch);
        }
        lfn[11] = 0x0F;
        let sh = &mut img[root + 32..root + 64];
        sh[0..11].copy_from_slice(b"DEFAULT    ");
        sh[11] = 0x10;
        put16(sh, 26, 2);
        // Contenu du dossier (cluster 2, secteur 3) : fichier HISTORY de 600 octets.
        let d = 512 * 3;
        img[d..d + 11].copy_from_slice(b"HISTORY    ");
        put16(&mut img, d + 26, 3);
        put32(&mut img, d + 28, 600);
        let c3 = 512 * 4;
        let c5 = 512 * 6;
        img[c3..c3 + 512].fill(b'A');
        img[c5..c5 + 88].fill(b'B');

        let mut fs = FatFs::open(Cursor::new(img)).unwrap();
        assert_eq!(fs.kind, Kind::Fat12);
        let root = fs.root().unwrap();
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].name, "Default");
        assert!(root[0].is_dir);
        let sub = fs.list(&root[0]).unwrap();
        assert_eq!(sub[0].name, "HISTORY");
        let data = fs.read(&sub[0], u64::MAX).unwrap();
        assert_eq!(data.len(), 600);
        assert!(data[..512].iter().all(|&c| c == b'A'));
        assert!(data[512..].iter().all(|&c| c == b'B'));
    }

    /// exFAT : 512 o/secteur, 1 secteur/cluster. Racine (cluster 4, via FAT) contenant
    /// « places.sqlite » contigu (NoFatChain) sur les clusters 5-6.
    #[test]
    fn exfat_fichier_contigu() {
        let mut img = vec![0u8; 512 * 32];
        let b = &mut img[..512];
        b[0] = 0xEB;
        b[3..11].copy_from_slice(b"EXFAT   ");
        put32(b, 80, 1); // FAT au secteur 1
        put32(b, 88, 8); // tas de clusters au secteur 8
        put32(b, 92, 20);
        put32(b, 96, 4);
        b[108] = 9;
        b[109] = 0;
        put32(&mut img, 512 + 4 * 4, 0xFFFF_FFFF);
        let root = 512 * (8 + 2);
        let name: Vec<u16> = "places.sqlite".encode_utf16().collect();
        let f = &mut img[root..root + 32];
        f[0] = 0x85;
        f[1] = 2;
        let s = &mut img[root + 32..root + 64];
        s[0] = 0xC0;
        s[1] = 0x03;
        s[3] = name.len() as u8;
        put32(s, 20, 5);
        put32(s, 24, 700);
        let n = &mut img[root + 64..root + 96];
        n[0] = 0xC1;
        for (k, u) in name.iter().enumerate() {
            put16(n, 2 + k * 2, *u);
        }
        let c5 = 512 * (8 + 3);
        img[c5..c5 + 700].fill(b'Z');

        let mut fs = FatFs::open(Cursor::new(img)).unwrap();
        let root = fs.root().unwrap();
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].name, "places.sqlite");
        let data = fs.read(&root[0], u64::MAX).unwrap();
        assert_eq!(data.len(), 700);
        assert!(data.iter().all(|&c| c == b'Z'));
    }
}

#[cfg(test)]
mod date_tests {
    #[test]
    fn dos_dates() {
        // 2024-03-15 13:45:30 : date (44<<9 | 3<<5 | 15), heure (13<<11 | 45<<5 | 15)
        let (d, t) = ((44 << 9) | (3 << 5) | 15, (13 << 11) | (45 << 5) | 15);
        assert_eq!(super::dos_ms(d, t, 0), Some(1_710_510_330_000));
        assert_eq!(super::dos_ms(d, t, 60), Some(1_710_510_330_000 - 3_600_000)); // UTC+1
        assert_eq!(super::dos_ms(0, 0, 0), None); // champ vide
    }
}
