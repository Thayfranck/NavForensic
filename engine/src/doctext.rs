//! Texte cherchable des documents : zip (docx, xlsx, pptx, odt, epub…), PDF
//! (flux zlib décompressés), texte UTF-8 et UTF-16LE. Ne panique jamais sur un
//! fichier corrompu ; tout est plafonné.

use std::io::Read;

const MAX_MEMBER: u64 = 32 * 1024 * 1024;
const MAX_MEMBERS: usize = 2000;
/// Budget cumulé de texte produit par fichier (les plafonds par membre ne bornent pas la somme).
const TOTAL_MAX_BYTES: u64 = 128 << 20;

/// (sous-partie, texte) ; sous-partie vide = le fichier lui-même.
pub fn texts(name: &str, data: &[u8]) -> Vec<(String, String)> {
    texts_capped(name, data, MAX_MEMBER)
}

fn plain(data: &[u8]) -> Vec<String> {
    let mut v = vec![String::from_utf8_lossy(data).into_owned()];
    let head = &data[..data.len().min(4096)];
    if !head.is_empty() && head.iter().filter(|&&b| b == 0).count() * 5 >= head.len() {
        let u: Vec<u16> = data.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        v.push(String::from_utf16_lossy(&u));
    }
    v
}

/// Brut, balises supprimées (texte coupé entre deux runs Word recollé),
/// balises remplacées par un espace.
fn markup(s: &str) -> Vec<String> {
    static TAG: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let tag = TAG.get_or_init(|| regex::Regex::new(r"<[^>]*>").unwrap());
    vec![s.to_string(), tag.replace_all(s, "").into_owned(), tag.replace_all(s, " ").into_owned()]
}

