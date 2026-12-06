//! Adresses .onion en clair ou dissimulées dans du texte, avec validation de la
//! somme de contrôle v3 (rend-spec-v3 : base32(pubkey | checksum | version)).

use regex::Regex;
use sha3::{Digest, Sha3_256};
use std::collections::HashSet;
use std::sync::OnceLock;

#[derive(Clone, Debug, PartialEq)]
pub struct OnionHit {
    /// `<56|16 car>.onion`, en minuscules.
    pub address: String,
    pub form: &'static str,
    /// `None` pour une adresse v2 (16 caractères).
    pub v3_valid: Option<bool>,
    /// Au plus 120 caractères autour de la trouvaille.
    pub context: String,
}

const B32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

fn b32_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut acc, mut bits) = (0u64, 0u32);
    for c in s.bytes() {
        let v = B32.iter().position(|&b| b == c.to_ascii_lowercase())? as u64;
        acc = (acc << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn b32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let (mut acc, mut bits) = (0u64, 0u32);
    for &b in data {
        acc = (acc << 8) | b as u64;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((acc >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((acc << (5 - bits)) & 31) as usize] as char);
    }
    out
}

fn checksum(pk: &[u8]) -> [u8; 2] {
    let mut h = Sha3_256::new();
    h.update(b".onion checksum");
    h.update(pk);
    h.update([3u8]);
    let d = h.finalize();
    [d[0], d[1]]
}

/// Adresse v3 (56 caractères, sans suffixe) dont la somme de contrôle est juste.
pub fn v3_valid(addr56: &str) -> bool {
    if addr56.len() != 56 {
        return false;
    }
    match b32_decode(addr56) {
        Some(b) if b.len() == 35 => b[34] == 3 && b[32..34] == checksum(&b[..32]),
        _ => false,
    }
}

/// Adresse v3 (56 car.) correspondant à une clé publique ed25519.
pub fn v3_from_pubkey(pk: &[u8; 32]) -> String {
    let mut b = pk.to_vec();
    b.extend(checksum(pk));
    b.push(3);
    b32_encode(&b)
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

fn strict_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // Classes ASCII explicites : sous (?i), [a-z] accepte aussi le K de Kelvin (U+212A) et ſ (U+017F).
    re(&R, r"\b(?:[a-zA-Z0-9-]+\.)*([a-zA-Z2-7]{56}|[a-zA-Z2-7]{16})\.(?i:onion)\b")
}

fn context(text: &str, start: usize, end: usize) -> String {
    let mut a = start.saturating_sub(50);
    while !text.is_char_boundary(a) {
        a -= 1;
    }
    let mut b = (end + 50).min(text.len());
    while !text.is_char_boundary(b) {
        b += 1;
    }
    let s: String = text[a..b].chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    s.chars().take(120).collect()
}

/// Normalisation des obfuscations courantes : caractères invisibles, entités,
/// `[.]`, `(dot)`, espaces autour du point.
fn normalize(text: &str) -> String {
    static ENT: OnceLock<Regex> = OnceLock::new();
    static DOT: OnceLock<Regex> = OnceLock::new();
    static SUF: OnceLock<Regex> = OnceLock::new();
    let s: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}'))
        .collect();
    let s = re(&ENT, r"(?i)%2e|&#46;|&#x2e;|&period;").replace_all(&s, ".");
    let s = re(&DOT, r"(?i)\s*[\[\(\{<]\s*(?:\.|dot|point|punto|punkt)\s*[\]\)\}>]\s*").replace_all(&s, ".");
    re(&SUF, r"(?i)(?:\s*\.\s*|\s+(?:dot|point)\s+)onion\b").replace_all(&s, ".onion").into_owned()
}

