//! Détection des adresses Tor `.onion` dans du texte, en clair ou dissimulées
//! (obfusquées, découpées, sans suffixe, inversées, base64).

use regex::Regex;
use sha3::{Digest, Sha3_256};
use std::collections::HashSet;
use std::sync::OnceLock;

const B32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const CONTEXT_MAX: usize = 120;

pub struct OnionHit {
    /// "<56|16 car>.onion" en minuscules
    pub address: String,
    pub form: &'static str,
    pub v3_valid: Option<bool>,
    /// ≤ 120 caractères autour de la correspondance
    pub context: String,
}

fn checksum(pk: &[u8]) -> [u8; 2] {
    let mut h = Sha3_256::new();
    h.update(b".onion checksum");
    h.update(pk);
    h.update([3u8]);
    let d = h.finalize();
    [d[0], d[1]]
}

/// Adresse v3 (56 caractères, sans suffixe) d'une clé publique ed25519.
pub fn v3_from_pubkey(pk: &[u8; 32]) -> String {
    let mut raw = pk.to_vec();
    raw.extend_from_slice(&checksum(pk));
    raw.push(3);
    // 35 octets = 280 bits = 56 symboles de 5 bits, sans bourrage
    let (mut acc, mut bits, mut out) = (0u64, 0, String::with_capacity(56));
    for b in raw {
        acc = (acc << 8) | b as u64;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((acc >> bits) & 31) as usize] as char);
        }
    }
    out
}

/// Vrai si `addr56` est une adresse v3 bien formée (version 3, somme de contrôle juste).
pub fn v3_valid(addr56: &str) -> bool {
    if addr56.len() != 56 {
        return false;
    }
    let (mut acc, mut bits, mut raw) = (0u64, 0, Vec::with_capacity(35));
    for c in addr56.bytes() {
        let Some(v) = B32.iter().position(|&x| x == c) else { return false };
        acc = (acc << 5) | v as u64;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            raw.push((acc >> bits) as u8);
        }
    }
    raw[34] == 3 && raw[32..34] == checksum(&raw[..32])
}

fn context(text: &str, start: usize) -> String {
    let before: Vec<char> = text[..start].chars().rev().take(30).collect();
    let mut s: String = before.into_iter().rev().collect();
    s.extend(text[start..].chars().take(CONTEXT_MAX - s.chars().count()));
    s
}

fn re(cell: &'static OnceLock<Regex>, pat: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pat).unwrap())
}

fn strict_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    // classes ASCII explicites : sous (?i), [a-z] accepte aussi U+212A et U+017F
    re(&R, r"\b(?:[a-zA-Z0-9-]+\.)*([a-zA-Z2-7]{56}|[a-zA-Z2-7]{16})\.(?i:onion)\b")
}

fn normalize(text: &str) -> String {
    static ENT: OnceLock<Regex> = OnceLock::new();
    static BRK: OnceLock<Regex> = OnceLock::new();
    static SUF: OnceLock<Regex> = OnceLock::new();
    let s: String = text
        .chars()
        .filter(|c| !matches!(c, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}'))
        .collect();
    let s = re(&ENT, r"(?i)%2e|&#46;|&#x2e;|&period;").replace_all(&s, ".");
    let s = re(&BRK, r"(?i)\s*[\[\(\{<]\s*(?:\.|dot|point|punto|punkt)\s*[\]\)\}>]\s*").replace_all(&s, ".");
    re(&SUF, r"(?i)(?:\s*\.\s*|\s+(?:dot|point)\s+)onion\b").replace_all(&s, ".onion").into_owned()
}

/// `text[start..end]` est un jeton [A-Za-z0-9] entier (bornes non alphanumériques) et d'une seule casse.
fn standalone_token(text: &str, start: usize, end: usize) -> bool {
    let b = text.as_bytes();
    let tok = &b[start..end];
    (start == 0 || !b[start - 1].is_ascii_alphanumeric())
        && b.get(end).map_or(true, |c| !c.is_ascii_alphanumeric())
        && (!tok.iter().any(u8::is_ascii_uppercase) || !tok.iter().any(u8::is_ascii_lowercase))
}

struct Scan<'a> {
    seen: HashSet<String>,
    out: &'a mut Vec<OnionHit>,
}

