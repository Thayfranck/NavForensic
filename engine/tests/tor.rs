use navforensics_engine as nf;
use std::collections::BTreeSet;
use std::path::PathBuf;

const STATE: &str = "# Tor state file last generated on 2026-11-02 10:22:33 local time\n# Other times below are in UTC\n\nGuard in=default rsa_id=AAAABBBB nickname=relayX sampled_on=2026-10-01T12:00:00 sampled_idx=0 listed=1 confirmed_on=2026-10-03T08:00:00 confirmed_idx=0\nGuard in=default rsa_id=CCCCDDDD nickname=relayY sampled_on=2026-10-05T09:30:00 listed=1\nTorVersion Tor 0.4.8.13\nLastWritten 2026-11-02 09:22:33\nTotalBuildTimes 120\n";

fn tor_dir(root: &std::path::Path) -> PathBuf {
    let d = root.join("Tor Browser/Browser/TorBrowser/Data/Tor");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn ms(s: &str) -> i64 {
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%dT%H:%M:%S").unwrap().and_utc().timestamp_millis()
}

#[test]
fn state_lignes_et_dates() {
    let t = tempfile::tempdir().unwrap();
    let p = tor_dir(t.path()).join("state");
    std::fs::write(&p, STATE).unwrap();
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.browser, "Tor Browser");
    assert_eq!(a.kind, "Tor state");
    let c = &a.categories[0];
    assert_eq!(c.name, "Activite Tor (state)");
    assert_eq!(c.rows.len(), 4);
    let find = |el: &str, val: &str| {
        c.rows.iter().find(|r| {
            r.get("Element").map(|x| x.as_search()).as_deref() == Some(el)
                && (val.is_empty() || r.get("Valeur").map(|x| x.as_search()).as_deref() == Some(val))
        }).unwrap()
    };
    let w = find("Derniere ecriture (dernier usage de Tor)", "");
    assert_eq!(w.get("Date").unwrap().time_ms(), Some(1_793_611_353_000));
    assert_eq!(find("Noeud de garde", "relayX (AAAABBBB)").get("Date").unwrap().time_ms(), Some(ms("2026-10-03T08:00:00")));
    assert_eq!(find("Noeud de garde", "relayY (CCCCDDDD)").get("Date").unwrap().time_ms(), Some(ms("2026-10-05T09:30:00")));
    assert_eq!(find("Version Tor", "").get("Valeur").unwrap().as_search(), "Tor 0.4.8.13");
}

#[test]
fn torrc_directives() {
    let t = tempfile::tempdir().unwrap();
    let p = tor_dir(t.path()).join("torrc");
    std::fs::write(&p, "# c\nUseBridges 1\nBridge obfs4 1.2.3.4:443 FP cert=x iat-mode=0\n\n").unwrap();
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(a.browser, "Tor Browser");
    assert_eq!(a.kind, "torrc");
    let c = &a.categories[0];
    assert_eq!(c.name, "Configuration Tor (torrc)");
    assert_eq!(c.rows.len(), 2);
    assert_eq!(c.rows[1].get("Directive").unwrap().as_search(), "Bridge");
    assert_eq!(c.rows[1].get("Valeur").unwrap().as_search(), "obfs4 1.2.3.4:443 FP cert=x iat-mode=0");
}

#[test]
fn detect_ignore_state_non_tor() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("state");
    std::fs::write(&p, "{\"a\":1}").unwrap();
    assert_eq!(nf::detect(&p), None);
    std::fs::write(&p, STATE).unwrap();
    assert_eq!(nf::detect(&p), Some("tor_state"));
}

#[test]
fn timeline_inclut_activite_tor() {
    let t = tempfile::tempdir().unwrap();
    let p = tor_dir(t.path()).join("state");
    std::fs::write(&p, STATE).unwrap();
    let a = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let inc: BTreeSet<String> = nf::views::TIMELINE_CORE.iter().map(|s| s.to_string()).collect();
    let ev = nf::views::build_timeline(&[a], &inc);
    assert!(ev.iter().any(|r| r.get("Type").unwrap().as_search() == "Activite Tor"
        && r.get("Date").unwrap().time_ms() == Some(1_793_611_353_000)));
}

#[test]
fn version_tor_via_tbb_version_json() {
    let t = tempfile::tempdir().unwrap();
    let prof = t.path().join("Tor Browser/Browser/TorBrowser/Data/Browser/profile.default");
    std::fs::create_dir_all(&prof).unwrap();
    std::fs::write(t.path().join("Tor Browser/Browser/tbb_version.json"), "{\"version\":\"14.0.3\"}").unwrap();
    let db = prof.join("places.sqlite");
    std::fs::write(&db, b"x").unwrap();
    assert_eq!(nf::browser_version_install(db.to_str().unwrap()).0.as_deref(), Some("14.0.3"));
}
