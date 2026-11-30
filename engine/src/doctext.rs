//! Extraction de texte des fichiers d'une image disque (zip/OOXML/ODF, PDF, UTF-16)
//! pour que le détecteur .onion les parcoure. Entrée non fiable : jamais de panique.

use std::io::Read;

const CAP: u64 = 32 << 20;
const MAX_MEMBRES: usize = 2000;
/// Budget cumulé de texte produit par fichier (les plafonds par membre ne bornent pas la somme).
const TOTAL_MAX_BYTES: u64 = 128 << 20;

/// Textes `(sous-partie, texte)` ; sous-partie vide = le fichier lui-même.
pub fn texts(name: &str, data: &[u8]) -> Vec<(String, String)> {
    texts_capped(name, data, CAP)
}

fn texts_capped(name: &str, data: &[u8], cap: u64) -> Vec<(String, String)> {
    texts_budget(name, data, cap, TOTAL_MAX_BYTES)
}

/// Invariant : la somme des longueurs des textes renvoyés est <= `total`.
fn texts_budget(_name: &str, data: &[u8], cap: u64, total: u64) -> Vec<(String, String)> {
    if data.starts_with(b"PK\x03\x04") {
        zip_texts(data, cap, total)
    } else if data.starts_with(b"%PDF") {
        pdf_texts(data, cap, total)
    } else {
        let mut out = Vec::new();
        push(&mut out, &mut { total }, String::new(), autres(data));
        out
    }
}

/// Ajoute les textes d'une unité s'ils tiennent tous dans le budget restant ; sinon rien.
fn push(out: &mut Vec<(String, String)>, rem: &mut u64, sub: String, ts: Vec<String>) -> bool {
    let n: u64 = ts.iter().map(|t| t.len() as u64).sum();
    if n > *rem {
        return false;
    }
    *rem -= n;
    out.extend(ts.into_iter().map(|t| (sub.clone(), t)));
    true
}

fn autres(data: &[u8]) -> Vec<String> {
    let mut v = vec![String::from_utf8_lossy(data).into_owned()];
    let head = &data[..data.len().min(4096)];
    if !head.is_empty() && head.iter().filter(|&&b| b == 0).count() * 5 >= head.len() {
        let u: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        v.push(String::from_utf16_lossy(&u));
    }
    v
}

fn zip_texts(data: &[u8], cap: u64, total: u64) -> Vec<(String, String)> {
    let (mut out, mut rem) = (Vec::new(), total);
    let Ok(mut ar) = zip::ZipArchive::new(std::io::Cursor::new(data)) else {
        // zip illisible (tronqué...) : on scanne quand même les octets bruts
        push(&mut out, &mut rem, String::new(), autres(data));
        return out;
    };
    for i in 0..ar.len().min(MAX_MEMBRES) {
        let Ok(f) = ar.by_index(i) else { continue };
        // la taille déclarée peut mentir : on borne aussi la lecture réelle
        let lim = cap.min(rem);
        if rem == 0 {
            break;
        }
        if f.is_dir() || f.size() > lim {
            continue;
        }
        let nom = f.name().to_string();
        let mut buf = Vec::new();
        if f.take(lim + 1).read_to_end(&mut buf).is_err() || buf.len() as u64 > lim {
            continue;
        }
        let ext = nom.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
        if matches!(ext.as_str(), "xml" | "rels" | "html" | "htm" | "txt") {
            let brut = String::from_utf8_lossy(&buf).into_owned();
            // sans balise (runs Word collés) puis avec espace (mots séparés)
            let (collé, espacé) = (strip(&brut, ""), strip(&brut, " "));
            push(&mut out, &mut rem, nom, vec![brut, collé, espacé]);
        } else {
            push(&mut out, &mut rem, nom, autres(&buf));
        }
    }
    out
}

fn strip(s: &str, by: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    RE.get_or_init(|| regex::Regex::new(r"<[^>]*>").unwrap()).replace_all(s, by).into_owned()
}

