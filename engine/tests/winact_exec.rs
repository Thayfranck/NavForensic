//! Preuves d'exécution Windows : LNK, Jump Lists, Prefetch, Amcache.
//! Fichiers synthétiques construits d'après les spécifications (MS-SHLLINK, SCCA, regf).

use navforensics_engine as nf;
use std::path::Path;

fn cat<'a>(a: &'a nf::Artifact, name: &str) -> &'a nf::Category {
    a.categories.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("categorie {name} absente ; notes {:?}", a.notes))
}
fn s(r: &nf::Row, c: &str) -> String {
    r.get(c).map(|c| c.as_search()).unwrap_or_default()
}
fn put(d: &mut Vec<u8>, at: usize, b: &[u8]) {
    if d.len() < at + b.len() {
        d.resize(at + b.len(), 0);
    }
    d[at..at + b.len()].copy_from_slice(b);
}

const FT_2026: u64 = 134_100_000_000_000_000; // FILETIME ≈ 2025-12

/// Raccourci : LinkInfo (volume fixe + chemin local), arguments Unicode, TrackerDataBlock.
fn lnk(target: &str, args: &str, machine: &str) -> Vec<u8> {
    let mut d = vec![0u8; 0x4C];
    put(&mut d, 0, &[0x4C, 0, 0, 0, 0x01, 0x14, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
    put(&mut d, 0x14, &(0x02u32 | 0x20 | 0x80).to_le_bytes()); // LinkInfo, Arguments, Unicode
    put(&mut d, 0x1C, &FT_2026.to_le_bytes());
    put(&mut d, 0x24, &(FT_2026 + 10_000_000).to_le_bytes());
    put(&mut d, 0x2C, &(FT_2026 + 20_000_000).to_le_bytes());
    put(&mut d, 0x34, &4096u32.to_le_bytes());
    // LinkInfo : en-tête 0x1C, VolumeID à 0x1C, chemin local après.
    let vol = [16u32.to_le_bytes(), 3u32.to_le_bytes(), 0xCAFE_F00Du32.to_le_bytes(), 16u32.to_le_bytes()].concat();
    let mut vol = vol;
    vol.extend(b"DATA\0");
    let base_off = 0x1C + vol.len();
    let mut li = vec![0u8; 0x1C];
    li.extend(&vol);
    li.extend(target.as_bytes());
    li.push(0);
    let suffix_off = li.len();
    li.push(0);
    put(&mut li, 4, &0x1Cu32.to_le_bytes());
    put(&mut li, 8, &1u32.to_le_bytes());
    put(&mut li, 12, &0x1Cu32.to_le_bytes());
    put(&mut li, 16, &(base_off as u32).to_le_bytes());
    put(&mut li, 24, &(suffix_off as u32).to_le_bytes());
    let n = li.len() as u32;
    put(&mut li, 0, &n.to_le_bytes());
    d.extend(li);
    let w: Vec<u16> = args.encode_utf16().collect();
    d.extend((w.len() as u16).to_le_bytes());
    d.extend(w.iter().flat_map(|u| u.to_le_bytes()));
    // TrackerDataBlock (0x60) : machine NetBIOS à +16, droid ObjectID dont MAC à +58.
    let mut t = vec![0u8; 0x60];
    put(&mut t, 0, &0x60u32.to_le_bytes());
    put(&mut t, 4, &0xA000_0003u32.to_le_bytes());
    put(&mut t, 16, machine.as_bytes());
    put(&mut t, 58, &[0x00, 0x1A, 0x2B, 0x3C, 0x4D, 0x5E]);
    d.extend(t);
    d.extend([0u8; 4]); // bloc terminal
    d
}

#[test]
fn raccourcis_recent() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Users/alice/AppData/Roaming/Microsoft/Windows/Recent");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("plan.lnk"), lnk(r"C:\Users\alice\Documents\plan.docx", "/safe", "PC-ALICE")).unwrap();
    std::fs::write(dir.join("casse.lnk"), b"pas un raccourci").unwrap();

    assert_eq!(nf::detect(&dir), Some("win_lnk_dir"));
    assert!(nf::scan_folder(&tmp.path().to_string_lossy()).iter().any(|p| Path::new(p) == dir));
    let a = nf::load_artifact(dir.to_str().unwrap(), None).unwrap();
    let rows = &cat(&a, nf::winact::CAT_LNK).rows;
    assert_eq!(rows.len(), 1, "le fichier invalide est ignore");
    let r = &rows[0];
    assert_eq!(s(r, "Cible"), r"C:\Users\alice\Documents\plan.docx");
    assert_eq!(s(r, "Arguments"), "/safe");
    assert_eq!(s(r, "Taille cible"), "4096");
    assert_eq!(s(r, "Volume"), "fixe, n° CAFEF00D, « DATA »");
    assert_eq!(s(r, "Machine"), "PC-ALICE");
    assert_eq!(s(r, "Adresse MAC"), "00:1A:2B:3C:4D:5E");
    assert_eq!(s(r, "Utilisateur"), "alice");
    assert_eq!(s(r, "Raccourci"), "plan.lnk");
    assert_eq!(s(r, "SHA-256 du raccourci").len(), 64);
    assert!(r.get("Cible creee le").and_then(|c| c.time_ms()).is_some());
}

#[test]
fn jump_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let rec = tmp.path().join("Users/bob/AppData/Roaming/Microsoft/Windows/Recent");
    let auto = rec.join("AutomaticDestinations");
    let custom = rec.join("CustomDestinations");
    std::fs::create_dir_all(&auto).unwrap();
    std::fs::create_dir_all(&custom).unwrap();

    // AutomaticDestinations : conteneur OLE, flux « 1 » (LNK) + DestList v4.
    let f = auto.join("9b9cdc69c1c24e2b.automaticDestinations-ms");
    let mut cf = cfb::create(&f).unwrap();
    std::io::Write::write_all(&mut cf.create_stream("1").unwrap(), &lnk(r"C:\notes.txt", "", "PC-BOB")).unwrap();
    let mut dl = vec![0u8; 32];
    put(&mut dl, 0, &4u32.to_le_bytes());
    put(&mut dl, 4, &1u32.to_le_bytes());
    // Disposition relevée sur un DestList réel de Windows 11 (version 6).
    let entry = |id: u32, path: &str| {
        let mut e = vec![0u8; 130];
        put(&mut e, 72, b"HOTE-DL");
        put(&mut e, 88, &id.to_le_bytes());
        put(&mut e, 100, &FT_2026.to_le_bytes());
        put(&mut e, 108, &0u32.to_le_bytes()); // épinglé (-1 sinon)
        put(&mut e, 116, &7u32.to_le_bytes());
        let w: Vec<u16> = path.encode_utf16().collect();
        put(&mut e, 128, &(w.len() as u16).to_le_bytes());
        e.extend(w.iter().flat_map(|u| u.to_le_bytes()));
        e.extend([0u8; 4]);
        e
    };
    put(&mut dl, 4, &2u32.to_le_bytes());
    dl.extend(entry(1, r"C:\notes.txt"));
    dl.extend(entry(2, r"H:\image.iso"));
    // Flux « 2 » : raccourci sans LinkInfo (cible « shell ») ; le chemin vient du DestList.
    let mut shell = lnk("", "", "PC-BOB");
    put(&mut shell, 0x14, &0x80u32.to_le_bytes());
    std::io::Write::write_all(&mut cf.create_stream("2").unwrap(), &shell).unwrap();
    std::io::Write::write_all(&mut cf.create_stream("DestList").unwrap(), &dl).unwrap();
    cf.flush().unwrap();
    drop(cf);

    let a = nf::load_artifact(auto.to_str().unwrap(), None).unwrap();
    let rows = &cat(&a, nf::winact::CAT_JUMPLIST).rows;
    assert!(rows.iter().any(|r| s(r, "Cible") == r"H:\image.iso"), "cible shell completee par le DestList");
    let r = rows.iter().find(|r| s(r, "Cible") == r"C:\notes.txt").unwrap();
    assert_eq!(s(r, "Application"), "Bloc-notes (64 bits) (9b9cdc69c1c24e2b)");
    assert_eq!(s(r, "Cible"), r"C:\notes.txt");
    assert_eq!(s(r, "Acces"), "7");
    assert_eq!(s(r, "Epingle"), "oui");
    assert_eq!(s(r, "Machine"), "HOTE-DL");
    assert_eq!(r.get("Dernier acces").and_then(|c| c.time_ms()), nf::time::from_filetime(FT_2026 as i64));

    // CustomDestinations : LNK bout à bout, entourés d'octets parasites.
    let mut c = b"\x02\x00\x00\x00entete".to_vec();
    c.extend(lnk(r"D:\video.mkv", "", "PC-BOB"));
    c.extend(b"\xAB\xFB\xBF\xBA");
    c.extend(lnk(r"D:\photo.jpg", "", "PC-BOB"));
    std::fs::write(custom.join("abc.customDestinations-ms"), c).unwrap();
    let a = nf::load_artifact(custom.to_str().unwrap(), None).unwrap();
    let cibles: Vec<String> = cat(&a, nf::winact::CAT_JUMPLIST).rows.iter().map(|r| s(r, "Cible")).collect();
    assert_eq!(cibles, [r"D:\video.mkv", r"D:\photo.jpg"]);
}

