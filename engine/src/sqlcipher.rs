//! Bases SQLCipher (Session, Zoom…) déchiffrées vers une copie temporaire en clair,
//! ensuite lue comme toute base SQLite (`ReadOnlyDb`). La source n'est jamais écrite.
//!
//! Format : sel = 16 premiers octets ; chaque page est chiffrée en AES-256-CBC, sa
//! réserve de fin porte l'IV puis le HMAC (données chiffrées || IV || n° de page LE).
//! Clé HMAC = PBKDF2(clé de chiffrement, sel ^ 0x3a, 2 itérations). Le journal `-wal`,
//! chiffré page par page de la même façon, est rejoué sur la copie (trames validées).

use crate::db::ReadOnlyDb;
use aes::Aes256;
use cipher::{block_padding::NoPadding, BlockDecryptMut, KeyIvInit};
use hmac::{Hmac, Mac};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub enum Key {
    /// Clé brute de 32 octets (`PRAGMA key = "x'…'"`), utilisée telle quelle.
    Raw([u8; 32]),
    /// Phrase de passe, dérivée par PBKDF2.
    Passphrase(Vec<u8>),
}

/// Paramètres d'une version de SQLCipher.
#[derive(Clone, Copy)]
pub struct Profile {
    pub page_size: usize,
    pub kdf_iter: u32,
    /// HMAC et PBKDF2 en SHA-512 (v4) ; SHA-1 sinon (v3).
    pub sha512: bool,
}

pub const V4: Profile = Profile { page_size: 4096, kdf_iter: 256_000, sha512: true };
pub const V3: Profile = Profile { page_size: 1024, kdf_iter: 64_000, sha512: false };

const SQLITE_HEAD: &[u8; 16] = b"SQLite format 3\0";

impl Profile {
    fn hmac_len(&self) -> usize {
        if self.sha512 { 64 } else { 20 }
    }
    /// Réserve de fin de page : IV + HMAC, arrondie au bloc AES.
    fn reserve(&self) -> usize {
        (16 + self.hmac_len()).div_ceil(16) * 16
    }
    fn pbkdf2(&self, pass: &[u8], salt: &[u8], iter: u32) -> [u8; 32] {
        let mut out = [0u8; 32];
        if self.sha512 {
            pbkdf2::pbkdf2_hmac::<sha2::Sha512>(pass, salt, iter, &mut out);
        } else {
            pbkdf2::pbkdf2_hmac::<sha1::Sha1>(pass, salt, iter, &mut out);
        }
        out
    }
    fn hmac(&self, key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
        fn run<M: Mac + hmac::digest::KeyInit>(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
            let mut m = <M as Mac>::new_from_slice(key).expect("toute longueur de clé HMAC");
            parts.iter().for_each(|p| m.update(p));
            m.finalize().into_bytes().to_vec()
        }
        if self.sha512 { run::<Hmac<sha2::Sha512>>(key, parts) } else { run::<Hmac<sha1::Sha1>>(key, parts) }
    }
}

/// Clés de chiffrement et de HMAC d'une base pour un profil.
struct Keys {
    p: Profile,
    enc: [u8; 32],
    mac: [u8; 32],
}

impl Keys {
    fn new(p: Profile, key: &Key, salt: &[u8]) -> Keys {
        let enc = match key {
            Key::Raw(k) => *k,
            Key::Passphrase(pass) => p.pbkdf2(pass, salt, p.kdf_iter),
        };
        let mac_salt: Vec<u8> = salt.iter().map(|b| b ^ 0x3a).collect();
        let mac = p.pbkdf2(&enc, &mac_salt, 2);
        Keys { p, enc, mac }
    }

    /// Page `pgno` (1 = première) déchiffrée ; `None` si son HMAC est faux.
    fn page(&self, pgno: u32, page: &[u8]) -> Option<Vec<u8>> {
        let (ps, res) = (self.p.page_size, self.p.reserve());
        let start = if pgno == 1 { 16 } else { 0 };
        let (data, iv) = (&page[start..ps - res], &page[ps - res..ps - res + 16]);
        let tag = &page[ps - res + 16..ps - res + 16 + self.p.hmac_len()];
        if self.p.hmac(&self.mac, &[data, iv, &pgno.to_le_bytes()]) != tag {
            return None;
        }
        let mut clear = data.to_vec();
        cbc::Decryptor::<Aes256>::new(&self.enc.into(), iv.into()).decrypt_padded_mut::<NoPadding>(&mut clear).ok()?;
        let mut out = Vec::with_capacity(ps);
        if pgno == 1 {
            out.extend_from_slice(SQLITE_HEAD);
        }
        out.extend_from_slice(&clear);
        out.extend_from_slice(&page[ps - res..]);
        Some(out)
    }
}

/// Vrai si `path` est une base SQLite en clair (et non chiffrée).
pub fn is_plain_sqlite(path: &Path) -> bool {
    let mut head = [0u8; 16];
    std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut head)).is_ok() && &head == SQLITE_HEAD
}

/// Déchiffre `path` (et son `-wal` s'il existe) avec le premier profil dont le HMAC
/// de la page 1 est valide, puis ouvre la copie en clair en lecture seule.
pub fn decrypt_to_temp(path: &Path, key: &Key, profiles: &[Profile]) -> Result<ReadOnlyDb, String> {
    decrypt_with_report(path, key, profiles).map(|(db, _)| db)
}