/// Étapes 1 à 3 : en clair, normalisé, morceaux validés par la somme de contrôle.
/// `seen` contient les adresses déjà trouvées (toutes formes confondues).
fn scan(text: &str, first_form: Option<&'static str>, out: &mut Vec<OnionHit>, seen: &mut HashSet<String>) {
    let mut push = |addr: String, form: &'static str, ctx: String, out: &mut Vec<OnionHit>| {
        if seen.insert(addr.clone()) {
            let host = addr.trim_end_matches(".onion");
            let v3 = (host.len() == 56).then(|| v3_valid(host));
            out.push(OnionHit { address: addr, form, v3_valid: v3, context: ctx });
        }
    };
    // Les formes avec suffixe n'existent que si le mot « onion » apparaît : on
    // évite ainsi les passes coûteuses sur la grande majorité des fichiers.
    // Seules les fenêtres précédant chaque « onion » sont normalisées (gros fichiers).
    for (a, b) in onion_windows(text) {
        let w = &text[a..b];
        strict(w, first_form.unwrap_or("En clair"), &mut push, out);
        strict(&normalize(w), first_form.unwrap_or("Obfusque"), &mut push, out);
    }
    let norm = if text.len() <= 1 << 16 { normalize(text) } else { text.to_string() };
    // Recherche en octets ASCII : nettement plus rapide que l'Unicode sur de gros textes.
    static CHUNK: OnceLock<regex::bytes::Regex> = OnceLock::new();
    let chunk = CHUNK.get_or_init(|| regex::bytes::Regex::new(r"(?i-u)(?:[a-z2-7][\t\n\x0B\x0C\r \-_.]{0,2}){56,}").unwrap());
    for m in chunk.find_iter(norm.as_bytes()) {
        let raw = std::str::from_utf8(m.as_bytes()).unwrap_or("");
        // (lettre, position dans la correspondance) : une fenêtre est « séparée »
        // si ses 56 lettres ne sont pas contiguës.
        let pos: Vec<(u8, usize)> = raw.bytes().enumerate().filter(|(_, b)| b.is_ascii_alphanumeric()).map(|(i, b)| (b.to_ascii_lowercase(), i)).collect();
        let letters: Vec<u8> = pos.iter().map(|p| p.0).collect();
        // De la prose découpée produit des fenêtres séparées : on exige alors « onion » à proximité.
        let b = norm.as_bytes();
        let near_onion = b[m.start()..(m.end() + 64).min(b.len())].to_ascii_lowercase().windows(5).any(|w| w == b"onion");
        for (i, w) in letters.windows(56).enumerate() {
            let separated = pos[i + 55].1 - pos[i].1 != 55;
            if separated && !near_onion {
                continue;
            }
            // Sans séparateur : jeton isolé de 56 caractères, d'une seule casse (sinon tout
            // texte base64 d'un disque finit par produire une fenêtre valide).
            if !separated && !standalone_token(b, m.start() + pos[i].1, m.start() + pos[i + 55].1 + 1) {
                continue;
            }
            // Une adresse v3 se termine par « d » (version 3) ; de la prose découpée
            // en mots ne contient presque jamais de chiffre 2-7 : exigé si séparateurs.
            if w[55] != b'd' || (separated && !w.iter().any(|b| (b'2'..=b'7').contains(b))) {
                continue;
            }
            let s = std::str::from_utf8(w).unwrap();
            if v3_valid(s) {
                let form = first_form.unwrap_or(if separated { "Obfusque" } else { "Sans suffixe" });
                push(format!("{s}.onion"), form, context(&norm, m.start(), m.end()), out);
            }
        }
    }
}

/// `b[start..end]` est un jeton alphanumérique entier, d'une seule casse.
fn standalone_token(b: &[u8], start: usize, end: usize) -> bool {
    let tok = &b[start..end];
    (start == 0 || !b[start - 1].is_ascii_alphanumeric())
        && b.get(end).is_none_or(|c| !c.is_ascii_alphanumeric())
        && (!tok.iter().any(u8::is_ascii_uppercase) || !tok.iter().any(u8::is_ascii_lowercase))
}

/// Plages [début, fin) couvrant les 400 octets avant chaque « onion » et le mot lui-même, fusionnées.
fn onion_windows(text: &str) -> Vec<(usize, usize)> {
    static O: OnceLock<Regex> = OnceLock::new();
    let mut v: Vec<(usize, usize)> = Vec::new();
    for m in re(&O, r"(?i)onion").find_iter(text) {
        let mut a = m.start().saturating_sub(400);
        while !text.is_char_boundary(a) {
            a -= 1;
        }
        let mut b = (m.end() + 8).min(text.len());
        while !text.is_char_boundary(b) {
            b += 1;
        }
        match v.last_mut() {
            Some(l) if a <= l.1 => l.1 = b,
            _ => v.push((a, b)),
        }
    }
    v
}

fn has_onion(text: &str) -> bool {
    static O: OnceLock<Regex> = OnceLock::new();
    re(&O, r"(?i)onion").is_match(text)
}

/// Adresses avec suffixe : recherche rapide sans capture, puis capture sur la seule correspondance.
fn strict(text: &str, form: &'static str, push: &mut dyn FnMut(String, &'static str, String, &mut Vec<OnionHit>), out: &mut Vec<OnionHit>) {
    for m in strict_re().find_iter(text) {
        let Some(c) = strict_re().captures(m.as_str()) else { continue };
        let g = c.get(1).unwrap();
        push(format!("{}.onion", g.as_str().to_ascii_lowercase()), form, context(text, m.start() + g.start(), m.start() + g.end()), out);
    }
}