/// Prefetch v30 (Windows 10) non compressé.
fn scca(exe: &str, runs: u32, files: &[&str]) -> Vec<u8> {
    let mut d = vec![0u8; 0x130];
    put(&mut d, 0, &30u32.to_le_bytes());
    put(&mut d, 4, b"SCCA");
    let w: Vec<u8> = exe.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    put(&mut d, 0x10, &w);
    put(&mut d, 0x4C, &0xDEAD_BEEFu32.to_le_bytes());
    put(&mut d, 0x54, &0x130u32.to_le_bytes()); // variante 1 : compteur à 0xD0
    put(&mut d, 0x80, &FT_2026.to_le_bytes());
    put(&mut d, 0x88, &(FT_2026 - 864_000_000_000).to_le_bytes());
    put(&mut d, 0xD0, &runs.to_le_bytes());
    let names: Vec<u8> = files.iter().flat_map(|f| f.encode_utf16().chain([0])).flat_map(|u| u.to_le_bytes()).collect();
    let at = d.len() as u32;
    put(&mut d, 0x64, &at.to_le_bytes());
    put(&mut d, 0x68, &(names.len() as u32).to_le_bytes());
    d.extend(names);
    let n = d.len() as u32;
    put(&mut d, 0x0C, &n.to_le_bytes());
    d
}

