//! Extractions téléphone : UFED (.zip, racine Dump/), GrayKey (.zip, racine /), UFDR
//! (fichiers rangés par type, correspondance dans report.xml).
use navforensics_engine as nf;
use nf::deepscan::VolumeFs;
use std::io::Write;
use std::path::Path;

fn zip_of(path: &Path, files: &[(&str, &[u8])]) {
    let mut w = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (n, d) in files {
        w.start_file(*n, o).unwrap();
        w.write_all(d).unwrap();
    }
    w.finish().unwrap();
}

fn names(fs: &mut dyn VolumeFs, dir: &str) -> Vec<String> {
    let mut v: Vec<String> = fs.list(dir).into_iter().map(|e| if e.is_dir { format!("{}/", e.name) } else { e.name }).collect();
    v.sort();
    v
}

#[test]
fn ufed_racine_dump() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("EXTRACTION_FFS.zip");
    zip_of(&p, &[("Dump/data/user/95/com.android.chrome/app_chrome/Default/History", b"h95"), ("Dump/system/build.prop", b"x"), ("extra/Secrets/secrets.json", b"k")]);
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    assert_eq!(names(fs.as_mut(), ""), ["data/", "system/"]);
    assert_eq!(names(fs.as_mut(), "data/user"), ["95/"]);
    assert_eq!(fs.read("data/user/95/com.android.chrome/app_chrome/Default/History", 100), Some(b"h95".to_vec()));
    assert_eq!(fs.read("data/user/95/com.android.chrome/app_chrome/Default/History", 2), None, "plus grand que cap");
    assert_eq!(fs.read_range("system/build.prop", 0, 10), Some(b"x".to_vec()));
}

#[test]
fn graykey_racine_slash() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("x-fs-full.zip");
    zip_of(&p, &[("/private/var/mobile/Library/Safari/History.db", b"s"), ("/System/Library/x", b"y")]);
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    assert_eq!(names(fs.as_mut(), ""), ["System/", "private/"]);
    assert_eq!(fs.read("private/var/mobile/Library/Safari/History.db", 10), Some(b"s".to_vec()));
}

#[test]
fn ufdr_chemins_d_origine_depuis_report_xml() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("S.ufdr");
    let xml = r#"<?xml version="1.0" encoding="utf-8"?>
<project>
    <file fs="EXTRACTION_FFS.zip" path="/data/data/com.android.chrome/app_chrome/Default/History" name="History" size="3">
      <metadata section="File">
        <item name="Local Path" systemtype="System.String"><![CDATA[files\Database\History]]></item>
      </metadata>
    </file>
    <file fs="EXTRACTION_FFS.zip" path="/data/user/95/com.android.chrome/app_chrome/Default/History" name="History" size="3">
      <metadata section="File">
        <item name="Local Path" systemtype="System.String"><![CDATA[files\Database\History_12]]></item>
      </metadata>
    </file>
    <file fs="EXTRACTION_FFS.zip" path="/data/media/0/Download/a &amp; b.txt" name="a &amp; b.txt" size="1">
      <metadata section="File">
        <item name="Local Path" systemtype="System.String"><![CDATA[files\Text\a & b.txt]]></item>
      </metadata>
    </file>
</project>"#;
    zip_of(&p, &[("report.xml", xml.as_bytes()), ("files/Database/History", b"h0"), ("files/Database/History_12", b"h95"), ("files/Text/a & b.txt", b"t")]);
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    assert_eq!(names(fs.as_mut(), "data/user"), ["95/"]);
    assert_eq!(fs.read("data/data/com.android.chrome/app_chrome/Default/History", 10), Some(b"h0".to_vec()));
    assert_eq!(fs.read("data/user/95/com.android.chrome/app_chrome/Default/History", 10), Some(b"h95".to_vec()));
    assert_eq!(fs.read("data/media/0/Download/a & b.txt", 10), Some(b"t".to_vec()));
}

#[test]
fn zip_quelconque_refuse() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("docs.zip");
    zip_of(&p, &[("rapport.docx", b"x")]);
    assert!(nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).is_err());
}

const META: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>MCMMetadataIdentifier</key><string>com.google.chrome.ios</string></dict></plist>"#;