/// Comme `decrypt_to_temp`, avec le compte rendu de ce qui n'a pas pu être lu
/// (pages illisibles, journal WAL appliqué, ignoré ou interrompu), à porter dans
/// les notes de l'artefact : rien n'est écarté sans le dire.
pub fn decrypt_with_report(path: &Path, key: &Key, profiles: &[Profile]) -> Result<(ReadOnlyDb, Vec<String>), String> {
    let mut src = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut salt = [0u8; 16];
    src.read_exact(&mut salt).map_err(|_| "fichier trop court pour une base SQLCipher".to_string())?;
    let mut tried_any = false;
    for p in profiles {
        let mut first = vec![0u8; p.page_size];
        src.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        if src.read_exact(&mut first).is_err() {
            continue;
        }
        tried_any = true;
        let keys = Keys::new(*p, key, &salt);
        let Some(page1) = keys.page(1, &first) else { continue };
        return write_clear(path, &mut src, &keys, page1);
    }
    Err(if tried_any {
        "clé incorrecte (ou version de SQLCipher non reconnue) : HMAC de la première page invalide".into()
    } else {
        "fichier trop court pour une base SQLCipher".into()
    })
}

/// Écrit la copie en clair page par page (jamais tout en mémoire), rejoue le WAL, ouvre.
fn write_clear(path: &Path, src: &mut std::fs::File, keys: &Keys, page1: Vec<u8>) -> Result<(ReadOnlyDb, Vec<String>), String> {
    let ps = keys.p.page_size;
    let tmp = tempfile::TempDir::new().map_err(|e| e.to_string())?;
    let dst = tmp.path().join("clair.sqlite");
    let mut out = std::io::BufWriter::new(std::fs::File::create(&dst).map_err(|e| e.to_string())?);
    out.write_all(&page1).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; ps];
    let (mut pgno, mut bad, mut notes) = (2u32, 0usize, Vec::new());
    loop {
        match src.read_exact(&mut buf) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break, // fin (dernière page incomplète ignorée)
            Err(e) => {
                notes.push(format!("Lecture interrompue a la page {pgno} : {e} ; la suite de la base n'est pas lue."));
                break;
            }
        }
        // Page corrompue (HMAC faux) : remplie de zéros plutôt qu'inventée, et comptée.
        let page = keys.page(pgno, &buf).unwrap_or_else(|| {
            bad += 1;
            vec![0u8; ps]
        });
        out.write_all(&page).map_err(|e| e.to_string())?;
        pgno += 1;
    }
    if bad > 0 {
        notes.push(format!("{bad} page(s) illisible(s) (controle HMAC faux) : leur contenu manque, des lignes peuvent etre absentes."));
    }
    let mut out = out.into_inner().map_err(|e| e.to_string())?;
    notes.extend(replay_wal(path, keys, &mut out)?);
    // Copie autonome : mode de journal classique (octets 18-19), sinon SQLite exige le -wal.
    out.seek(SeekFrom::Start(18)).and_then(|_| out.write_all(&[1, 1])).map_err(|e| e.to_string())?;
    drop(out);
    Ok((ReadOnlyDb::from_plain_temp(tmp, dst)?, notes))
}

/// Rejoue sur la copie les trames validées du journal `-wal` (jusqu'à la dernière
/// trame de validation dont le sel correspond à l'en-tête du journal).
/// Retourne les notes du compte rendu (trames appliquées, journal ignoré ou interrompu).
fn replay_wal(path: &Path, keys: &Keys, out: &mut std::fs::File) -> Result<Vec<String>, String> {
    let mut wal_path = path.as_os_str().to_owned();
    wal_path.push("-wal");
    let Ok(mut wal) = std::fs::File::open(&wal_path) else { return Ok(vec![]) };
    let ps = keys.p.page_size;
    let mut head = [0u8; 32];
    if wal.read_exact(&mut head).is_err() {
        return Ok(vec!["Journal WAL present mais vide ou tronque : ignore.".into()]);
    }
    let wal_ps = u32::from_be_bytes(head[8..12].try_into().unwrap()) as usize;
    if wal_ps != ps {
        return Ok(vec![format!("Journal WAL ignore : taille de page {wal_ps} differente de celle de la base ({ps}).")]);
    }
    let salts = &head[16..24];
    let (mut pending, mut frame, mut applied, mut n) = (Vec::new(), vec![0u8; 24 + ps], 0usize, 0usize);
    let mut notes = Vec::new();
    while wal.read_exact(&mut frame).is_ok() {
        n += 1;
        // Sel différent : trames d'un cycle de journal antérieur, déjà fusionnées.
        if &frame[8..16] != salts {
            break;
        }
        let pgno = u32::from_be_bytes(frame[0..4].try_into().unwrap());
        let Some(page) = keys.page(pgno, &frame[24..]).filter(|_| pgno > 0) else {
            notes.push(format!("Journal WAL : trame {n} illisible (controle HMAC faux), les trames suivantes ne sont pas appliquees."));
            break;
        };
        pending.push((pgno, page));
        // Trame de validation : taille de la base après la transaction non nulle.
        // shortcut: la copie n'est pas tronquée à cette taille (l'en-tête porte la bonne), à revoir si une base rétrécit.
        if frame[4..8] != [0, 0, 0, 0] {
            for (pg, p) in pending.drain(..) {
                out.seek(SeekFrom::Start((pg as u64 - 1) * ps as u64)).map_err(|e| e.to_string())?;
                out.write_all(&p).map_err(|e| e.to_string())?;
                applied += 1;
            }
        }
    }
    if !pending.is_empty() {
        notes.push(format!("Journal WAL : {} trame(s) d'une transaction non validee ignoree(s).", pending.len()));
    }
    notes.insert(0, format!("Journal WAL (-wal) : {applied} trame(s) appliquee(s) a la copie dechiffree."));
    Ok(notes)
}