/// Compression Xpress Huffman par ntdll : produit un vrai « MAM\x04 » comme Windows 10.
#[cfg(windows)]
fn mam(raw: &[u8]) -> Vec<u8> {
    #[link(name = "ntdll")]
    extern "system" {
        fn RtlGetCompressionWorkSpaceSize(fmt: u16, ws: *mut u32, frag: *mut u32) -> i32;
        fn RtlCompressBuffer(fmt: u16, src: *const u8, n: u32, dst: *mut u8, dn: u32, chunk: u32, fin: *mut u32, ws: *mut u8) -> i32;
    }
    let (mut ws, mut frag, mut fin) = (0u32, 0u32, 0u32);
    let mut out = vec![0u8; raw.len() * 2 + 1024];
    unsafe {
        assert_eq!(RtlGetCompressionWorkSpaceSize(4, &mut ws, &mut frag), 0);
        let mut work = vec![0u8; ws as usize];
        assert_eq!(RtlCompressBuffer(4, raw.as_ptr(), raw.len() as u32, out.as_mut_ptr(), out.len() as u32, 4096, &mut fin, work.as_mut_ptr()), 0);
    }
    let mut d = b"MAM\x04".to_vec();
    d.extend((raw.len() as u32).to_le_bytes());
    d.extend(&out[..fin as usize]);
    d
}

