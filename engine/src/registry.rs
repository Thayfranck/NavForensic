//! Registre Windows en lecture seule : ruches hors ligne (format « regf » :
//! NTUSER.DAT, SOFTWARE, SYSTEM extraits d'une image) et registre de la
//! machine (auto-détection « Ce poste », API Win32 en lecture seule).
//!
//! Les deux sources exposent la même interface `Key` ; les extracteurs (P2P)
//! ne savent pas d'où vient la clé.

/// Valeur de registre.
#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Str(String),
    U32(u32),
    U64(u64),
    Multi(Vec<String>),
    Bin(Vec<u8>),
}

impl Val {
    fn from_raw(ty: u32, d: &[u8]) -> Val {
        match ty {
            1 | 2 | 6 => Val::Str(utf16z(d)),
            4 if d.len() >= 4 => Val::U32(u32::from_le_bytes(d[..4].try_into().unwrap())),
            11 if d.len() >= 8 => Val::U64(u64::from_le_bytes(d[..8].try_into().unwrap())),
            7 => Val::Multi(utf16z_all(d)),
            _ => Val::Bin(d.to_vec()),
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Val::Str(s) => Some(s),
            _ => None,
        }
    }
    /// Texte lisible (binaire en hexadécimal, tronqué).
    pub fn display(&self) -> String {
        match self {
            Val::Str(s) => s.clone(),
            Val::U32(n) => n.to_string(),
            Val::U64(n) => n.to_string(),
            Val::Multi(v) => v.join(" | "),
            Val::Bin(b) => {
                let h = hex::encode(&b[..b.len().min(256)]);
                if b.len() > 256 { format!("{h}… ({} octets)", b.len()) } else { h }
            }
        }
    }
}

/// Chaîne UTF-16LE jusqu'au premier NUL.
pub fn utf16z(d: &[u8]) -> String {
    let u: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
    String::from_utf16_lossy(&u)
}

fn utf16z_all(d: &[u8]) -> Vec<String> {
    let u: Vec<u16> = d.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    u.split(|&c| c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect()
}

/// Clé de registre (ruche hors ligne ou registre de la machine).
pub trait Key: Sized {
    fn name(&self) -> String;
    /// Dernière écriture de la clé (ms Unix UTC).
    fn mtime(&self) -> Option<i64>;
    fn subkeys(&self) -> Vec<Self>;
    fn values(&self) -> Vec<(String, Val)>;
    /// Sous-clé par chemin relatif « A\\B » (casse ignorée).
    fn sub(&self, path: &str) -> Option<Self> {
        let mut parts = path.split('\\').filter(|p| !p.is_empty());
        let first = parts.next()?;
        let mut k = self.subkeys().into_iter().find(|k| k.name().eq_ignore_ascii_case(first))?;
        for p in parts {
            k = k.subkeys().into_iter().find(|k| k.name().eq_ignore_ascii_case(p))?;
        }
        Some(k)
    }
    fn value(&self, name: &str) -> Option<Val> {
        self.values().into_iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v)
    }
    fn str_value(&self, name: &str) -> Option<String> {
        self.value(name).and_then(|v| v.as_str().map(str::to_string)).filter(|s| !s.is_empty())
    }
}

// --- Ruche hors ligne (regf) ------------------------------------------------------

/// Ruche chargée en mémoire.
pub struct Hive {
    data: Vec<u8>,
    root: usize,
}

const HBIN: usize = 4096;
/// Garde-fou contre les listes corrompues ou bouclées.
const MAX_ITEMS: usize = 100_000;

