//! Normalisation des chaînes pour la recherche : casse, accents, encodage
//! d'URL, caractères invisibles et homoglyphes (cyrillique et grec ressemblant
//! au latin, souvent utilisés pour imiter un nom de domaine).

/// Forme de comparaison d'une chaîne.
pub fn fold(s: &str) -> String {
    let decoded = percent_decode(s);
    let mut out = String::with_capacity(decoded.len());
    for ch in decoded.chars() {
        // caractères invisibles de largeur nulle et soft hyphen
        if matches!(ch, '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{FEFF}' | '\u{00AD}') {
            continue;
        }
        for lc in ch.to_lowercase() {
            push_folded(lc, &mut out);
        }
    }
    out
}

fn push_folded(c: char, out: &mut String) {
    let mapped: &str = match c {
        'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => "a",
        'ç' => "c",
        'è' | 'é' | 'ê' | 'ë' => "e",
        'ì' | 'í' | 'î' | 'ï' => "i",
        'ñ' => "n",
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' => "o",
        'ù' | 'ú' | 'û' | 'ü' => "u",
        'ý' | 'ÿ' => "y",
        'œ' => "oe",
        'æ' => "ae",
        'ß' => "ss",
        // cyrillique ressemblant au latin
        'а' => "a",
        'е' => "e",
        'о' => "o",
        'р' => "p",
        'с' => "c",
        'х' => "x",
        'у' => "y",
        'і' => "i",
        'ј' => "j",
        'ѕ' => "s",
        // grec ressemblant au latin
        'α' => "a",
        'ε' => "e",
        'ι' => "i",
        'ο' => "o",
        'ρ' => "p",
        'τ' => "t",
        'υ' => "u",
        'ν' => "v",
        'κ' => "k",
        _ => {
            out.push(c);
            return;
        }
    };
    out.push_str(mapped);
}

/// Décodage des %XX (et « + » comme espace), sans erreur sur les séquences invalides.
pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let h = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|x| u8::from_str_radix(x, 16).ok());
            if let Some(v) = h {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Vrai si `haystack` contient `needle` après normalisation des deux.
pub fn contains_folded(haystack: &str, needle_folded: &str) -> bool {
    if needle_folded.is_empty() {
        return false;
    }
    fold(haystack).contains(needle_folded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_et_casse() {
        assert_eq!(fold("Élève ÇA"), "eleve ca");
        assert!(contains_folded("Rue de l'Église", &fold("eglise")));
    }

    #[test]
    fn url_et_invisibles() {
        assert_eq!(fold("cr%C3%A8me+br%C3%BBl%C3%A9e"), "creme brulee");
        assert_eq!(fold("pa\u{200B}ypal"), "paypal");
    }

    #[test]
    fn homoglyphes() {
        // « а » cyrillique dans un faux « paypal »
        assert_eq!(fold("pаypal"), "paypal");
        assert_eq!(fold("ехаmple"), "example");
    }

    #[test]
    fn decode_invalide_sans_panique() {
        assert_eq!(percent_decode("%zz%4"), "%zz%4");
    }
}