impl Scan<'_> {
    fn push(&mut self, addr: String, form: &'static str, ctx_text: &str, start: usize) {
        let address = format!("{addr}.onion");
        if self.seen.insert(address.clone()) {
            let v3_valid = (addr.len() == 56).then(|| v3_valid(&addr));
            self.out.push(OnionHit { address, form, v3_valid, context: context(ctx_text, start) });
        }
    }

    fn strict(&mut self, text: &str, form: &'static str) {
        for c in strict_re().captures_iter(text) {
            let m = c.get(1).unwrap();
            self.push(m.as_str().to_ascii_lowercase(), form, text, m.start());
        }
    }

    /// Étapes 1 à 3. `forced` remplace la forme de chaque étape (Inverse, Base64).
    fn steps(&mut self, text: &str, forced: Option<&'static str>) {
        static CHUNK: OnceLock<Regex> = OnceLock::new();
        self.strict(text, forced.unwrap_or("En clair"));
        let norm = normalize(text);
        self.strict(&norm, forced.unwrap_or("Obfusque"));
        for m in re(&CHUNK, r"(?:[a-zA-Z2-7][\s\-_.]{0,2}){56,}").find_iter(&norm) {
            // caractères utiles et leur position d'octet dans le texte normalisé
            let chars: Vec<(usize, u8)> = m
                .as_str()
                .char_indices()
                .filter(|(_, c)| c.is_ascii_alphanumeric())
                .map(|(i, c)| (m.start() + i, c.to_ascii_lowercase() as u8))
                .collect();
            // la prose ordinaire produit des fenêtres fragmentées : on exige alors « onion » à proximité
            let tail_end = norm[m.end()..].char_indices().nth(64).map_or(norm.len(), |(i, _)| m.end() + i);
            let near_onion = norm[m.start()..tail_end].to_ascii_lowercase().contains("onion");
            for w in chars.windows(56) {
                if w[55].1 != b'd' {
                    continue;
                }
                let addr: String = w.iter().map(|&(_, c)| c as char).collect();
                if v3_valid(&addr) {
                    // « Obfusque » seulement si la fenêtre elle-même enjambe des séparateurs
                    let spread = w[55].0 - w[0].0 > 55;
                    if spread && !near_onion {
                        continue;
                    }
                    // sans séparateur : jeton isolé d'exactement 56 caractères, d'une seule casse
                    // (sinon tout texte base64 d'un disque finit par produire une fenêtre valide)
                    if !spread && !standalone_token(&norm, w[0].0, w[55].0 + 1) {
                        continue;
                    }
                    let form = forced.unwrap_or(if spread { "Obfusque" } else { "Sans suffixe" });
                    self.push(addr, form, &norm, w[0].0);
                }
            }
        }
    }
}