impl Hive {
    pub fn parse(data: Vec<u8>) -> Result<Hive, String> {
        if data.len() < HBIN + 8 || &data[..4] != b"regf" {
            return Err("Ruche de registre invalide (signature regf absente)".into());
        }
        let root = u32::from_le_bytes(data[0x24..0x28].try_into().unwrap()) as usize;
        let h = Hive { data, root: 0 };
        let root = h.cell(root).filter(|&o| h.sig(o) == *b"nk").ok_or("Clé racine introuvable dans la ruche")?;
        Ok(Hive { root, ..h })
    }
    pub fn root(&self) -> HKey<'_> {
        HKey { h: self, off: self.root }
    }
    /// Position (dans le fichier) des données d'une cellule.
    fn cell(&self, off: usize) -> Option<usize> {
        let p = HBIN.checked_add(off)?.checked_add(4)?;
        (off != 0xFFFF_FFFF && p < self.data.len()).then_some(p)
    }
    fn u16(&self, p: usize) -> u16 {
        self.data.get(p..p + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&self, p: usize) -> u32 {
        self.data.get(p..p + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn sig(&self, p: usize) -> [u8; 2] {
        [self.data.get(p).copied().unwrap_or(0), self.data.get(p + 1).copied().unwrap_or(0)]
    }
    fn bytes(&self, p: usize, n: usize) -> &[u8] {
        let e = p.saturating_add(n).min(self.data.len());
        &self.data[p.min(e)..e]
    }
    /// Cellules nk d'une liste de sous-clés (lf, lh, li, ri).
    fn list(&self, off: u32, out: &mut Vec<usize>, depth: u8) {
        let Some(p) = self.cell(off as usize) else { return };
        let n = self.u16(p + 2) as usize;
        let (step, ri) = match &self.sig(p) {
            b"lf" | b"lh" => (8, false),
            b"li" => (4, false),
            b"ri" => (4, true),
            _ => return,
        };
        for i in 0..n.min(MAX_ITEMS) {
            let o = self.u32(p + 4 + i * step);
            if ri {
                if depth < 4 {
                    self.list(o, out, depth + 1);
                }
            } else if let Some(c) = self.cell(o as usize).filter(|&c| self.sig(c) == *b"nk") {
                out.push(c);
            }
            if out.len() > MAX_ITEMS {
                return;
            }
        }
    }
    fn vk(&self, p: usize) -> Option<(String, Val)> {
        if self.sig(p) != *b"vk" {
            return None;
        }
        let nlen = self.u16(p + 2) as usize;
        let size = self.u32(p + 4);
        let doff = self.u32(p + 8);
        let ty = self.u32(p + 12);
        let ascii = self.u16(p + 16) & 1 != 0;
        let raw = self.bytes(p + 20, nlen);
        let name = if ascii { raw.iter().map(|&c| c as char).collect() } else { utf16z(raw) };
        let data: Vec<u8> = if size & 0x8000_0000 != 0 {
            // Donnée de 4 octets au plus, rangée à la place du pointeur.
            self.bytes(p + 8, (size & 0x7FFF_FFFF).min(4) as usize).to_vec()
        } else {
            let len = size as usize;
            let c = self.cell(doff as usize)?;
            if self.sig(c) == *b"db" && len > 16344 {
                // « Big data » : liste de segments de 16 344 octets.
                let segs = self.u16(c + 2) as usize;
                let list = self.cell(self.u32(c + 4) as usize)?;
                let mut d = Vec::with_capacity(len);
                for i in 0..segs {
                    let s = self.cell(self.u32(list + i * 4) as usize)?;
                    d.extend_from_slice(self.bytes(s, 16344.min(len - d.len())));
                }
                d
            } else {
                self.bytes(c, len).to_vec()
            }
        };
        Some((name, Val::from_raw(ty, &data)))
    }
}

/// Clé d'une ruche hors ligne.
#[derive(Clone, Copy)]
pub struct HKey<'a> {
    h: &'a Hive,
    off: usize,
}

impl Key for HKey<'_> {
    fn name(&self) -> String {
        let (h, p) = (self.h, self.off);
        let raw = h.bytes(p + 0x4C, h.u16(p + 0x48) as usize);
        if h.u16(p + 2) & 0x20 != 0 { raw.iter().map(|&c| c as char).collect() } else { utf16z(raw) }
    }
    fn mtime(&self) -> Option<i64> {
        let ft = u64::from_le_bytes(self.h.bytes(self.off + 4, 8).try_into().ok()?);
        crate::time::from_filetime(ft as i64)
    }
    fn subkeys(&self) -> Vec<Self> {
        let mut out = Vec::new();
        if self.h.u32(self.off + 0x14) > 0 {
            self.h.list(self.h.u32(self.off + 0x1C), &mut out, 0);
        }
        out.into_iter().map(|off| HKey { h: self.h, off }).collect()
    }
    fn values(&self) -> Vec<(String, Val)> {
        let (h, p) = (self.h, self.off);
        let n = (h.u32(p + 0x24) as usize).min(MAX_ITEMS);
        let Some(list) = h.cell(h.u32(p + 0x28) as usize).filter(|_| n > 0) else { return vec![] };
        (0..n).filter_map(|i| h.cell(h.u32(list + i * 4) as usize).and_then(|c| h.vk(c))).collect()
    }
}