/// Toutes les adresses .onion du texte, une ligne par adresse (première forme trouvée).
pub fn find_onions(text: &str) -> Vec<OnionHit> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    scan(text, None, &mut out, &mut seen);
    // Texte retourné : seulement si « noino » (onion à l'envers) apparaît.
    static NOINO: OnceLock<Regex> = OnceLock::new();
    if re(&NOINO, r"(?i)noino").is_match(text) {
        let rev: String = text.chars().rev().collect();
        scan(&rev, Some("Inverse"), &mut out, &mut seen);
    }
    static B64: OnceLock<Regex> = OnceLock::new();
    for m in re(&B64, r"[A-Za-z0-9+/]{60,}={0,2}").find_iter(text) {
        if let Ok(dec) = String::from_utf8(crate::views::b64_decode(m.as_str())) {
            if has_onion(&dec) {
                scan(&dec, Some("Base64"), &mut out, &mut seen);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a() -> String {
        v3_from_pubkey(&[7u8; 32])
    }
    fn forms(t: &str) -> Vec<(String, &'static str)> {
        find_onions(t).into_iter().map(|h| (h.address, h.form)).collect()
    }

    // Repris de la PR #1 : garde-fous contre les faux positifs.
    #[test]
    fn prose_fragmentee_sans_onion_ignoree() {
        let a = a();
        let spaced = a.as_bytes().chunks(8).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join(" ");
        assert!(find_onions(&spaced).is_empty());
        assert_eq!(forms(&format!("{spaced} .onion")), vec![(format!("{a}.onion"), "Obfusque")]);
    }

    #[test]
    fn kelvin_non_ascii_exclu() {
        let a = a();
        assert!(find_onions(&format!("{}\u{212A}{}.onion", &a[..27], &a[28..])).iter().all(|h| h.address.is_ascii()));
    }

    #[test]
    fn base64_aleatoire_sans_faux_positif() {
        const ALPH: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut x: u64 = 7;
        let mut text = String::with_capacity(4 << 20);
        while text.len() < 4 << 20 {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            text.push(if (x >> 20) % 77 == 0 { '\n' } else { ALPH[((x >> 33) % 64) as usize] as char });
        }
        let bad: Vec<_> = forms(&text).into_iter().filter(|(_, f)| matches!(*f, "Sans suffixe" | "Obfusque")).collect();
        assert!(bad.is_empty(), "{bad:?}");
    }

    #[test]
    fn sans_suffixe_dans_un_jeton_plus_long_ignore() {
        let a = a();
        assert!(find_onions(&format!("x{a}")).is_empty());
        let mixed: String = a.chars().enumerate().map(|(i, c)| if i % 2 == 0 { c.to_ascii_uppercase() } else { c }).collect();
        assert!(find_onions(&format!("clé: {mixed} fin")).is_empty());
        assert_eq!(forms(&format!("clé: {} fin", a.to_ascii_uppercase())), vec![(format!("{a}.onion"), "Sans suffixe")]);
    }

    #[test]
    fn somme_controle() {
        let a = a();
        assert!(v3_valid(&a));
        let mut b = a.clone().into_bytes();
        b[0] = if b[0] == b'a' { b'b' } else { b'a' };
        assert!(!v3_valid(std::str::from_utf8(&b).unwrap()));
        assert!(v3_valid("duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad"));
    }

    #[test]
    fn en_clair() {
        let h = find_onions(&format!("voir http://{}.onion/x", a()));
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].form, "En clair");
        assert_eq!(h[0].v3_valid, Some(true));
    }

    #[test]
    fn obfusques() {
        let a = a();
        let dashed: Vec<String> = a.as_bytes().chunks(8).map(|c| String::from_utf8(c.to_vec()).unwrap()).collect();
        for t in [
            format!("{a}[.]onion"),
            format!("{a} (dot) onion"),
            format!("{a}%2Eonion"),
            format!("{a}&#46;onion"),
            format!("{}\u{200B}{}.onion", &a[..20], &a[20..]),
            format!("{} {} . onion", &a[..28], &a[28..]),
            format!("{}.onion", dashed.join("-")),
        ] {
            assert_eq!(forms(&t), vec![(format!("{a}.onion"), "Obfusque")], "{t}");
        }
    }

    #[test]
    fn sans_suffixe() {
        assert_eq!(forms(&format!("clé: {} fin", a())), vec![(format!("{}.onion", a()), "Sans suffixe")]);
    }

    #[test]
    fn inverse() {
        let t: String = format!("{}.onion", a()).chars().rev().collect();
        assert_eq!(forms(&t), vec![(format!("{}.onion", a()), "Inverse")]);
    }

    #[test]
    fn base64() {
        // base64("http://" + a + ".onion"), calculé une fois et figé.
        let enc = "aHR0cDovL2E0ZHFvYnloYTRkcW9ieWhhNGRxb2J5aGE0ZHFvYnloYTRkcW9ieWhhNGRxb2J5aGE0ZHdjNmFkLm9uaW9u";
        assert_eq!(String::from_utf8(crate::views::b64_decode(enc)).unwrap(), format!("http://{}.onion", a()));
        assert_eq!(forms(&format!("x {enc} y")), vec![(format!("{}.onion", a()), "Base64")]);
    }

    #[test]
    fn v2_en_clair() {
        let h = find_onions("expyuzz4wqqyqhjn.onion");
        assert_eq!(h[0].v3_valid, None);
    }

    #[test]
    fn pas_de_faux_positif_base32() {
        let mut x: u64 = 42;
        for i in 0..200 {
            let s: String = (0..56)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    B32[(x >> 59) as usize] as char
                })
                .collect();
            let t = if i % 2 == 0 { s.clone() } else { format!("Le fichier {s} a été copié hier soir.") };
            assert!(find_onions(&t).is_empty(), "{t}");
        }
        let prose = "Le présent rapport décrit les constatations effectuées sur le support saisi. ".repeat(30);
        assert!(find_onions(&prose).is_empty());
    }
}
