//! Lecteur LevelDB minimal, en lecture seule (journaux `.log`, tables
//! `.ldb`/`.sst` compressées Snappy). Sert à « Sync Data » et au stockage
//! local des extensions Chromium.
//!
//! Lecture forensique : tous les enregistrements « put » sont renvoyés, y
//! compris les anciennes versions d'une même clé encore présentes sur disque.

use std::path::Path;

/// Paires (clé utilisateur, valeur) de tous les fichiers du dossier.
pub fn read_dir(dir: &Path) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
        if !matches!(ext.as_str(), "log" | "ldb" | "sst") {
            continue;
        }
        let Ok(data) = std::fs::read(&p) else { continue };
        if ext == "log" {
            read_log(&data, &mut out);
        } else {
            read_table(&data, &mut out);
        }
    }
    out
}

pub(crate) fn varint(d: &[u8], p: &mut usize) -> Option<u64> {
    let mut v = 0u64;
    let mut shift = 0;
    while shift < 64 {
        let b = *d.get(*p)?;
        *p += 1;
        v |= ((b & 0x7f) as u64) << shift;
        if b & 0x80 == 0 {
            return Some(v);
        }
        shift += 7;
    }
    None
}

/// Tranche préfixée par sa longueur (varint).
pub(crate) fn slice<'a>(d: &'a [u8], p: &mut usize) -> Option<&'a [u8]> {
    let n = usize::try_from(varint(d, p)?).ok()?;
    let s = d.get(*p..p.checked_add(n)?)?;
    *p += n;
    Some(s)
}

// --- Journal (.log) : blocs de 32 Kio, enregistrements fragmentés ------------

fn read_log(data: &[u8], out: &mut Vec<(Vec<u8>, Vec<u8>)>) {
    const BLOCK: usize = 32768;
    let mut rec: Vec<u8> = Vec::new();
    let mut pos = 0;
    while pos + 7 <= data.len() {
        let left = BLOCK - pos % BLOCK;
        if left < 7 {
            pos += left;
            continue;
        }
        let len = u16::from_le_bytes([data[pos + 4], data[pos + 5]]) as usize;
        let typ = data[pos + 6];
        let start = pos + 7;
        let end = start + len;
        if typ == 0 || end > data.len() || len > left - 7 {
            pos += left; // bourrage ou fragment tronqué : bloc suivant
            continue;
        }
        let frag = &data[start..end];
        match typ {
            1 => write_batch(frag, out),
            2 => rec = frag.to_vec(),
            3 => rec.extend_from_slice(frag),
            4 => {
                rec.extend_from_slice(frag);
                write_batch(&rec, out);
                rec.clear();
            }
            _ => {}
        }
        pos = end;
    }
}

/// WriteBatch : séquence (8) + nombre (4), puis (tag, clé[, valeur]).
fn write_batch(b: &[u8], out: &mut Vec<(Vec<u8>, Vec<u8>)>) {
    let mut p = 12;
    while p < b.len() {
        let tag = b[p];
        p += 1;
        let Some(k) = slice(b, &mut p) else { return };
        match tag {
            1 => {
                let Some(v) = slice(b, &mut p) else { return };
                out.push((k.to_vec(), v.to_vec()));
            }
            0 => {} // suppression
            _ => return,
        }
    }
}

// --- Tables (.ldb / .sst) ---------------------------------------------------

fn read_table(d: &[u8], out: &mut Vec<(Vec<u8>, Vec<u8>)>) {
    if d.len() < 48 || d[d.len() - 8..] != [0x57, 0xfb, 0x80, 0x8b, 0x24, 0x75, 0x47, 0xdb] {
        return;
    }
    let f = &d[d.len() - 48..];
    let mut p = 0;
    let handles: Vec<u64> = (0..4).filter_map(|_| varint(f, &mut p)).collect();
    let [_, _, io, is] = handles[..] else { return };
    let Some(index) = block(d, io, is) else { return };
    for (_, h) in entries(&index) {
        let mut q = 0;
        let (Some(o), Some(s)) = (varint(&h, &mut q), varint(&h, &mut q)) else { continue };
        let Some(blk) = block(d, o, s) else { continue };
        for (k, v) in entries(&blk) {
            // Clé interne = clé utilisateur + 8 octets (séquence << 8 | type), type 1 = valeur.
            if k.len() >= 8 && k[k.len() - 8] == 1 {
                out.push((k[..k.len() - 8].to_vec(), v));
            }
        }
    }
}

fn block(d: &[u8], off: u64, size: u64) -> Option<Vec<u8>> {
    let o = usize::try_from(off).ok()?;
    let end = o.checked_add(usize::try_from(size).ok()?)?;
    let raw = d.get(o..end)?;
    match *d.get(end)? {
        0 => Some(raw.to_vec()),
        1 => snappy(raw),
        _ => None,
    }
}