// --- Registre de la machine (Windows) --------------------------------------------

#[cfg(windows)]
pub mod live {
    use super::{Key, Val};

    type Hkey = isize;
    pub const HKCU: Hkey = 0x8000_0001u32 as i32 as isize;
    pub const HKLM: Hkey = 0x8000_0002u32 as i32 as isize;
    const KEY_READ_64: u32 = 0x20019 | 0x0100; // KEY_READ | KEY_WOW64_64KEY

    #[link(name = "advapi32")]
    extern "system" {
        fn RegOpenKeyExW(k: Hkey, sub: *const u16, opt: u32, sam: u32, out: *mut Hkey) -> i32;
        fn RegCloseKey(k: Hkey) -> i32;
        fn RegEnumKeyExW(k: Hkey, i: u32, name: *mut u16, nlen: *mut u32, r: *mut u32, c: *mut u16, clen: *mut u32, ft: *mut u64) -> i32;
        fn RegEnumValueW(k: Hkey, i: u32, name: *mut u16, nlen: *mut u32, r: *mut u32, ty: *mut u32, d: *mut u8, dlen: *mut u32) -> i32;
        fn RegQueryInfoKeyW(
            k: Hkey, c: *mut u16, clen: *mut u32, r: *mut u32, nsub: *mut u32, maxsub: *mut u32, maxcls: *mut u32,
            nval: *mut u32, maxvname: *mut u32, maxvdata: *mut u32, sec: *mut u32, ft: *mut u64,
        ) -> i32;
    }

    /// Clé ouverte en lecture seule (vue 64 bits), fermée à la destruction.
    pub struct LiveKey {
        h: Hkey,
        name: String,
    }