#[test]
fn extraction_navigateurs_android_et_ios() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("ffs.zip");
    zip_of(&p, &[
        ("Dump/data/data/com.android.chrome/app_chrome/Default/History", b"h0"),
        ("Dump/data/data/com.android.chrome/app_chrome/Default/History-wal", b"w"),
        ("Dump/data/user/0/com.android.chrome/app_chrome/Default/History", b"h0-doublon"),
        ("Dump/data/user/95/com.android.chrome/app_chrome/Default/History", b"h95"),
        ("Dump/data/user/95/com.android.chrome/app_chrome/Default/Local Storage/leveldb/000003.log", b"ls"),
        ("Dump/data/data/org.mozilla.firefox/files/places.sqlite", b"fenix"),
        ("Dump/data/data/org.torproject.torbrowser/files/mozilla/x.default/places.sqlite", b"tor"),
    ]);
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    let out = d.path().join("out");
    let files = nf::mobile::extract_mobile(fs.as_mut(), &out, &|_| {});
    let read = |rel: &str| std::fs::read(out.join(rel)).ok();
    assert_eq!(read("android/com.android.chrome/History"), Some(b"h0".to_vec()), "utilisateur 0, data/data d'abord");
    assert_eq!(read("android/com.android.chrome/History-wal"), Some(b"w".to_vec()));
    assert_eq!(read("android/user95/com.android.chrome/History"), Some(b"h95".to_vec()), "Dossier sécurisé");
    assert_eq!(read("android/user95/com.android.chrome/Local Storage/leveldb/000003.log"), Some(b"ls".to_vec()));
    assert_eq!(read("android/org.mozilla.firefox/places.sqlite"), Some(b"fenix".to_vec()));
    assert_eq!(read("android/org.torproject.torbrowser/x.default/places.sqlite"), Some(b"tor".to_vec()));
    assert!(!files.iter().any(|f| f.to_string_lossy().ends_with("-wal")), "les journaux suivent leur base sans être chargés seuls");
    assert_eq!(files.len(), 4);

    let p = d.path().join("gk.zip");
    let app = "/private/var/mobile/Containers/Data/Application/1111-AAAA";
    let meta_path = format!("{app}/.com.apple.mobile_container_manager.metadata.plist");
    let hist_path = format!("{app}/Library/Application Support/Google/Chrome/Default/History");
    zip_of(&p, &[
        ("/private/var/mobile/Library/Safari/History.db", b"safari"),
        ("/private/var/mobile/Library/Safari/BrowserState.db", b"tabs"),
        (meta_path.as_str(), META.as_bytes()),
        (hist_path.as_str(), b"chrome-ios"),
    ]);
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    let out = d.path().join("out2");
    let files = nf::mobile::extract_mobile(fs.as_mut(), &out, &|_| {});
    let read = |rel: &str| std::fs::read(out.join(rel)).ok();
    assert_eq!(read("ios/Safari/History.db"), Some(b"safari".to_vec()));
    assert_eq!(read("ios/Safari/BrowserState.db"), Some(b"tabs".to_vec()));
    assert_eq!(read("ios/com.google.chrome.ios/History"), Some(b"chrome-ios".to_vec()));
    assert_eq!(files.len(), 3);
}