fn entries(b: &[u8]) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    if b.len() < 4 {
        return out;
    }
    let n = u32::from_le_bytes([b[b.len() - 4], b[b.len() - 3], b[b.len() - 2], b[b.len() - 1]]) as usize;
    let Some(end) = n.checked_mul(4).and_then(|x| b.len().checked_sub(4 + x)) else { return out };
    let mut p = 0;
    let mut key: Vec<u8> = Vec::new();
    while p < end {
        let (Some(sh), Some(ns), Some(vl)) = (varint(b, &mut p), varint(b, &mut p), varint(b, &mut p)) else { break };
        let (sh, ns, vl) = (sh as usize, ns as usize, vl as usize);
        if sh > key.len() {
            break;
        }
        let Some(kd) = b.get(p..p.saturating_add(ns)) else { break };
        key.truncate(sh);
        key.extend_from_slice(kd);
        p += ns;
        let Some(v) = b.get(p..p.saturating_add(vl)) else { break };
        out.push((key.clone(), v.to_vec()));
        p += vl;
    }
    out
}

/// Décompression Snappy brute, pour les autres lecteurs (IndexedDB Firefox).
pub(crate) fn snappy_raw(src: &[u8]) -> Option<Vec<u8>> {
    snappy(src)
}

/// Décompression Snappy brute (format « block », sans en-tête de trame).
fn snappy(src: &[u8]) -> Option<Vec<u8>> {
    let mut p = 0;
    let total = usize::try_from(varint(src, &mut p)?).ok()?;
    let mut out: Vec<u8> = Vec::with_capacity(total.min(1 << 24));
    while p < src.len() {
        let tag = src[p];
        p += 1;
        let (len, off) = match tag & 3 {
            0 => {
                let mut n = (tag >> 2) as usize;
                if n >= 60 {
                    let extra = n - 59;
                    let b = src.get(p..p + extra)?;
                    n = b.iter().rev().fold(0usize, |a, &x| (a << 8) | x as usize);
                    p += extra;
                }
                out.extend_from_slice(src.get(p..p.checked_add(n + 1)?)?);
                p += n + 1;
                continue;
            }
            1 => {
                let b = *src.get(p)? as usize;
                p += 1;
                (((tag >> 2) & 7) as usize + 4, ((tag as usize >> 5) << 8) | b)
            }
            2 => {
                let b = src.get(p..p + 2)?;
                p += 2;
                ((tag >> 2) as usize + 1, u16::from_le_bytes([b[0], b[1]]) as usize)
            }
            _ => {
                let b = src.get(p..p + 4)?;
                p += 4;
                ((tag >> 2) as usize + 1, u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
            }
        };
        if off == 0 || off > out.len() {
            return None;
        }
        let start = out.len() - off;
        for i in 0..len {
            out.push(out[start + i]); // copie avec recouvrement possible
        }
    }
    (out.len() == total).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snappy_literal_and_copy() {
        assert_eq!(snappy(&[5, 0x10, b'h', b'e', b'l', b'l', b'o']).unwrap(), b"hello");
        // "abc" littéral puis copie 6 octets à l'offset 3.
        assert_eq!(snappy(&[9, 0x08, b'a', b'b', b'c', 0x09, 3]).unwrap(), b"abcabcabc");
        assert!(snappy(&[9, 0x08, b'a', b'b', b'c']).is_none());
    }

    #[test]
    fn log_full_record() {
        let mut batch = vec![0u8; 12];
        batch.extend_from_slice(&[1, 3, b'k', b'e', b'y', 2, b'v', b'1']);
        batch.extend_from_slice(&[0, 1, b'x']); // suppression ignorée
        let mut log = vec![0, 0, 0, 0];
        log.extend_from_slice(&(batch.len() as u16).to_le_bytes());
        log.push(1);
        log.extend_from_slice(&batch);
        let mut out = Vec::new();
        read_log(&log, &mut out);
        assert_eq!(out, vec![(b"key".to_vec(), b"v1".to_vec())]);
    }

    #[test]
    fn block_entries_prefix_compression() {
        // "apple"="1", puis "apply"="2" partageant 4 octets ; 1 point de redémarrage.
        let mut b = vec![0, 5, 1];
        b.extend_from_slice(b"apple1");
        b.extend_from_slice(&[4, 1, 1, b'y', b'2']);
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(&1u32.to_le_bytes());
        let e = entries(&b);
        assert_eq!(e[1], (b"apply".to_vec(), b"2".to_vec()));
    }
}