    impl Drop for LiveKey {
        fn drop(&mut self) {
            unsafe { RegCloseKey(self.h) };
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Ouvre `root\path` en lecture seule.
    pub fn open(root: Hkey, path: &str) -> Option<LiveKey> {
        let mut h: Hkey = 0;
        let w = wide(path);
        (unsafe { RegOpenKeyExW(root, w.as_ptr(), 0, KEY_READ_64, &mut h) } == 0)
            .then(|| LiveKey { h, name: path.rsplit('\\').next().unwrap_or(path).to_string() })
    }

    impl LiveKey {
        /// (nombre de sous-clés, de valeurs, nom de valeur max, donnée max, dernière écriture)
        fn info(&self) -> (u32, u32, u32, u32, u64) {
            let (mut ns, mut nv, mut mn, mut md, mut ft) = (0u32, 0u32, 0u32, 0u32, 0u64);
            let n = std::ptr::null_mut();
            unsafe { RegQueryInfoKeyW(self.h, n, n as _, n as _, &mut ns, n as _, n as _, &mut nv, &mut mn, &mut md, n as _, &mut ft) };
            (ns, nv, mn, md, ft)
        }
    }

    impl Key for LiveKey {
        fn name(&self) -> String {
            self.name.clone()
        }
        fn mtime(&self) -> Option<i64> {
            crate::time::from_filetime(self.info().4 as i64)
        }
        fn subkeys(&self) -> Vec<Self> {
            let mut out = Vec::new();
            let mut buf = [0u16; 256];
            for i in 0.. {
                let mut len = buf.len() as u32;
                let n = std::ptr::null_mut();
                let r = unsafe { RegEnumKeyExW(self.h, i, buf.as_mut_ptr(), &mut len, n as _, n, n as _, n as _) };
                if r != 0 {
                    break;
                }
                let name = String::from_utf16_lossy(&buf[..len as usize]);
                if let Some(k) = open(self.h, &name) {
                    out.push(k);
                }
            }
            out
        }
        fn sub(&self, path: &str) -> Option<Self> {
            open(self.h, path)
        }
        fn values(&self) -> Vec<(String, Val)> {
            let (_, nv, mn, md, _) = self.info();
            let mut name = vec![0u16; mn as usize + 1];
            let mut data = vec![0u8; md as usize + 2];
            let mut out = Vec::new();
            for i in 0..nv {
                let (mut nl, mut dl, mut ty) = (name.len() as u32, data.len() as u32, 0u32);
                let r = unsafe {
                    RegEnumValueW(self.h, i, name.as_mut_ptr(), &mut nl, std::ptr::null_mut(), &mut ty, data.as_mut_ptr(), &mut dl)
                };
                if r == 0 {
                    out.push((String::from_utf16_lossy(&name[..nl as usize]), Val::from_raw(ty, &data[..dl as usize])));
                }
            }
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ruche minimale : racine → « Software » (lf) → valeur « Nom » = « eMule ».
    fn tiny_hive() -> Vec<u8> {
        let mut d = vec![0u8; HBIN];
        d[..4].copy_from_slice(b"regf");
        let mut bin = vec![0u8; 0x1000];
        bin[..4].copy_from_slice(b"hbin");
        let put = |b: &mut Vec<u8>, at: usize, bytes: &[u8]| b[at..at + bytes.len()].copy_from_slice(bytes);
        let nk = |name: &str, nsub: u32, sublist: u32, nval: u32, vlist: u32| {
            let mut c = vec![0u8; 0x4C];
            c[..2].copy_from_slice(b"nk");
            c[2..4].copy_from_slice(&0x20u16.to_le_bytes());
            c[4..12].copy_from_slice(&133_612_345_670_000_000u64.to_le_bytes());
            c[0x14..0x18].copy_from_slice(&nsub.to_le_bytes());
            c[0x1C..0x20].copy_from_slice(&sublist.to_le_bytes());
            c[0x24..0x28].copy_from_slice(&nval.to_le_bytes());
            c[0x28..0x2C].copy_from_slice(&vlist.to_le_bytes());
            c[0x48..0x4A].copy_from_slice(&(name.len() as u16).to_le_bytes());
            c.extend(name.as_bytes());
            c
        };
        // Offsets relatifs au début des hbin (cellule = taille i32 puis données).
        let (root, lf, soft, vl, vk, data) = (0x20u32, 0x100u32, 0x200u32, 0x300u32, 0x400u32, 0x500u32);
        put(&mut bin, root as usize + 4, &nk("ROOT", 1, lf, 0, 0xFFFF_FFFF));
        let mut l = b"lf".to_vec();
        l.extend(1u16.to_le_bytes());
        l.extend(soft.to_le_bytes());
        l.extend([0; 4]);
        put(&mut bin, lf as usize + 4, &l);
        put(&mut bin, soft as usize + 4, &nk("Software", 0, 0xFFFF_FFFF, 1, vl));
        put(&mut bin, vl as usize + 4, &vk.to_le_bytes());
        let txt: Vec<u8> = "eMule\0".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        let mut v = b"vk".to_vec();
        v.extend(3u16.to_le_bytes());
        v.extend((txt.len() as u32).to_le_bytes());
        v.extend(data.to_le_bytes());
        v.extend(1u32.to_le_bytes());
        v.extend(1u16.to_le_bytes());
        v.extend([0, 0]);
        v.extend(b"Nom");
        put(&mut bin, vk as usize + 4, &v);
        put(&mut bin, data as usize + 4, &txt);
        // Petite donnée rangée dans le pointeur : non testée ici (vk ci-dessus).
        d[0x24..0x28].copy_from_slice(&root.to_le_bytes());
        d.extend(bin);
        d
    }

    #[test]
    fn ruche_hors_ligne() {
        let h = Hive::parse(tiny_hive()).unwrap();
        let r = h.root();
        assert_eq!(r.name(), "ROOT");
        let s = r.sub("software").unwrap();
        assert_eq!(s.str_value("nom").as_deref(), Some("eMule"));
        assert!(s.mtime().is_some_and(|t| t > 1_700_000_000_000));
        assert!(r.sub("Software\\absent").is_none());
        assert!(Hive::parse(vec![0; 10]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn registre_de_la_machine() {
        let k = live::open(live::HKLM, "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion").unwrap();
        assert!(k.str_value("ProductName").is_some());
        assert!(k.mtime().is_some());
        assert!(!live::open(live::HKCU, "Software").unwrap().subkeys().is_empty());
    }
}