#[test]
fn prefetch() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("Windows/Prefetch");
    std::fs::create_dir_all(&dir).unwrap();
    let files = [r"\VOLUME{01}\WINDOWS\SYSTEM32\NTDLL.DLL", r"\VOLUME{01}\USERS\ALICE\DOWNLOADS\FILM.TORRENT", r"\VOLUME{01}\USERS\ALICE\APPDATA\X.DAT"];
    std::fs::write(dir.join("QBITTORRENT.EXE-1A2B3C4D.pf"), scca("QBITTORRENT.EXE", 12, &files)).unwrap();
    #[cfg(windows)]
    std::fs::write(dir.join("EMULE.EXE-5E6F7A8B.pf"), mam(&scca("EMULE.EXE", 3, &files))).unwrap();

    let a = nf::load_artifact(dir.to_str().unwrap(), None).unwrap();
    let rows = &cat(&a, nf::winact::CAT_PREFETCH).rows;
    let q = rows.iter().find(|r| s(r, "Programme") == "QBITTORRENT.EXE").unwrap();
    assert_eq!(s(q, "Executions"), "12");
    assert_eq!(s(q, "Hash"), "DEADBEEF");
    assert_eq!(s(q, "Fichiers charges"), "3");
    assert_eq!(s(q, "Fichiers utilisateur ouverts"), r"\VOLUME{01}\USERS\ALICE\DOWNLOADS\FILM.TORRENT");
    assert_eq!(q.get("Derniere execution").and_then(|c| c.time_ms()), nf::time::from_filetime(FT_2026 as i64));
    assert!(s(q, "Executions precedentes").ends_with("UTC"));
    #[cfg(windows)]
    assert_eq!(s(rows.iter().find(|r| s(r, "Programme") == "EMULE.EXE").expect("Prefetch compresse"), "Executions"), "3");
}

/// Ruche minimale : clés imbriquées avec valeurs REG_SZ (noms ASCII).
struct Hive {
    bin: Vec<u8>,
}
impl Hive {
    fn cell(&mut self, data: &[u8]) -> u32 {
        let off = self.bin.len() as u32;
        let size = (data.len() + 4 + 7) & !7;
        self.bin.extend((-(size as i32)).to_le_bytes());
        self.bin.extend(data);
        self.bin.resize(off as usize + size, 0);
        off
    }
    fn key(&mut self, name: &str, subs: &[u32], vals: &[(&str, &str)]) -> u32 {
        let vlist = if vals.is_empty() {
            u32::MAX
        } else {
            let vks: Vec<u32> = vals
                .iter()
                .map(|(n, v)| {
                    let data: Vec<u8> = v.encode_utf16().chain([0]).flat_map(|u| u.to_le_bytes()).collect();
                    let doff = self.cell(&data);
                    let mut vk = b"vk".to_vec();
                    vk.extend((n.len() as u16).to_le_bytes());
                    vk.extend((data.len() as u32).to_le_bytes());
                    vk.extend(doff.to_le_bytes());
                    vk.extend(1u32.to_le_bytes());
                    vk.extend(1u16.to_le_bytes());
                    vk.extend([0, 0]);
                    vk.extend(n.as_bytes());
                    self.cell(&vk)
                })
                .collect();
            self.cell(&vks.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>())
        };
        let sublist = if subs.is_empty() {
            u32::MAX
        } else {
            let mut lf = b"lf".to_vec();
            lf.extend((subs.len() as u16).to_le_bytes());
            for s in subs {
                lf.extend(s.to_le_bytes());
                lf.extend([0; 4]);
            }
            self.cell(&lf)
        };
        let mut nk = vec![0u8; 0x4C];
        nk[..2].copy_from_slice(b"nk");
        nk[2..4].copy_from_slice(&0x20u16.to_le_bytes());
        nk[4..12].copy_from_slice(&FT_2026.to_le_bytes());
        nk[0x14..0x18].copy_from_slice(&(subs.len() as u32).to_le_bytes());
        nk[0x1C..0x20].copy_from_slice(&sublist.to_le_bytes());
        nk[0x24..0x28].copy_from_slice(&(vals.len() as u32).to_le_bytes());
        nk[0x28..0x2C].copy_from_slice(&vlist.to_le_bytes());
        nk[0x48..0x4A].copy_from_slice(&(name.len() as u16).to_le_bytes());
        nk.extend(name.as_bytes());
        self.cell(&nk)
    }
    fn bytes(mut self, root: u32) -> Vec<u8> {
        put(&mut self.bin, 0, b"hbin");
        let n = self.bin.len().div_ceil(0x1000) * 0x1000;
        self.bin.resize(n, 0);
        let mut d = vec![0u8; 0x1000];
        put(&mut d, 0, b"regf");
        put(&mut d, 0x24, &root.to_le_bytes());
        d.extend(self.bin);
        d
    }
}