fn pdf_texts(data: &[u8], cap: u64, total: u64) -> Vec<(String, String)> {
    let latin1 = |b: &[u8]| b.iter().map(|&c| c as char).collect::<String>();
    let (mut out, mut rem) = (Vec::new(), total);
    if !push(&mut out, &mut rem, String::new(), vec![latin1(data)]) {
        return out;
    }
    let find = |from: usize, pat: &[u8]| data[from..].windows(pat.len()).position(|w| w == pat).map(|p| p + from);
    let mut pos = 0;
    while let Some(s) = find(pos, b"stream") {
        let mut start = s + 6;
        if data[start..].starts_with(b"\r\n") {
            start += 2;
        } else if data[start..].starts_with(b"\n") {
            start += 1;
        } else {
            pos = start;
            continue;
        }
        let Some(end) = find(start, b"endstream") else { break };
        pos = end + 9;
        let lim = cap.min(rem);
        if rem == 0 {
            break;
        }
        let mut buf = Vec::new();
        if flate2::read::ZlibDecoder::new(&data[start..end]).take(lim + 1).read_to_end(&mut buf).is_ok()
            && buf.len() as u64 <= lim
        {
            push(&mut out, &mut rem, format!("flux@{start}"), vec![latin1(&buf)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onion::{find_onions, v3_from_pubkey};
    use std::io::{Cursor, Write};

    fn a() -> String {
        v3_from_pubkey(&[7u8; 32])
    }
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (n, d) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    fn found(t: &[(String, String)]) -> bool {
        let want = format!("{}.onion", a());
        t.iter().any(|(_, s)| find_onions(s).iter().any(|h| format!("{}.onion", h.address.trim_end_matches(".onion")) == want))
    }

    #[test]
    fn docx_adresse_coupee_entre_runs() {
        let a = a();
        let xml = format!("<w:t>{}</w:t><w:t>{}.onion</w:t>", &a[..30], &a[30..]);
        assert!(found(&texts("x.docx", &zip_of(&[("word/document.xml", xml.as_bytes())]))));
    }
    #[test]
    fn rels_lien_hypertexte() {
        let xml = format!("<Relationship Target=\"http://{}.onion/\"/>", a());
        assert!(found(&texts("x.docx", &zip_of(&[("word/_rels/document.xml.rels", xml.as_bytes())]))));
    }
    #[test]
    fn pdf_flux_compresse() {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(format!("({}.onion) Tj", a()).as_bytes()).unwrap();
        let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".to_vec();
        pdf.extend(e.finish().unwrap());
        pdf.extend(b"\nendstream\nendobj\n%%EOF");
        assert!(found(&texts("x.pdf", &pdf)));
    }
    #[test]
    fn utf16le() {
        let d: Vec<u8> = format!("x {}.onion", a()).encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert!(found(&texts("x.txt", &d)));
    }
    #[test]
    fn zip_corrompu_sans_panique() {
        let z = zip_of(&[("word/document.xml", b"<w:t>abc</w:t>")]);
        let _ = texts("x.docx", &z[..z.len() / 2]);
    }
    #[test]
    fn budget_total_plafonne() {
        let m = [b'x'; 100];
        let names: Vec<String> = (0..10).map(|i| format!("{i}.bin")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &m[..])).collect();
        // invariant : somme des longueurs des textes renvoyés <= budget total (ici 2 membres de 100)
        let r = texts_budget("x.zip", &zip_of(&files), 1000, 250);
        let somme: usize = r.iter().map(|(_, t)| t.len()).sum();
        assert!(somme <= 250 && somme >= 200, "somme = {somme}");
    }
    #[test]
    fn texte_commencant_par_pk_scanne() {
        let d = format!("PK notes http://{}.onion", a());
        assert!(found(&texts("x.txt", d.as_bytes())));
    }
    #[test]
    fn membre_au_dela_du_plafond_ignore() {
        let z = zip_of(&[("a.txt", &[b'x'; 32])]);
        assert!(texts_capped("x.zip", &z, 16).is_empty());
        assert!(!texts("x.zip", &z).is_empty());
    }
}
