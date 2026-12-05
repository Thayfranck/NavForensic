use navforensics_engine as nf;
use nf::model::Cell;
use std::collections::BTreeSet;
use std::path::PathBuf;

const STATE: &str = "# Tor state file last generated on 2026-11-02 10:22:33 local time\n# Other times below are in UTC\n\nGuard in=default rsa_id=AAAABBBB nickname=relayX sampled_on=2026-10-01T12:00:00 sampled_idx=0 listed=1 confirmed_on=2026-10-03T08:00:00 confirmed_idx=0\nGuard in=default rsa_id=CCCCDDDD nickname=relayY sampled_on=2026-10-05T09:30:00 listed=1\nTorVersion Tor 0.4.8.13\nLastWritten 2026-11-02 09:22:33\nTotalBuildTimes 120\n";

fn tor_dir(tmp: &tempfile::TempDir) -> PathBuf {
    let d = tmp.path().join("Tor Browser/Browser/TorBrowser/Data/Tor");
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn text(c: Option<&Cell>) -> String {
    c.map(|c| c.as_search()).unwrap_or_default()
}

#[test]
fn state_lignes_et_dates() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tor_dir(&tmp).join("state");
    std::fs::write(&p, STATE).unwrap();
    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(art.browser, "Tor Browser");
    assert_eq!(art.kind, "Tor state");
    let rows = &art.categories[0].rows;
    assert_eq!(rows.len(), 4);
    let find = |el: &str, val: &str| {
        rows.iter()
            .find(|r| text(r.get("Element")) == el && text(r.get("Valeur")).contains(val))
            .unwrap_or_else(|| panic!("{el} {val}"))
    };
    assert_eq!(find("Derniere ecriture (dernier usage de Tor)", "").get("Date").unwrap().time_ms(), Some(1_793_611_353_000));
    let x = find("Noeud de garde", "relayX");
    assert_eq!(text(x.get("Valeur")), "relayX (AAAABBBB)");
    assert_eq!(x.get("Date").unwrap().time_ms(), Some(1_791_014_400_000)); // confirmed_on 2026-10-03 08:00:00
    assert_eq!(find("Noeud de garde", "relayY").get("Date").unwrap().time_ms(), Some(1_791_192_600_000)); // sampled_on
    assert_eq!(text(find("Version Tor", "").get("Valeur")), "Tor 0.4.8.13");
}

#[test]
fn torrc_directives() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tor_dir(&tmp).join("torrc");
    std::fs::write(&p, "# c\nUseBridges 1\nBridge obfs4 1.2.3.4:443 FP cert=x iat-mode=0\n\n").unwrap();
    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    assert_eq!(art.kind, "torrc");
    let rows = &art.categories[0].rows;
    assert_eq!(rows.len(), 2);
    assert_eq!(text(rows[1].get("Directive")), "Bridge");
    assert_eq!(text(rows[1].get("Valeur")), "obfs4 1.2.3.4:443 FP cert=x iat-mode=0");
}

#[test]
fn detect_ignore_state_non_tor() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tor_dir(&tmp).join("state");
    std::fs::write(&p, r#"{"a":1}"#).unwrap();
    assert_eq!(nf::detect(&p), None);
    std::fs::write(&p, STATE).unwrap();
    assert_eq!(nf::detect(&p), Some("tor_state"));
}

#[test]
fn timeline_inclut_activite_tor() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tor_dir(&tmp).join("state");
    std::fs::write(&p, STATE).unwrap();
    let art = nf::load_artifact(p.to_str().unwrap(), None).unwrap();
    let core: BTreeSet<String> = nf::TIMELINE_CORE.iter().map(|s| s.to_string()).collect();
    let tl = nf::build_timeline(&[art], &core);
    assert!(tl.iter().any(|r| text(r.get("Type")) == "Activite Tor"
        && r.get("Date").and_then(|c| c.time_ms()) == Some(1_793_611_353_000)));
}

#[test]
fn version_tor_via_tbb_version_json() {
    let tmp = tempfile::tempdir().unwrap();
    let browser = tmp.path().join("Tor Browser/Browser");
    let prof = browser.join("TorBrowser/Data/Browser/profile.default");
    std::fs::create_dir_all(&prof).unwrap();
    std::fs::write(browser.join("tbb_version.json"), r#"{"version":"14.0.3"}"#).unwrap();
    std::fs::write(prof.join("compatibility.ini"), "LastVersion=128.5.0_20241120/x\n").unwrap();
    let (v, _) = nf::browser_version_install(prof.join("places.sqlite").to_str().unwrap());
    assert_eq!(v.as_deref(), Some("14.0.3"));
}