#[test]
fn amcache() {
    let mut h = Hive { bin: vec![0u8; 0x20] };
    let f = h.key("0006abc", &[], &[
        ("LowerCaseLongPath", r"c:\users\alice\downloads\tor.exe"),
        ("Name", "tor.exe"),
        ("FileId", "0000a94a8fe5ccb19ba61c4c0873d391e987982fbbd3"),
        ("Publisher", "The Tor Project"),
    ]);
    let files = h.key("InventoryApplicationFile", &[f], &[]);
    let app = h.key("app1", &[], &[("Name", "VLC media player"), ("Version", "3.0.20"), ("InstallDate", "11/30/2026 10:00:00")]);
    let apps = h.key("InventoryApplication", &[app], &[]);
    let root_k = h.key("Root", &[files, apps], &[]);
    let top = h.key("ROOT", &[root_k], &[]);
    let data = h.bytes(top);

    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("Windows/AppCompat/Programs/Amcache.hve");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, data).unwrap();
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let r = &cat(&a, nf::winact::CAT_AMCACHE_FILES).rows[0];
    assert_eq!(s(r, "Chemin"), r"c:\users\alice\downloads\tor.exe");
    assert_eq!(s(r, "SHA-1"), "a94a8fe5ccb19ba61c4c0873d391e987982fbbd3");
    assert_eq!(s(r, "Editeur"), "The Tor Project");
    assert!(r.get("Premiere trace (cle)").and_then(|c| c.time_ms()).is_some());
    let r = &cat(&a, nf::winact::CAT_AMCACHE_APPS).rows[0];
    assert_eq!((s(r, "Nom").as_str(), s(r, "Version").as_str()), ("VLC media player", "3.0.20"));
}

#[test]
fn collecte_sur_un_volume() {
    let src = tempfile::tempdir().unwrap();
    let rec = src.path().join("Users/alice/AppData/Roaming/Microsoft/Windows/Recent");
    std::fs::create_dir_all(rec.join("AutomaticDestinations")).unwrap();
    std::fs::write(rec.join("a.lnk"), lnk(r"C:\a.txt", "", "PC")).unwrap();
    std::fs::write(rec.join("desktop.ini"), b"x").unwrap();
    let pf = src.path().join("Windows/Prefetch");
    std::fs::create_dir_all(&pf).unwrap();
    std::fs::write(pf.join("A.EXE-11111111.pf"), scca("A.EXE", 1, &[])).unwrap();

    let out = tempfile::tempdir().unwrap();
    let mut found = Vec::new();
    nf::winact::collect(&mut nf::deepscan::LocalDir(src.path().into()), out.path(), &mut found);
    let kinds: Vec<_> = found.iter().map(|p| nf::detect(p)).collect();
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(kinds.contains(&Some("win_lnk_dir")) && kinds.contains(&Some("win_prefetch")));
    assert!(!out.path().join("Users/alice/AppData/Roaming/Microsoft/Windows/Recent/desktop.ini").exists());
    assert!(nf::winact::wanted("Users/alice/AppData/Roaming/Microsoft/Windows/Recent/a.lnk"));
    assert!(!nf::winact::wanted("Users/alice/Desktop/a.lnk"));
}