/// Adresses `.onion` du texte, dédoublonnées : une adresse n'est rapportée
/// que sous la première forme qui l'a trouvée.
pub fn find_onions(text: &str) -> Vec<OnionHit> {
    static B64: OnceLock<Regex> = OnceLock::new();
    let mut out = Vec::new();
    let mut scan = Scan { seen: HashSet::new(), out: &mut out };
    scan.steps(text, None);
    let rev: String = text.chars().rev().collect();
    scan.steps(&rev, Some("Inverse"));
    for m in re(&B64, r"[A-Za-z0-9+/]{60,}={0,2}").find_iter(text) {
        if let Ok(dec) = String::from_utf8(crate::views::b64_decode(m.as_str())) {
            scan.steps(&dec, Some("Base64"));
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

    fn forms(text: &str) -> Vec<(String, &'static str)> {
        find_onions(text).into_iter().map(|h| (h.address, h.form)).collect()
    }

    #[test]
    fn somme_controle() {
        let a = a();
        assert_eq!(a.len(), 56);
        assert!(v3_valid(&a));
        let altered = format!("{}{}", if a.starts_with('b') { 'c' } else { 'b' }, &a[1..]);
        assert!(!v3_valid(&altered));
        assert!(v3_valid("duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad"));
    }

    #[test]
    fn en_clair() {
        let a = a();
        let hits = find_onions(&format!("voir http://{a}.onion/x"));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].address, format!("{a}.onion"));
        assert_eq!(hits[0].form, "En clair");
        assert_eq!(hits[0].v3_valid, Some(true));
        assert!(hits[0].context.chars().count() <= 120);
    }

    #[test]
    fn obfusques() {
        let a = a();
        let chunked = a.as_bytes().chunks(8).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("-");
        let texts = [
            format!("{a}[.]onion"),
            format!("{a} (dot) onion"),
            format!("{a}%2Eonion"),
            format!("{a}&#46;onion"),
            format!("{}\u{200B}{}.onion", &a[..20], &a[20..]),
            format!("{} {} . onion", &a[..28], &a[28..]),
            format!("{chunked}.onion"),
        ];
        for t in &texts {
            assert_eq!(forms(t), vec![(format!("{a}.onion"), "Obfusque")], "texte : {t}");
        }
    }

    #[test]
    fn sans_suffixe() {
        let a = a();
        assert_eq!(forms(&format!("clé: {a} fin")), vec![(format!("{a}.onion"), "Sans suffixe")]);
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
    fn inverse() {
        let a = a();
        let rev: String = format!("{a}.onion").chars().rev().collect();
        assert_eq!(forms(&rev), vec![(format!("{a}.onion"), "Inverse")]);
    }

    #[test]
    fn base64() {
        let a = a();
        // base64("http://" + A + ".onion")
        let enc = "aHR0cDovL2E0ZHFvYnloYTRkcW9ieWhhNGRxb2J5aGE0ZHFvYnloYTRkcW9ieWhhNGRxb2J5aGE0ZHdjNmFkLm9uaW9u";
        assert_eq!(forms(&format!("data={enc}")), vec![(format!("{a}.onion"), "Base64")]);
    }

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
    fn v2_en_clair() {
        let hits = find_onions("expyuzz4wqqyqhjn.onion");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].address, "expyuzz4wqqyqhjn.onion");
        assert_eq!(hits[0].form, "En clair");
        assert_eq!(hits[0].v3_valid, None);
    }

    #[test]
    fn pas_de_faux_positif_base32() {
        const ALPH: &[u8] = b"abcdefghijklmnopqrstuvwxyz234567";
        let mut x: u64 = 42;
        for _ in 0..200 {
            let s: String = (0..56)
                .map(|_| {
                    x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ALPH[((x >> 33) % 32) as usize] as char
                })
                .collect();
            assert!(find_onions(&s).is_empty(), "{s}");
            let prose = format!("Le carnet saisi porte la mention {s} sur la page trois, sans autre indication.");
            assert!(find_onions(&prose).is_empty(), "{prose}");
        }
        let para = "Le mardi matin, les enquêteurs se sont rendus au domicile de l'intéressé \
            afin de procéder à la saisie du matériel informatique. Sur place, ils ont trouvé \
            un ordinateur portable, deux clés USB et un téléphone mobile posés sur le bureau. \
            Le propriétaire a expliqué qu'il utilisait ces appareils pour son travail de \
            comptable et pour consulter ses courriels personnels le soir. Les scellés ont été \
            placés en présence d'un témoin puis transportés au service pour analyse. ";
        let text = para.repeat(5);
        assert!(text.len() >= 2000);
        assert!(find_onions(&text).is_empty());
    }
}