#[test]
fn entree_compressee_deflate() {
    let d = tempfile::tempdir().unwrap();
    let p = d.path().join("c.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&p).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let data = b"SQLite format 3\0".repeat(1000);
    w.start_file("Dump/data/data/x/History", o).unwrap();
    w.write_all(&data).unwrap();
    w.finish().unwrap();
    let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
    assert_eq!(fs.read("data/data/x/History", 1 << 20), Some(data.clone()));
    assert_eq!(fs.read_range("data/data/x/History", 16, 4), Some(b"SQLi".to_vec()));
}

/// Archive minimale (stockée) dont chaque entrée porte une date DOS et, au choix, le champ
/// étendu « UT » (0x5455, date de modification Unix en UTC) du répertoire central.
fn zip_date(path: &Path, files: &[(&str, &[u8], Option<u32>)]) {
    let (mut z, mut cd) = (Vec::new(), Vec::new());
    for (n, d, ut) in files {
        let crc = { let mut c = flate2::Crc::new(); c.update(d); c.sum() };
        let off = z.len() as u32;
        // version, drapeaux, méthode, heure DOS 12:34:56, date DOS 2021-03-04
        let mut h: Vec<u8> = [20u16, 0, 0, (12 << 11) | (34 << 5) | 28, (41 << 9) | (3 << 5) | 4].iter().flat_map(|v| v.to_le_bytes()).collect();
        for v in [crc, d.len() as u32, d.len() as u32] { h.extend(v.to_le_bytes()); }
        h.extend((n.len() as u16).to_le_bytes());
        z.extend(b"PK\x03\x04"); z.extend(&h); z.extend([0, 0]); z.extend(n.as_bytes()); z.extend(*d);
        let x: Vec<u8> = ut.map(|t| [&[0x55u8, 0x54, 5, 0, 1][..], &t.to_le_bytes()[..]].concat()).unwrap_or_default();
        cd.extend(b"PK\x01\x02"); cd.extend([20, 0]); cd.extend(&h); cd.extend((x.len() as u16).to_le_bytes());
        cd.extend([0; 10]); cd.extend(off.to_le_bytes()); cd.extend(n.as_bytes()); cd.extend(x);
    }
    let (off, n) = (z.len() as u32, files.len() as u16);
    let len = cd.len() as u32;
    z.extend(cd); z.extend(b"PK\x05\x06\0\0\0\0"); z.extend(n.to_le_bytes()); z.extend(n.to_le_bytes());
    z.extend(len.to_le_bytes()); z.extend(off.to_le_bytes()); z.extend([0, 0]);
    std::fs::write(path, z).unwrap();
}

/// « Dernière modif. » affichée = date du fichier dans le téléphone, jamais celle de l'extraction.
#[test]
fn date_de_modification_d_origine() {
    let d = tempfile::tempdir().unwrap();
    let chrome = "data/data/com.android.chrome/app_chrome/Default";
    let extract = |p: &Path, out: &str| {
        let out = d.path().join(out);
        let mut fs = nf::mobile::open_zip(p.to_str().unwrap(), &|_| {}).unwrap();
        nf::mobile::extract_mobile(fs.as_mut(), &out, &|_| {});
        out.join("android/com.android.chrome")
    };
    let p = d.path().join("ffs.zip");
    zip_date(&p, &[(&format!("Dump/{chrome}/History"), b"h", Some(1_600_000_000)), (&format!("Dump/{chrome}/Cookies"), b"c", None)]);
    let o = extract(&p, "o1");
    assert_eq!(nf::p2p::mtime_ms(&o.join("History")), Some(1_600_000_000_000), "champ UT (UTC)");
    use chrono::TimeZone;
    let dos = chrono::Local.with_ymd_and_hms(2021, 3, 4, 12, 34, 56).unwrap().timestamp_millis();
    assert_eq!(nf::p2p::mtime_ms(&o.join("Cookies")), Some(dos), "date DOS, heure locale");

    // UFDR : la date de l'entrée zip est celle du rapport ; seule ModifyTime de report.xml compte.
    let p = d.path().join("S.ufdr");
    let file = |n: &str, t: &str| format!("<file fs=\"x\" path=\"/{chrome}/{n}\" size=\"1\">\n<accessInfo>\n<timestamp name=\"CreationTime\">2019-01-01T00:00:00.000+00:00</timestamp>\n{t}</accessInfo>\n<item name=\"Local Path\"><![CDATA[files\\Database\\{n}]]></item>\n</file>\n");
    let xml = file("History", "<timestamp name=\"ModifyTime\" format=\"TimeZone\">2020-09-13T14:26:40.000+02:00</timestamp>\n") + &file("Cookies", "");
    zip_date(&p, &[("report.xml", xml.as_bytes(), None), ("files/Database/History", b"h", Some(1_700_000_000)), ("files/Database/Cookies", b"c", Some(1_700_000_000))]);
    let o = extract(&p, "o2");
    assert_eq!(nf::p2p::mtime_ms(&o.join("History")), Some(1_600_000_000_000));
    assert!(o.join("Cookies").exists());
    assert_eq!(nf::p2p::mtime_ms(&o.join("Cookies")), None, "date inconnue : rien plutôt que la date d'extraction");
}