fn pdf(data: &[u8], cap: u64) -> Vec<String> {
    let mut v = vec![data.iter().map(|&b| b as char).collect::<String>()];
    let mut i = 0;
    while let Some(p) = find(&data[i..], b"stream") {
        let mut s = i + p + 6;
        if data.get(s) == Some(&b'\r') {
            s += 1;
        }
        if data.get(s) == Some(&b'\n') {
            s += 1;
        }
        let Some(e) = find(&data[s..], b"endstream") else { break };
        let mut out = Vec::new();
        if flate2::read::ZlibDecoder::new(&data[s..s + e]).take(cap).read_to_end(&mut out).is_ok() {
            v.push(out.iter().map(|&b| b as char).collect());
        }
        i = s + e + 9;
    }
    v
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

pub(crate) fn texts_capped(name: &str, data: &[u8], cap: u64) -> Vec<(String, String)> {
    texts_budget(name, data, cap, TOTAL_MAX_BYTES)
}

/// Ajoute les textes d'une unité s'ils tiennent tous dans le budget restant.
fn push(out: &mut Vec<(String, String)>, rem: &mut u64, sub: &str, ts: Vec<String>) {
    let n: u64 = ts.iter().map(|t| t.len() as u64).sum();
    if n <= *rem {
        *rem -= n;
        out.extend(ts.into_iter().map(|t| (sub.to_string(), t)));
    }
}

/// Invariant : la somme des longueurs des textes renvoyés est <= `total`.
fn texts_budget(name: &str, data: &[u8], cap: u64, total: u64) -> Vec<(String, String)> {
    let (mut out, mut rem) = (Vec::new(), total);
    if data.starts_with(b"PK\x03\x04") {
        let Ok(mut z) = zip::ZipArchive::new(std::io::Cursor::new(data)) else {
            push(&mut out, &mut rem, "", plain(data));
            return out;
        };
        for i in 0..z.len().min(MAX_MEMBERS) {
            let lim = cap.min(rem);
            if lim == 0 {
                break;
            }
            let Ok(mut f) = z.by_index(i) else { continue };
            if f.is_dir() || f.size() > lim {
                continue;
            }
            let member = f.name().to_string();
            let mut buf = Vec::new();
            if f.by_ref().take(lim).read_to_end(&mut buf).is_err() {
                continue;
            }
            let low = member.to_ascii_lowercase();
            let parts = if [".xml", ".rels", ".html", ".htm", ".txt"].iter().any(|e| low.ends_with(e)) {
                markup(&String::from_utf8_lossy(&buf))
            } else if buf.starts_with(b"%PDF") {
                pdf(&buf, cap)
            } else {
                plain(&buf)
            };
            push(&mut out, &mut rem, &member, parts);
        }
    } else if data.starts_with(b"%PDF") {
        // Le PDF brut d'abord, puis chaque flux décompressé tant que le budget le permet.
        for t in pdf(data, cap.min(rem)) {
            push(&mut out, &mut rem, "", vec![t]);
        }
    } else {
        let low = name.to_ascii_lowercase();
        let parts = if low.ends_with(".html") || low.ends_with(".htm") || low.ends_with(".xml") {
            markup(&String::from_utf8_lossy(data))
        } else {
            plain(data)
        };
        push(&mut out, &mut rem, "", parts);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onion::{find_onions, v3_from_pubkey};
    use std::io::Write;

    fn a() -> String {
        v3_from_pubkey(&[7u8; 32])
    }
    fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (n, d) in files {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(d).unwrap();
        }
        w.finish().unwrap().into_inner()
    }
    fn found(t: &[(String, String)]) -> bool {
        let want = format!("{}.onion", a());
        t.iter().any(|(_, s)| find_onions(s).iter().any(|h| h.address == want))
    }

    #[test]
    fn docx_adresse_coupee_entre_runs() {
        let a = a();
        let xml = format!("<w:p><w:r><w:t>{}</w:t></w:r><w:r><w:t>{}.onion</w:t></w:r></w:p>", &a[..30], &a[30..]);
        assert!(found(&texts("x.docx", &zip_of(&[("word/document.xml", xml.as_bytes())]))));
    }

    #[test]
    fn rels_lien_hypertexte() {
        let rels = format!(r#"<Relationship Target="http://{}.onion/" TargetMode="External"/>"#, a());
        assert!(found(&texts("x.docx", &zip_of(&[("word/_rels/document.xml.rels", rels.as_bytes())]))));
    }

    #[test]
    fn pdf_flux_compresse() {
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(format!("BT ({}.onion) Tj ET", a()).as_bytes()).unwrap();
        let mut pdf = b"%PDF-1.4\n1 0 obj <</Filter /FlateDecode>> stream\n".to_vec();
        pdf.extend(z.finish().unwrap());
        pdf.extend(b"\nendstream endobj\n%%EOF");
        assert!(found(&texts("x.pdf", &pdf)));
    }

    #[test]
    fn utf16le() {
        let s: Vec<u8> = format!("x {}.onion", a()).encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert!(found(&texts("x.txt", &s)));
    }

    #[test]
    fn texte_commencant_par_pk_scanne() {
        let d = format!("PK notes http://{}.onion", a());
        assert!(found(&texts("x.txt", d.as_bytes())));
    }

    #[test]
    fn budget_total_plafonne() {
        let m = [b'x'; 100];
        let names: Vec<String> = (0..10).map(|i| format!("{i}.bin")).collect();
        let files: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &m[..])).collect();
        let r = texts_budget("x.zip", &zip_of(&files), 1000, 250);
        let somme: usize = r.iter().map(|(_, t)| t.len()).sum();
        assert!(somme <= 250 && somme >= 200, "somme = {somme}");
    }

    #[test]
    fn zip_corrompu_sans_panique() {
        let z = zip_of(&[("word/document.xml", b"<w:t>bonjour</w:t>")]);
        let _ = texts("x.docx", &z[..z.len() / 2]);
    }

    #[test]
    fn membre_au_dela_du_plafond_ignore() {
        let z = zip_of(&[("gros.txt", &[b'a'; 32]), ("petit.txt", b"ok")]);
        let t = texts_capped("x.zip", &z, 16);
        assert!(t.iter().all(|(m, _)| m != "gros.txt"));
        assert!(t.iter().any(|(m, _)| m == "petit.txt"));
    }
}
