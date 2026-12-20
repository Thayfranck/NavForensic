#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod session;

use navforensics_engine as nf;
use nf::model::{Artifact, Category, Cell, Row};
use nf::limits::Limit;
use nf::CaseInfo;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

/// Marquage/annotation d'investigation d'une entree (persistant via save/load).
#[derive(Clone, Serialize, Deserialize)]
struct TagEntry {
    sig: String,     // signature de la ligne (valeurs)
    label: String,   // nom de la balise ("A retenir", "Preuve"... ou libre)
    #[serde(default)]
    color: String,   // couleur hex de la balise (#rrggbb)
    note: String,    // annotation libre
    context: String, // vue d'origine
    summary: String, // apercu court de la ligne
    when: String,    // horodatage ISO du marquage
    #[serde(default)]
    browser: String, // navigateur source
    #[serde(default)]
    path: String,    // chemin complet du fichier source
    #[serde(default)]
    modified: Option<i64>, // date de modif du fichier source (ms Unix)
    #[serde(default)]
    size: Option<i64>, // taille du fichier source (octets)
    #[serde(default)]
    origin: String,  // d'où vient le marquage : "kw" (mots-clés), "search" (recherche globale), "" (autre)
}

/// Pile du thread de travail : 64 Mo (le thread principal Windows n'a que 1 Mo,
/// ce qui fait deborder la pile du moteur SQLite sur certaines bases).
const WORKER_STACK: usize = 64 * 1024 * 1024;

#[derive(Default)]
struct AppState {
    arts: Mutex<Vec<Artifact>>,
    tags: Mutex<Vec<TagEntry>>,
    // Accumulateur de tous les résultats de recherche par mots-clés de la
    // session (conservés d'une recherche à l'autre), pour la vue Résultats.
    kw_results: Mutex<Vec<nf::model::Row>>,
    // Tous les termes recherchés dans la session (mot, liste), même sans
    // correspondance : la vue Résultats affiche ainsi « aucun résultat » pour eux.
    kw_terms: Mutex<Vec<(String, String)>>,
    // Correspondances de la dernière liste de surveillance (IOC) chargée.
    ioc_results: Mutex<Vec<nf::model::Row>>,
    // Derniers identifiants Firefox déchiffrés (pour la vue Résultats + export).
    fx_results: Mutex<Vec<nf::model::Row>>,
    // Sources du cas (scellés), rejouées à l'ouverture d'un fichier .nfcase.
    sources: Mutex<Vec<SourceSpec>>,
    // Erreurs de chargement et écarts constatés à l'ouverture d'un cas.
    limits: Mutex<Vec<Limit>>,
    // Derniers résultats partiels, par vue : "ioc", "fx", "chr".
    partial: Mutex<BTreeMap<&'static str, Vec<Limit>>>,
}

fn lock_any<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Nom d'une source dans la liste des limites : scellé, sinon fichier, sinon type.
fn source_label(scelle: &str, paths: &[String]) -> String {
    match paths {
        _ if !scelle.is_empty() => scelle.into(),
        [p] => label_of(p),
        [] => "Ce poste".into(),
        _ => "Fichiers".into(),
    }
}

fn label_of(p: &str) -> String {
    Path::new(p).file_name().map_or_else(|| p.to_string(), |n| n.to_string_lossy().into_owned())
}

/// Limites relevées par l'application (celles des artefacts sont dans leurs notes).
fn app_limits(state: &AppState) -> Vec<Limit> {
    let mut v = lock_any(&state.limits).clone();
    v.extend(lock_any(&state.partial).values().flatten().cloned());
    v
}

/// Identifiants Firefox et échecs d'un même essai, remplacés ensemble : les rapports reprennent
/// les deux. Un essai sans aucun résultat (mot de passe mal saisi) n'efface pas le précédent.
fn store_fx(state: &AppState, rows: &[Row], failed: Vec<Limit>) {
    let mut res = lock_kw(&state.fx_results);
    if rows.is_empty() && !failed.is_empty() && !res.is_empty() {
        return;
    }
    *res = rows.to_vec();
    lock_any(&state.partial).insert("fx", failed);
}

/// Bandeau d'une vue dont le résultat est partiel.
fn partial_note(state: &AppState, key: &str) -> Option<String> {
    let p = lock_any(&state.partial);
    let l = p.get(key).filter(|l| !l.is_empty())?;
    let mut s: Vec<String> = l.iter().take(5).map(|x| format!("{} — {} : {}", x.source, x.element, x.text)).collect();
    if l.len() > 5 {
        s.push(format!("et {} autre(s), voir « Limites rencontrées »", l.len() - 5));
    }
    Some(format!("Résultat partiel. {}", s.join(" ; ")))
}

use nf::case::SourceSpec;

fn lock_src(m: &Mutex<Vec<SourceSpec>>) -> MutexGuard<'_, Vec<SourceSpec>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// Inscrit une source chargée par les boutons simples, si elle a chargé quelque chose ou échoué :
/// un échec absent du cas disparaîtrait des limites à la réouverture.
/// Scellé vide : à la réouverture du cas, elle est rejouée par le même code, libellés inchangés.
/// Ses erreurs rejoignent les limites rencontrées.
fn register(state: &AppState, kind: &str, paths: Vec<String>, sum: Result<LoadSummary, String>) -> Result<LoadSummary, String> {
    let label = source_label("", &paths);
    let errors = sum.as_ref().map_or_else(std::slice::from_ref, |s| s.errors.as_slice());
    lock_any(&state.limits).extend(errors.iter().map(|e| Limit::from_error(&label, e)));
    let mut sources = lock_src(&state.sources);
    let known = sources.iter().any(|s| s.scelle.is_empty() && s.kind == kind && s.paths == paths);
    if !known && (!errors.is_empty() || sum.as_ref().is_ok_and(|s| s.loaded > 0)) {
        sources.push(SourceSpec { scelle: String::new(), kind: kind.into(), paths, deep: false, added_ms: now_ms(), swap: false });
    }
    sum
}

type Arts = Mutex<Vec<Artifact>>;

fn lock(m: &Arts) -> MutexGuard<'_, Vec<Artifact>> {
    // recupere l'acces meme si un verrou precedent a ete empoisonne par une panique
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn lock_tags(m: &Mutex<Vec<TagEntry>>) -> MutexGuard<'_, Vec<TagEntry>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn lock_kw(m: &Mutex<Vec<nf::model::Row>>) -> MutexGuard<'_, Vec<nf::model::Row>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn lock_terms(m: &Mutex<Vec<(String, String)>>) -> MutexGuard<'_, Vec<(String, String)>> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn panic_msg(e: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = e.downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = e.downcast_ref::<String>() {
        s.clone()
    } else {
        "panique inconnue".to_string()
    }
}

/// Execute le traitement sur un thread dedie a GROSSE pile, en capturant les
/// paniques. Resout les debordements de pile dus a la limite de 1 Mo du thread
/// principal sous Windows, et empeche l'app de se fermer sur une panique ordinaire.
fn run<T, F>(f: F) -> Result<T, String>
where
    T: Send,
    F: FnOnce() -> T + Send,
{
    let joined = std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(WORKER_STACK)
            .name("nf-worker".to_string())
            .spawn_scoped(s, move || catch_unwind(AssertUnwindSafe(f)))
            .map_err(|e| e.to_string())
            .map(|h| h.join())
    });
    match joined {
        Ok(Ok(Ok(v))) => Ok(v),
        Ok(Ok(Err(p))) => Err(panic_msg(p)),
        Ok(Err(p)) => Err(panic_msg(p)),
        Err(e) => Err(e),
    }
}

#[derive(Serialize)]
struct CatMeta {
    name: String,
    count: usize,
}
#[derive(Serialize)]
struct Overview {
    evidence: String,
    browser: String,
    kind: String,
    sha256: String,
    path: String,
    size: i64,
    modified: Option<i64>,
    version: Option<String>,
    installed: Option<i64>,
    notes: Vec<String>,
    categories: Vec<CatMeta>,
}

/// Taille et date de dernière modification d'un fichier (ms Unix), si accessible.
fn file_meta(path: &str) -> (i64, Option<i64>) {
    match std::fs::metadata(path) {
        Ok(m) => {
            let size = m.len() as i64;
            // Dossier copié par l'application (Prefetch, Recent…) : sa date est celle de l'extraction.
            let copied_dir = m.is_dir() && Path::new(path).starts_with(std::env::temp_dir());
            let modified = if copied_dir { None } else { nf::p2p::mtime_ms(Path::new(path)) };
            (size, modified)
        }
        Err(_) => (0, None),
    }
}
#[derive(Serialize)]
struct LoadSummary {
    loaded: usize,
    errors: Vec<String>,
}
#[derive(Serialize)]
struct ViewData {
    columns: Vec<String>,
    rows: Vec<Row>,
}

#[derive(Serialize)]
struct SubItem {
    label: String,
    count: usize,
    kind: String, // "cat" | "flagged"
    ai: Option<usize>,
    ci: Option<usize>,
    browser: Option<String>,
}
#[derive(Serialize)]
struct SubGroup {
    name: String,
    items: Vec<SubItem>,
    /// Compte Windows, quand le navigateur en a plusieurs (niveau « utilisateur » du volet).
    user: Option<String>,
}
#[derive(Serialize)]
struct BrowserGroup {
    browser: String,
    subs: Vec<SubGroup>,
    /// Logiciel P2P (bloc « P2P » du volet) : version et date d'installation.
    p2p: bool,
    /// Logiciel de communication (bloc « Communications » du volet).
    comm: bool,
    /// Traces système Windows (bloc « Activité Windows » du volet).
    system: bool,
    version: Option<String>,
    installed: Option<i64>,
}

fn cols_vec(cols: &[&str]) -> Vec<String> {
    cols.iter().map(|s| s.to_string()).collect()
}

fn noisy_set(noisy: bool) -> BTreeSet<String> {
    let mut s: BTreeSet<String> = nf::TIMELINE_CORE.iter().map(|x| x.to_string()).collect();
    if noisy {
        for x in nf::TIMELINE_NOISY {
            s.insert(x.to_string());
        }
    }
    s
}

fn label_for(p: &str) -> String {
    let path = Path::new(p);
    let parent = path
        .parent()
        .and_then(|x| x.file_name())
        .and_then(|x| x.to_str())
        .unwrap_or("");
    let fname = path.file_name().and_then(|x| x.to_str()).unwrap_or("?");
    if parent.is_empty() {
        fname.to_string()
    } else {
        format!("{} / {}", parent, fname)
    }
}

/// Avancement envoyé à l'interface pendant un chargement long.
#[derive(Clone, Serialize)]
struct LoadProgress {
    message: String,
    done: u32,
    total: u32,
}

/// Émet `load-progress` (total 0 = avancement indéterminé). Erreurs d'émission ignorées.
fn emitter(app: &tauri::AppHandle) -> impl Fn(&str, u32, u32) + Sync + '_ {
    move |message, done, total| {
        let _ = tauri::Emitter::emit(app, "load-progress", LoadProgress { message: message.to_string(), done, total });
    }
}

/// `on(i, n, fichier)` est appelé avant chaque fichier ; `scelle` préfixe l'évidence.
fn load_into_with(
    arts: &mut Vec<Artifact>,
    paths: Vec<String>,
    scelle: Option<&str>,
    on: &dyn Fn(usize, usize, &str),
) -> LoadSummary {
    let mut loaded = 0;
    let mut errors = Vec::new();
    let n = paths.len();
    for (i, p) in paths.into_iter().enumerate() {
        if nf::cancel::requested() {
            break;
        }
        let fname = Path::new(&p)
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or("?")
            .to_string();
        on(i, n, &fname);
        let evidence = match scelle {
            Some(s) => format!("{s} / {}", label_for(&p)),
            None => label_for(&p),
        };
        // chaque fichier est isole : une panique sur l'un n'empeche pas les autres
        let res = catch_unwind(AssertUnwindSafe(|| nf::load_artifacts(&p, Some(evidence.clone()))));
        match res {
            Ok(Ok(a)) => {
                loaded += a.len();
                arts.extend(a);
            }
            Ok(Err(e)) => errors.push(format!("{} : {}", fname, e)),
            Err(panic) => errors.push(format!("{} : panique — {}", fname, panic_msg(panic))),
        }
    }
    LoadSummary { loaded, errors }
}

type Emit<'a> = &'a (dyn Fn(&str, u32, u32) + Sync);

/// Chargement hors du thread principal, avec la fenêtre de progression (`load-progress`).
async fn in_background<F>(app: tauri::AppHandle, job: F) -> Result<LoadSummary, String>
where
    F: FnOnce(&AppState, Emit) -> Result<LoadSummary, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || {
        let state = tauri::Manager::state::<AppState>(&app);
        let emit = emitter(&app);
        guarded(&state, || job(&state, &emit))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Exécute un chargement annulable : si l'utilisateur annule, tout ce que ce
/// chargement a ajouté (artefacts, sources) est retiré, rien n'est à moitié chargé.
fn guarded<T>(state: &AppState, job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    nf::cancel::reset();
    let (a0, s0, l0) = (lock(&state.arts).len(), lock_src(&state.sources).len(), lock_any(&state.limits).len());
    let r = job();
    if nf::cancel::requested() {
        lock(&state.arts).truncate(a0);
        lock_src(&state.sources).truncate(s0);
        lock_any(&state.limits).truncate(l0);
        nf::cancel::reset();
        return Err(nf::cancel::MSG.into());
    }
    r
}

/// Demande l'arrêt du chargement en cours (bouton Annuler de la fenêtre de progression).
#[tauri::command]
fn cancel_load() {
    nf::cancel::request();
}

/// Vrai si le chemin est un dossier (glisser-déposer).
#[tauri::command]
fn path_is_dir(path: String) -> bool {
    Path::new(&path).is_dir()
}

/// Charge des fichiers en annonçant « Analyse i/n : fichier ».
fn load_with_progress(arts: &Arts, paths: Vec<String>, emit: Emit) -> Result<LoadSummary, String> {
    run(|| load_into_with(&mut lock(arts), paths, None, &|i, n, f| emit(&format!("Analyse {}/{n} : {f}", i + 1), i as u32, n as u32)))
}

#[tauri::command]
async fn add_paths(app: tauri::AppHandle, paths: Vec<String>) -> Result<LoadSummary, String> {
    in_background(app, move |state, emit| {
        let sum = load_with_progress(&state.arts, paths.clone(), emit);
        register(&state, "fichiers", paths, sum)
    })
    .await
}

#[tauri::command]
async fn load_e01(app: tauri::AppHandle, path: String) -> Result<LoadSummary, String> {
    // Hors du thread principal : la fenêtre reste réactive et affiche l'avancement.
    tauri::async_runtime::spawn_blocking(move || {
        let state = tauri::Manager::state::<AppState>(&app);
        let emit = emitter(&app);
        guarded(&state, || register(&state, "e01", vec![path.clone()], load_e01_job(&state.arts, &path, &emit)))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn load_e01_job(
    arts: &Mutex<Vec<Artifact>>,
    path: &str,
    emit: &(dyn Fn(&str, u32, u32) + Sync),
) -> Result<LoadSummary, String> {
    run(move || -> Result<LoadSummary, String> {
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let tmp = session::scratch(&format!("navforensics_e01_{ts}"))?;
        std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
        let files = nf::e01::extract_browser_files_with(path, &tmp, &|m| emit(m, 0, 0))?;
        // Les bases SQLite sont chargées ; les sidecars -wal/-shm restent sur
        // disque à côté et sont repris automatiquement à la lecture.
        let paths: Vec<String> = files
            .into_iter()
            .filter(|f| {
                let n = f.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
                !n.ends_with("-wal") && !n.ends_with("-shm")
            })
            .map(|f| f.to_string_lossy().to_string())
            .collect();
        let mut a = lock(arts);
        let on = |i: usize, n: usize, f: &str| emit(&format!("Analyse {}/{n} : {f}", i + 1), i as u32, n as u32);
        let mut sum = load_into_with(&mut a, paths, None, &on);
        sum.errors.extend(nf::e01::image_limits(path).into_iter().map(|t| format!("{} : {t}", label_of(path))));
        Ok(sum)
    })?
}

/// Source sans scellé (boutons simples) : rejouée par le code de son premier chargement.
fn load_legacy(arts: &Mutex<Vec<Artifact>>, spec: &SourceSpec, emit: &(dyn Fn(&str, u32, u32) + Sync)) -> LoadSummary {
    let present: Vec<String> = spec.paths.iter().filter(|p| Path::new(p).exists()).cloned().collect();
    let mut sum = LoadSummary { loaded: 0, errors: vec![] };
    let mut merge = |s: LoadSummary| {
        sum.loaded += s.loaded;
        sum.errors.extend(s.errors);
    };
    let on = |i: usize, n: usize, f: &str| emit(&format!("Analyse {}/{n} : {f}", i + 1), i as u32, n as u32);
    let load = |paths| load_into_with(&mut lock(arts), paths, None, &on);
    match spec.kind.as_str() {
        "auto" => {
            emit("Recherche des profils de navigateurs et de l'origine des téléchargements…", 0, 0);
            merge(load(autodetect_paths()))
        }
        "fichiers" => merge(load(present)),
        "dossier" => present.iter().for_each(|p| {
            let (files, denied) = nf::scan_folder_noting(p);
            merge(load(files));
            merge(LoadSummary { loaded: 0, errors: denied });
        }),
        "cache" => present.iter().for_each(|p| merge(cache_job(arts, p))),
        "e01" => present.iter().for_each(|p| merge(load_e01_job(arts, p, emit).unwrap_or_else(|e| LoadSummary { loaded: 0, errors: vec![e] }))),
        k => merge(LoadSummary { loaded: 0, errors: vec![format!("Type de source inconnu : {k}")] }),
    }
    sum
}

/// Charge une source nommée (plusieurs images E01 possibles), avec l'analyse
/// approfondie si demandée. Les chemins absents sont signalés, pas bloquants.
fn load_source(arts: &Mutex<Vec<Artifact>>, spec: &SourceSpec, emit: &(dyn Fn(&str, u32, u32) + Sync)) -> LoadSummary {
    if spec.scelle.is_empty() {
        return load_legacy(arts, spec, emit);
    }
    let mut sum = LoadSummary { loaded: 0, errors: vec![] };
    let sc = spec.scelle.as_str();
    let merge = |sum: &mut LoadSummary, s: LoadSummary| {
        sum.loaded += s.loaded;
        sum.errors.extend(s.errors);
    };
    let on = |i: usize, n: usize, f: &str| emit(&format!("Analyse {}/{n} : {f}", i + 1), i as u32, n as u32);
    if spec.kind == "auto" {
        merge(&mut sum, load_into_with(&mut lock(arts), autodetect_paths(), Some(sc), &on));
        return sum;
    }
    if spec.kind == "fichiers" {
        let (ok, missing): (Vec<String>, Vec<String>) = spec.paths.iter().cloned().partition(|p| Path::new(p).exists());
        sum.errors.extend(missing.iter().map(|p| format!("Source introuvable : {p}")));
        merge(&mut sum, load_into_with(&mut lock(arts), ok, Some(sc), &on));
        return sum;
    }
    let n = spec.paths.len();
    for (i, p) in spec.paths.iter().enumerate() {
        if !Path::new(p).exists() {
            sum.errors.push(format!("Source introuvable : {p}"));
            continue;
        }
        let name = Path::new(p).file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default();
        let ts = now_ms();
        let tmp = match session::scratch(&format!("navforensics_src_{ts}_{i}")).and_then(|t| std::fs::create_dir_all(&t).map_err(|e| e.to_string()).map(|_| t)) {
            Ok(t) => t,
            Err(e) => {
                sum.errors.push(format!("{name} : {e}"));
                continue;
            }
        };
        let mut mob: Option<Box<dyn nf::deepscan::VolumeFs>> = None;
        let files: Vec<String> = match spec.kind.as_str() {
            "mobile" => {
                emit(&format!("Extraction téléphone {}/{n} : {name}", i + 1), 0, 0);
                let prog = |m: &str| emit(&format!("Extraction téléphone {}/{n} : {m}", i + 1), 0, 0);
                match nf::mobile::open_zip(p, &prog) {
                    Ok(mut fs) => {
                        let f = nf::mobile::extract_mobile(fs.as_mut(), &tmp, &prog);
                        if f.is_empty() {
                            sum.errors.push(format!("{name} : aucun profil de navigateur trouvé"));
                        }
                        mob = Some(fs);
                        f.into_iter().map(|f| f.to_string_lossy().to_string()).collect()
                    }
                    Err(e) => {
                        sum.errors.push(format!("{name} : {e}"));
                        vec![]
                    }
                }
            }
            "e01" => {
                emit(&format!("Image {}/{n} : {name}", i + 1), 0, 0);
                match nf::e01::extract_browser_files_with(p, &tmp, &|m| emit(&format!("Image {}/{n} : {m}", i + 1), 0, 0)) {
                    Ok(f) => {
                        sum.errors.extend(nf::e01::image_limits(p).into_iter().map(|t| format!("{name} : {t}")));
                        f.into_iter().map(|f| f.to_string_lossy().to_string()).collect()
                    }
                    Err(e) => {
                        sum.errors.push(format!("{name} : {e}"));
                        vec![]
                    }
                }
            }
            "dossier" => {
                let (files, denied) = nf::scan_folder_noting(p);
                sum.errors.extend(denied);
                files
            }
            "cache" => {
                let art = nf::carve_cache_urls(Path::new(p), Some(format!("{sc} / {name}")));
                if art.categories.is_empty() {
                    sum.errors.push(format!("{name} : aucune URL extraite"));
                } else {
                    lock(arts).push(art);
                    sum.loaded += 1;
                }
                vec![]
            }
            k => {
                sum.errors.push(format!("Type de source inconnu : {k}"));
                vec![]
            }
        };
        let files: Vec<String> = files.into_iter().filter(|f| !f.ends_with("-wal") && !f.ends_with("-shm")).collect();
        let before = lock(arts).len();
        merge(&mut sum, load_into_with(&mut lock(arts), files, Some(sc), &on));
        if spec.deep && (spec.kind == "e01" || spec.kind == "dossier" || mob.is_some()) {
            let prog = |m: &str| emit(&format!("Analyse approfondie — {m}"), 0, 0);
            let deep_out = tmp.join("deep");
            let scan = if let Some(fs) = mob.as_mut() {
                Ok(nf::deepscan::deep_scan_fs(fs.as_mut(), &deep_out, &prog))
            } else if spec.kind == "e01" {
                nf::deepscan::deep_scan_image(p, &deep_out, &prog)
            } else {
                Ok(nf::deepscan::deep_scan_fs(&mut nf::deepscan::LocalDir(p.into()), &deep_out, &prog))
            };
            match scan {
                Ok(scan) => {
                    // Les profils Tor déjà extraits aux emplacements habituels ne sont pas rechargés.
                    let known: std::collections::HashSet<String> = lock(arts)[before..].iter().map(|a| a.sha256.clone()).collect();
                    let mut extra = Vec::new();
                    let files = scan.extracted.iter().map(|f| f.to_string_lossy().to_string()).collect();
                    merge(&mut sum, load_into_with(&mut extra, files, Some(sc), &on));
                    let mut a = lock(arts);
                    a.extend(extra.into_iter().filter(|x| !known.contains(&x.sha256)));
                    a.push(nf::deepscan::deep_scan_artifact(&scan, &format!("{sc} / {name} (analyse approfondie)"), p));
                    sum.loaded += 1;
                }
                Err(e) => sum.errors.push(format!("{name} (analyse approfondie) : {e}")),
            }
        }
        if spec.swap && spec.kind == "e01" {
            let prog = |m: &str| emit(&format!("Fichier d'échange — {m}"), 0, 0);
            match nf::deepscan::swap_scan_image(p, &prog) {
                Ok(s) => {
                    lock(arts).push(nf::deepscan::swap_artifact(&s, &format!("{sc} / {name} (fichier d'échange)"), p));
                    sum.loaded += 1;
                }
                Err(e) => sum.errors.push(format!("{name} (fichier d'échange) : {e}")),
            }
        }
    }
    sum
}

#[tauri::command]
async fn add_source(app: tauri::AppHandle, spec: SourceSpec) -> Result<LoadSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = tauri::Manager::state::<AppState>(&app);
        let emit = emitter(&app);
        let mut spec = spec;
        spec.added_ms = now_ms();
        guarded(&state, || {
            let sum = run(|| load_source(&state.arts, &spec, &emit))?;
            let label = source_label(&spec.scelle, &spec.paths);
            lock_any(&state.limits).extend(sum.errors.iter().map(|e| Limit::from_error(&label, e)));
            lock_src(&state.sources).push(spec);
            Ok(sum)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
fn list_sources(state: tauri::State<AppState>) -> Result<Vec<SourceSpec>, String> {
    Ok(lock_src(&state.sources).clone())
}

#[tauri::command]
fn save_case(state: tauri::State<AppState>, path: String, case: nf::CaseInfo) -> Result<(), String> {
    let file = nf::case::CaseFile {
        format: 1,
        app_version: env!("CARGO_PKG_VERSION").into(),
        case,
        sources: lock_src(&state.sources).clone(),
        tags: serde_json::to_value(&*lock_tags(&state.tags)).map_err(|e| e.to_string())?,
        hashes: nf::case::hashes_of(&lock(&state.arts)),
    };
    nf::case::save_case(Path::new(&path), &file)
}

#[derive(Serialize)]
struct OpenedCase {
    case: nf::CaseInfo,
    summary: LoadSummary,
    warnings: Vec<String>,
}

#[tauri::command]
async fn open_case(app: tauri::AppHandle, path: String) -> Result<OpenedCase, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = tauri::Manager::state::<AppState>(&app);
        let emit = emitter(&app);
        let file = nf::case::read_case(Path::new(&path))?;
        nf::cancel::reset();
        lock(&state.arts).clear();
        session::purge();
        lock_kw(&state.kw_results).clear();
        lock_terms(&state.kw_terms).clear();
        lock_kw(&state.ioc_results).clear();
        lock_kw(&state.fx_results).clear();
        lock_any(&state.limits).clear();
        lock_any(&state.partial).clear();
        let mut summary = LoadSummary { loaded: 0, errors: vec![] };
        let mut missing = Vec::new();
        for (i, src) in file.sources.iter().enumerate() {
            emit(&format!("Source {}/{} : {}", i + 1, file.sources.len(), src.scelle), 0, 0);
            missing.extend(src.paths.iter().filter(|p| !Path::new(p).exists()).cloned());
            let s = run(|| load_source(&state.arts, src, &emit))?;
            summary.loaded += s.loaded;
            let errors: Vec<String> = s.errors.into_iter().filter(|e| !e.starts_with("Source introuvable")).collect();
            let label = source_label(&src.scelle, &src.paths);
            lock_any(&state.limits).extend(errors.iter().map(|e| Limit::from_error(&label, e)));
            summary.errors.extend(errors);
        }
        if nf::cancel::requested() {
            // Cas à moitié chargé : on repart d'un état vide plutôt que partiel.
            lock(&state.arts).clear();
            lock_src(&state.sources).clear();
            lock_any(&state.limits).clear();
            nf::cancel::reset();
            return Err(nf::cancel::MSG.into());
        }
        *lock_src(&state.sources) = file.sources.clone();
        let (tags, tag_err) = match serde_json::from_value(file.tags.clone()) {
            Ok(t) => (t, None),
            Err(e) => (vec![], Some(format!("Marquages illisibles dans le cas : {e}"))),
        };
        *lock_tags(&state.tags) = tags;
        let mut warnings = nf::case::compare_hashes(&file.hashes, &lock(&state.arts), &missing);
        warnings.extend(tag_err);
        lock_any(&state.limits).extend(warnings.iter().map(|w| Limit::from_error("Réouverture du cas", w)));
        Ok(OpenedCase { case: file.case, summary, warnings })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn add_folder(app: tauri::AppHandle, folder: String) -> Result<LoadSummary, String> {
    in_background(app, move |state, emit| {
        emit(&format!("Recherche des bases dans {folder}…"), 0, 0);
        let (paths, denied) = run(|| nf::scan_folder_noting(&folder))?;
        let sum = load_with_progress(&state.arts, paths, emit).map(|mut s| {
            s.errors.extend(denied);
            s
        });
        register(&state, "dossier", vec![folder], sum)
    })
    .await
}

#[tauri::command]
async fn add_cache(app: tauri::AppHandle, folder: String) -> Result<LoadSummary, String> {
    in_background(app, move |state, emit| {
        emit(&format!("Lecture du cache {folder}…"), 0, 0);
        let sum = run(|| cache_job(&state.arts, &folder));
        register(&state, "cache", vec![folder], sum)
    })
    .await
}

fn cache_job(arts: &Mutex<Vec<Artifact>>, folder: &str) -> LoadSummary {
    let art = nf::carve_cache_urls(Path::new(folder), None);
    let ok = !art.categories.is_empty();
    lock(arts).push(art);
    LoadSummary {
        loaded: if ok { 1 } else { 0 },
        errors: if ok { vec![] } else { vec!["Aucune URL extraite".into()] },
    }
}

#[tauri::command]
fn clear(state: tauri::State<AppState>) -> Result<(), String> {
    let arts = &state.arts;
    let kwres = &state.kw_results;
    let kwterms = &state.kw_terms;
    let iocres = &state.ioc_results;
    let fxres = &state.fx_results;
    lock_src(&state.sources).clear();
    lock_any(&state.limits).clear();
    lock_any(&state.partial).clear();
    run(move || {
        lock(arts).clear();
        lock_kw(kwres).clear();
        lock_terms(kwterms).clear();
        lock_kw(iocres).clear();
        lock_kw(fxres).clear();
        session::purge();
    })
}

/// Force/corrige le navigateur d'un scellé chargé (index dans la liste).
#[tauri::command]
fn set_browser(state: tauri::State<AppState>, ai: usize, browser: String) -> Result<(), String> {
    let mut a = lock(&state.arts);
    match a.get_mut(ai) {
        Some(art) => {
            art.browser = browser;
            Ok(())
        }
        None => Err("Scelle introuvable".into()),
    }
}

#[tauri::command]
fn overview(state: tauri::State<AppState>) -> Result<Vec<Overview>, String> {
    let arts = &state.arts;
    run(move || {
        let all = lock(arts);
        all
            .iter()
            .map(|a| {
                let (size, modified) = file_meta(&a.path);
                let (version, installed) = nf::source_version_install(&all, a);
                Overview {
                evidence: a.evidence.clone(),
                browser: a.browser.clone(),
                kind: a.kind.clone(),
                sha256: a.sha256.clone(),
                path: a.path.clone(),
                size,
                modified,
                version,
                installed,
                notes: a.notes.clone(),
                categories: a
                    .categories
                    .iter()
                    .map(|c| CatMeta {
                        name: c.name.clone(),
                        count: c.rows.len(),
                    })
                    .collect(),
                }
            })
            .collect()
    })
}

#[tauri::command]
fn category(state: tauri::State<AppState>, ai: usize, ci: usize) -> Result<Option<Category>, String> {
    let arts = &state.arts;
    run(move || {
        lock(arts)
            .get(ai)
            .and_then(|a| a.categories.get(ci))
            .cloned()
    })
}

#[tauri::command]
fn timeline(state: tauri::State<AppState>, noisy: bool) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::TIMELINE_COLUMNS),
            rows: nf::build_timeline(&a, &noisy_set(noisy)),
        }
    })
}

#[tauri::command]
fn domains(state: tauri::State<AppState>, noisy: bool) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::DOMAIN_COLUMNS),
            rows: nf::build_domain_summary(&a, &noisy_set(noisy)),
        }
    })
}

#[tauri::command]
fn search(state: tauri::State<AppState>, term: String) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::SEARCH_COLUMNS),
            rows: nf::search_all(&a, &term),
        }
    })
}

/// Dernière visite du site d'une ligne : (date, page exacte ?). `origin` (artefact, catégorie,
/// ligne) désigne la ligne d'origine quand elle est connue, sinon `path` et `url` suffisent.
#[tauri::command]
fn last_visit(state: tauri::State<AppState>, origin: Option<(usize, usize, usize)>, path: String, url: String) -> Result<Option<(i64, bool)>, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        let row = origin.and_then(|(ai, ci, ri)| a.get(ai)?.categories.get(ci)?.rows.get(ri));
        let site = row.map(nf::row_site).unwrap_or(url);
        nf::last_visit(&a, &path, &site)
    })
}

/// Arborescence Navigateur -> sous-categorie (dont la sous-categorie calculee
/// "Liens signales") pour le volet de navigation.
#[tauri::command]
fn browser_groups(state: tauri::State<AppState>) -> Result<Vec<BrowserGroup>, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        let mut browsers: Vec<String> = Vec::new();
        for art in a.iter() {
            if !browsers.iter().any(|b| b == &art.browser) {
                browsers.push(art.browser.clone());
            }
        }
        let mut groups: Vec<BrowserGroup> = Vec::new();
        for b in &browsers {
            let system = nf::winact::is_winact(b);
            let comm = nf::comms::is_comm(b);
            if nf::p2p::is_p2p(b) || comm || system {
                // P2P / activité Windows : un sous-onglet par artefact (catégorie), Installation d'abord.
                let mut subs: Vec<SubGroup> = Vec::new();
                for (ai, art) in a.iter().enumerate().filter(|(_, x)| &x.browser == b) {
                    for (ci, cat) in art.categories.iter().enumerate() {
                        let item = SubItem {
                            label: art.evidence.clone(),
                            count: cat.rows.len(),
                            kind: "cat".to_string(),
                            ai: Some(ai),
                            ci: Some(ci),
                            browser: None,
                        };
                        match subs.iter_mut().find(|s| s.name == cat.name) {
                            Some(s) => s.items.push(item),
                            None => subs.push(SubGroup { name: cat.name.clone(), items: vec![item], user: None }),
                        }
                    }
                }
                subs.sort_by_key(|s| s.name != nf::p2p::CAT_INSTALL);
                let (version, installed) = if system { (None, None) } else { nf::p2p::version_install(&a, b) };
                groups.push(BrowserGroup { browser: b.clone(), subs, p2p: !system && !comm, comm, system, version, installed });
                continue;
            }
            // Plusieurs comptes Windows pour ce navigateur : un niveau par utilisateur.
            let user = |p: &str| nf::user_of(p).unwrap_or_else(|| "(utilisateur inconnu)".into());
            let mut users: Vec<String> = a.iter().filter(|x| &x.browser == b).map(|x| user(&x.path)).collect();
            users.sort_by_key(|u| u.to_lowercase());
            users.dedup();
            let split: Vec<Option<String>> = if users.len() > 1 { users.into_iter().map(Some).collect() } else { vec![None] };
            let mut subs: Vec<SubGroup> = Vec::new();
            for u in split {
                let mut buckets: Vec<(String, Vec<SubItem>)> = nf::SUBCATEGORY_ORDER
                    .iter()
                    .map(|n| (n.to_string(), Vec::new()))
                    .collect();
                for (ai, art) in a.iter().enumerate() {
                    if &art.browser != b || u.as_ref().is_some_and(|u| u != &user(&art.path)) {
                        continue;
                    }
                    for (ci, cat) in art.categories.iter().enumerate() {
                        let sub = nf::sub_category(&cat.name);
                        if let Some(slot) = buckets.iter_mut().find(|(n, _)| n.as_str() == sub) {
                            slot.1.push(SubItem {
                                label: format!("{} — {}", art.evidence, cat.name),
                                count: cat.rows.len(),
                                kind: "cat".to_string(),
                                ai: Some(ai),
                                ci: Some(ci),
                                browser: None,
                            });
                        }
                    }
                }
                subs.extend(
                    buckets
                        .into_iter()
                        .filter(|(_, v)| !v.is_empty())
                        .map(|(name, items)| SubGroup { name, items, user: u.clone() }),
                );
            }
            let flagged_count = nf::build_flagged(&a, Some(b)).len();
            if flagged_count > 0 {
                subs.push(SubGroup {
                    user: None,
                    name: nf::FLAGGED_SUB.to_string(),
                    items: vec![SubItem {
                        label: format!("Liens signales ({})", flagged_count),
                        count: flagged_count,
                        kind: "flagged".to_string(),
                        ai: None,
                        ci: None,
                        browser: Some(b.clone()),
                    }],
                });
            }
            groups.push(BrowserGroup {
                browser: b.clone(),
                subs,
                p2p: false,
                comm: false,
                system: false,
                version: None,
                installed: None,
            });
        }
        groups
    })
}

/// Vue des liens signales ; `browser = None` = tous navigateurs confondus.
#[tauri::command]
fn flagged(state: tauri::State<AppState>, browser: Option<String>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::FLAGGED_COLUMNS),
            rows: nf::build_flagged(&a, browser.as_deref()),
        }
    })
}

/// Termes de recherche extraits (decodage des requetes dans les URLs).
#[tauri::command]
fn search_terms(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::SEARCH_TERMS_COLUMNS),
            rows: nf::build_search_terms(&a),
        }
    })
}

/// Synthese statistique de l'activite.
#[tauri::command]
fn stats(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::STATS_COLUMNS),
            rows: nf::build_stats(&a),
        }
    })
}

/// Cookies Google Analytics decodes (horodatages __utma / _ga / __utmz).
#[tauri::command]
fn ga_cookies(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::GA_COLUMNS),
            rows: nf::build_ga_cookies(&a),
        }
    })
}

/// Histogramme d'activite (par heure et par jour, UTC).
#[tauri::command]
fn histogram(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::HISTO_COLUMNS),
            rows: nf::build_histogram(&a),
        }
    })
}

/// Services en ligne consultes (cloud, webmail, reseaux sociaux, messageries).
#[tauri::command]
fn online_services(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData {
            columns: cols_vec(nf::ONLINE_COLUMNS),
            rows: nf::build_online_services(&a),
        }
    })
}

/// Éléments d'identité extraits de l'autofill / formulaires.
#[tauri::command]
fn identity(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::IDENTITY_COLUMNS), rows: nf::build_identity(&a) }
    })
}

/// Tous les téléchargements agrégés.
#[tauri::command]
fn downloads(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::DOWNLOADS_COLUMNS), rows: nf::build_downloads(&a) }
    })
}

/// Géolocalisations / adresses recherchées.
#[tauri::command]
fn geolocation(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::GEO_COLUMNS), rows: nf::build_geolocation(&a) }
    })
}

/// VPN / anonymiseurs consultés.
#[tauri::command]
fn vpn(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::VPN_COLUMNS), rows: nf::build_vpn(&a) }
    })
}

#[tauri::command]
fn recovered(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::RECOVERED_COLUMNS), rows: nf::build_recovered(&a) }
    })
}

#[tauri::command]
fn crypto(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::CRYPTO_COLUMNS), rows: nf::build_crypto(&a) }
    })
}

/// Empreinte SHA-256 d'un fichier exporté (traçabilité).
#[tauri::command]
fn sha256_of(path: String) -> Result<String, String> {
    nf::sha256_file(Path::new(&path))
}

#[derive(Deserialize)]
struct KwItem {
    word: String,
    list: String,
}

/// Recherche par listes de mots-cles (chaque mot porte le nom de sa liste).
/// Signature d'une ligne de résultat mot-clé, pour le dédoublonnage.
fn kw_sig(r: &nf::model::Row) -> String {
    let g = |c: &str| r.get(c).map(|x| x.as_search()).unwrap_or_default();
    format!("{}|{}|{}|{}", g("Mot-cle"), g("Navigateur"), g("Categorie"), g("Valeur"))
}

#[tauri::command]
fn keyword_search(state: tauri::State<AppState>, keywords: Vec<KwItem>) -> Result<ViewData, String> {
    let arts = &state.arts;
    let kwres = &state.kw_results;
    let kwterms = &state.kw_terms;
    run(move || {
        let pairs: Vec<(String, String)> =
            keywords.into_iter().map(|k| (k.word, k.list)).collect();
        // Mémorise chaque terme recherché (sans doublon), même sans résultat.
        {
            let mut terms = lock_terms(kwterms);
            for (w, l) in &pairs {
                if !w.trim().is_empty() && !terms.iter().any(|(tw, tl)| tw == w && tl == l) {
                    terms.push((w.clone(), l.clone()));
                }
            }
        }
        let a = lock(arts);
        let rows = nf::search_keywords(&a, &pairs);
        // Accumule dans la session (sans doublon) pour la vue Résultats.
        {
            let mut acc = lock_kw(kwres);
            let mut seen: std::collections::HashSet<String> =
                acc.iter().map(kw_sig).collect();
            for r in &rows {
                if seen.insert(kw_sig(r)) {
                    acc.push(r.clone());
                }
            }
        }
        ViewData { columns: cols_vec(nf::SEARCH_KW_COLUMNS), rows }
    })
}

/// Construit les lignes de la vue Résultats : toutes les correspondances
/// accumulées, puis une ligne « (aucun résultat) » pour chaque terme recherché
/// qui n'a produit aucune correspondance — ainsi tous les mots-clés recherchés
/// et leur résultat sont visibles.
fn build_kw_view_rows(
    hits: &[nf::model::Row],
    terms: &[(String, String)],
) -> Vec<nf::model::Row> {
    use nf::model::Cell;
    let mut rows: Vec<nf::model::Row> = hits.to_vec();
    let matched: std::collections::HashSet<String> = hits
        .iter()
        .map(|r| {
            r.get("Mot-cle")
                .map(|x| x.as_search().to_lowercase())
                .unwrap_or_default()
        })
        .collect();
    for (w, l) in terms {
        if !matched.contains(&w.to_lowercase()) {
            let mut rr = nf::model::Row::new();
            rr.set("Mot-cle", Cell::text(w.clone()));
            rr.set("Liste", Cell::text(l.clone()));
            rr.set("Navigateur", Cell::text(String::new()));
            rr.set("Categorie", Cell::text(String::new()));
            rr.set("Colonne", Cell::text(String::new()));
            rr.set("Valeur", Cell::text("(aucun résultat)".to_string()));
            rows.push(rr);
        }
    }
    rows
}

/// Vue Résultats : correspondances accumulées + termes sans résultat.
#[tauri::command]
fn kw_results_view(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let kwres = &state.kw_results;
    let kwterms = &state.kw_terms;
    run(move || {
        let hits = lock_kw(kwres).clone();
        let terms = lock_terms(kwterms).clone();
        ViewData {
            columns: cols_vec(nf::SEARCH_KW_COLUMNS),
            rows: build_kw_view_rows(&hits, &terms),
        }
    })
}

/// Charge une liste de surveillance (IOC) depuis un fichier texte, recherche
/// les correspondances dans les sources, les conserve et les renvoie.
#[tauri::command]
fn ioc_load(state: tauri::State<AppState>, path: String) -> Result<NotedView, String> {
    let arts = &state.arts;
    let iocres = &state.ioc_results;
    let st: &AppState = &state;
    run(move || -> Result<NotedView, String> {
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let iocs = nf::parse_iocs(&text);
        let a = lock(arts);
        let (rows, cut) = nf::build_ioc_matches_capped(&a, &iocs, nf::IOC_MAX_MATCHES);
        let text = format!("arrêt à {} correspondances, résultat partiel", nf::IOC_MAX_MATCHES);
        let limits = if cut { vec![Limit::new("Liste de surveillance (IOC)", &label_of(&path), &text)] } else { vec![] };
        lock_any(&st.partial).insert("ioc", limits);
        *lock_kw(iocres) = rows.clone();
        Ok(NotedView { view: ViewData { columns: cols_vec(nf::IOC_COLUMNS), rows }, note: partial_note(st, "ioc") })
    })?
}

/// Vue dont le résultat peut être partiel : `note` s'affiche en bandeau.
#[derive(Serialize)]
struct NotedView {
    #[serde(flatten)]
    view: ViewData,
    note: Option<String>,
}

/// Vue Résultats : correspondances de la liste de surveillance chargée.
#[tauri::command]
fn ioc_results_view(state: tauri::State<AppState>) -> Result<NotedView, String> {
    let iocres = &state.ioc_results;
    let note = partial_note(&state, "ioc");
    run(move || NotedView {
        view: ViewData { columns: cols_vec(nf::IOC_COLUMNS), rows: lock_kw(iocres).clone() },
        note,
    })
}

/// Nombre d'éléments de chaque entrée de la colonne Résultats, affiché entre
/// parenthèses dans le panneau de gauche. Calculé en un seul appel.
#[tauri::command]
fn results_counts(
    state: tauri::State<AppState>,
) -> Result<std::collections::BTreeMap<String, usize>, String> {
    let arts = &state.arts;
    let iocres = &state.ioc_results;
    let fxres = &state.fx_results;
    let extra = app_limits(&state);
    run(move || {
        let a = lock(arts);
        let mut m: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
        m.insert("identity".to_string(), nf::build_identity(&a).len());
        m.insert("downloads".to_string(), nf::build_downloads(&a).len());
        m.insert("geolocation".to_string(), nf::build_geolocation(&a).len());
        m.insert("vpn".to_string(), nf::build_vpn(&a).len());
        m.insert("recovered".to_string(), nf::build_recovered(&a).len());
        m.insert("crypto".to_string(), nf::build_crypto(&a).len());
        m.insert("sync".to_string(), nf::build_sync_accounts(&a).len());
        m.insert("extensions".to_string(), nf::build_extensions(&a).len());
        m.insert("syncdevices".to_string(), nf::build_sync_devices(&a).len());
        m.insert("cast".to_string(), nf::build_cast_devices(&a).len());
        m.insert("topdomains".to_string(), nf::build_top_domains(&a).len());
        m.insert("sessions".to_string(), nf::build_sessions(&a).len());
        m.insert("vssvanished".to_string(), nf::build_vss_vanished(&a).len());
        m.insert("darkweb".to_string(), nf::build_darkweb(&a).len());
        m.insert("opentabs".to_string(), nf::build_open_tabs(&a).len());
        m.insert("opentabs_live".to_string(), nf::build_still_open_tabs(&a).len());
        m.insert("uploads".to_string(), nf::uploads::build_uploads(&a).len());
        m.insert("p2p".to_string(), nf::p2p::build_p2p(&a).len());
        m.insert("comms".to_string(), nf::comms::build_comms(&a).len());
        for (k, _, _, _) in nf::social::SOCIAL_APPS {
            m.insert(format!("social_{k}"), nf::social::build_social_app(&a, k).len());
        }
        for (k, _, _) in nf::MERGED_VIEWS {
            m.insert(format!("merged_{k}"), nf::build_merged(&a, k).map_or(0, |v| v.1.len()));
        }
        m.insert("medias".to_string(), nf::build_viewed_media(&a).len());
        for r in nf::build_online_services(&a) {
            let k = match r.get("Type").map(|c| c.as_search()).as_deref() {
                Some("Reseau social") | Some("Messagerie") => "social",
                Some("Stockage cloud") => "cloud",
                _ => continue,
            };
            *m.entry(k.to_string()).or_insert(0) += 1;
        }
        // Pattern of life : nombre total d'évènements horaires (somme des cases).
        let heat = nf::build_heatmap(&a, "UTC");
        let mut ev = 0usize;
        for r in &heat {
            for c in nf::HEATMAP_COLUMNS.iter().skip(1) {
                ev += r.get(c).and_then(|x| x.int_val()).unwrap_or(0).max(0) as usize;
            }
        }
        m.insert("heatmap".to_string(), ev);
        m.insert("limits".to_string(), nf::build_limits(&a, &extra).len());
        m.insert("ioc".to_string(), lock_kw(iocres).len());
        m.insert("fxpasswords".to_string(), lock_kw(fxres).len());
        for (browser, path, _) in chromium_sources(&a) {
            let n = nf::read_chromium_logins(&path).map(|v| v.len()).unwrap_or(0);
            *m.entry(format!("chr:{browser}")).or_insert(0) += n;
        }
        m
    })
}

/// Colonnes de la vue « Mots de passe Firefox ».
const FX_COLUMNS: &[&str] = &["Navigateur", "URL", "Identifiant", "Mot de passe", "Source (chemin)"];

/// Déchiffre les identifiants Firefox d'un dossier de profil explicite, ou à
/// défaut des profils des sources Firefox déjà chargées. `master_password` peut
/// être vide. Lecture seule sur copie.
#[tauri::command]
fn firefox_passwords(
    state: tauri::State<AppState>,
    master_password: String,
    dir: Option<String>,
) -> Result<NotedView, String> {
    let arts = &state.arts;
    let st: &AppState = &state;
    run(move || -> Result<NotedView, String> {
        use nf::model::Cell;
        let mut dirs: Vec<(String, std::path::PathBuf)> = Vec::new();
        if let Some(d) = dir {
            dirs.push((d.clone(), std::path::PathBuf::from(d)));
        } else {
            let a = lock(arts);
            for art in a.iter() {
                if nf::is_firefox_family(&art.browser) {
                    if let Some(p) = std::path::Path::new(&art.path).parent() {
                        let pb = p.to_path_buf();
                        if !dirs.iter().any(|(_, d)| *d == pb) {
                            dirs.push((art.evidence.clone(), pb));
                        }
                    }
                }
            }
        }
        if dirs.is_empty() {
            return Err("Aucun profil Firefox chargé. Chargez une source Firefox, ou indiquez un dossier de profil contenant key4.db et logins.json.".into());
        }
        let mut rows: Vec<Row> = Vec::new();
        let (creds, failed) = nf::decrypt_profiles(&dirs, &master_password);
        for (d, c) in creds {
            let mut r = Row::new();
            r.set("Navigateur", Cell::text("Firefox".to_string()));
            r.set("URL", Cell::text(c.url));
            r.set("Identifiant", Cell::text(c.username));
            r.set("Mot de passe", Cell::text(c.password));
            r.set("Source (chemin)", Cell::text(d.display().to_string()));
            r.set("_chemin", Cell::text(d.display().to_string()));
            rows.push(r);
        }
        let err = failed.iter().map(|l| format!("{} — {} : {}", l.source, l.element, l.text)).collect::<Vec<_>>().join(" ; ");
        store_fx(st, &rows, failed);
        if rows.is_empty() && !err.is_empty() {
            return Err(err);
        }
        Ok(NotedView { view: ViewData { columns: cols_vec(FX_COLUMNS), rows }, note: partial_note(st, "fx") })
    })?
}

/// Colonnes de la vue « Mots de passe Chromium ».
const CHR_COLUMNS: &[&str] = &[
    "Navigateur",
    "URL",
    "Identifiant",
    "Mot de passe",
    "Statut",
    "Créé",
    "Dernière utilisation",
    "Source (chemin)",
];

/// Bases Login Data Chromium des artefacts chargés : (navigateur, fichier).
/// Bases Login Data : (navigateur, chemin, source).
fn chromium_sources(arts: &[nf::Artifact]) -> Vec<(String, std::path::PathBuf, String)> {
    let mut out: Vec<(String, std::path::PathBuf, String)> = Vec::new();
    for art in arts {
        let p = std::path::Path::new(&art.path);
        let is_login = p
            .file_name()
            .map(|n| {
                let n = n.to_string_lossy();
                n.eq_ignore_ascii_case("Login Data") || n.eq_ignore_ascii_case("Login Data For Account")
            })
            .unwrap_or(false);
        if is_login && !art.browser.to_lowercase().contains("firefox") {
            let label = if art.browser.trim().is_empty() { "Chromium".to_string() } else { art.browser.clone() };
            if !out.iter().any(|(_, q, _)| q == p) {
                out.push((label, p.to_path_buf(), art.evidence.clone()));
            }
        }
    }
    out
}

/// Identifiants Chromium. Les mots de passe sont déchiffrés avec le compte
/// Windows courant (DPAPI + AES-GCM) quand la base est sur ce poste ; sinon,
/// la colonne montre l'état du champ (chiffré, app-bound v20…).
#[tauri::command]
fn chromium_passwords(state: tauri::State<AppState>) -> Result<NotedView, String> {
    let arts = &state.arts;
    let st: &AppState = &state;
    run(move || -> Result<NotedView, String> {
        let sources = chromium_sources(&lock(arts));
        if sources.is_empty() {
            return Err("Aucune base Login Data Chromium chargée.".into());
        }
        let (rows, failed, _) = chromium_rows(&sources);
        let err = failed.iter().map(|l| format!("{} : {}", l.element, l.text)).collect::<Vec<_>>().join(" ; ");
        lock_any(&st.partial).insert("chr", failed);
        if rows.is_empty() && !err.is_empty() {
            return Err(err);
        }
        Ok(NotedView { view: ViewData { columns: cols_vec(CHR_COLUMNS), rows }, note: partial_note(st, "chr") })
    })?
}

/// Lignes « Mots de passe Chromium » (métadonnées) et erreurs par base.
/// Comptage des identifiants Chromium pour la mention au rapport.
#[derive(Default)]
struct ChrSummary {
    total: usize,
    decrypted: usize,
    app_bound: usize,
}

fn chromium_rows(sources: &[(String, std::path::PathBuf, String)]) -> (Vec<Row>, Vec<Limit>, ChrSummary) {
    use nf::model::Cell;
    {
        let mut rows: Vec<Row> = Vec::new();
        let mut failed: Vec<Limit> = Vec::new();
        let mut sum = ChrSummary::default();
        for (browser, path, evidence) in sources {
            let element = format!("Mots de passe {browser}");
            match nf::read_chromium_logins(path) {
                Ok(list) => {
                    let n = list.iter().filter(|c| c.password.is_none() && c.state != "vide").count();
                    if n > 0 {
                        failed.push(Limit::new(evidence, &element, &format!("{n} mot(s) de passe non déchiffré(s) sur {}", list.len())));
                    }
                    for c in list {
                        sum.total += 1;
                        sum.decrypted += c.password.is_some() as usize;
                        sum.app_bound += c.app_bound as usize;
                        let statut = if c.password.is_some() {
                            "Déchiffré"
                        } else if c.app_bound {
                            "App-bound (v20) — non déchiffrable"
                        } else {
                            "Chiffré"
                        };
                        let mut r = Row::new();
                        r.set("Navigateur", Cell::text(browser.clone()));
                        r.set("URL", Cell::text(c.url));
                        r.set("Identifiant", Cell::text(c.username));
                        // Mot de passe déchiffré sur ce poste si possible, sinon état du champ.
                        r.set("Mot de passe", Cell::text(c.password.clone().unwrap_or_else(|| c.state.clone())));
                        r.set("Statut", Cell::text(statut));
                        r.set("Créé", Cell::opt_time(c.created_ms));
                        r.set("Dernière utilisation", Cell::opt_time(c.last_used_ms));
                        r.set("Source (chemin)", Cell::text(path.display().to_string()));
                        r.set("_chemin", Cell::text(path.display().to_string()));
                        rows.push(r);
                    }
                }
                Err(e) => failed.push(Limit::new(evidence, &element, &format!("identifiants non lus : {e}"))),
            }
        }
        (rows, failed, sum)
    }
}

/// Sections du rapport que seule l'application connaît : mots de passe
/// (Firefox déchiffrés, métadonnées Chromium) et recherches par mots-clés.
fn report_extras(
    a: &[Artifact],
    fx: &[Row],
    kw_hits: &[Row],
    kw_terms: &[(String, String)],
    o: &nf::ReportOptions,
) -> (Vec<nf::report::Section>, Vec<Limit>) {
    use nf::report::Section;
    let mut v = Vec::new();
    let mut limits = Vec::new();
    if o.include_passwords {
        v.push(Section::new("fxpw", "Mots de passe Firefox (dechiffres)", FX_COLUMNS, fx.to_vec(),
            "Identifiants dechiffres depuis key4.db + logins.json (copie de travail)."));
        let (chr_rows, failed, s) = chromium_rows(&chromium_sources(a));
        limits = failed;
        let chr_note = if s.app_bound > 0 {
            format!(
                "Mots de passe dechiffres avec le compte Windows courant (DPAPI) quand la source est sur ce poste. \
                 {} identifiant(s) sur {} dechiffre(s). {} protege(s) par app-bound (Chrome / Edge >= 127, prefixe v20) : \
                 la cle est liee au service d'elevation du navigateur, non recuperable depuis une image ; ces entrees sont listees avec l'etat du champ.",
                s.decrypted, s.total, s.app_bound
            )
        } else {
            "Mots de passe dechiffres avec le compte Windows courant (DPAPI) quand la source est sur ce poste ; sinon etat du champ.".to_string()
        };
        v.push(Section::new("chrpw", "Identifiants Chromium", CHR_COLUMNS, chr_rows, &chr_note));
    }
    if o.include_kwresults && !kw_terms.is_empty() {
        v.push(Section::new("kw", "Recherches par mots-cles", nf::SEARCH_KW_COLUMNS,
            build_kw_view_rows(kw_hits, kw_terms), ""));
    }
    (v, limits)
}

#[tauri::command]
fn sync_accounts(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::SYNC_COLUMNS), rows: nf::build_sync_accounts(&a) }
    })
}

#[tauri::command]
fn sync_devices(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::SYNC_DEVICE_COLUMNS), rows: nf::build_sync_devices(&a) }
    })
}

#[tauri::command]
fn cast_devices(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::CAST_COLUMNS), rows: nf::build_cast_devices(&a) }
    })
}

/// Tout ce que l'outil n'a pas pu lire, ou a lu en partie.
#[tauri::command]
fn limits_view(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    let extra = app_limits(&state);
    run(move || ViewData { columns: cols_vec(nf::LIMITS_COLUMNS), rows: nf::build_limits(&lock(arts), &extra) })
}

#[tauri::command]
fn vss_vanished(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::VSS_VANISHED_COLUMNS), rows: nf::build_vss_vanished(&a) }
    })
}

#[tauri::command]
fn browsing_sessions(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::SESSIONS_COLUMNS), rows: nf::build_sessions(&a) }
    })
}

#[tauri::command]
fn top_domains(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::TOP_DOMAIN_COLUMNS), rows: nf::build_top_domains(&a) }
    })
}

#[tauri::command]
fn open_tabs(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::OPEN_TABS_COLUMNS), rows: nf::build_open_tabs(&a) }
    })
}

#[tauri::command]
fn darkweb(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::DARKWEB_COLUMNS), rows: nf::build_darkweb(&a) }
    })
}

#[tauri::command]
fn extensions(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::EXT_COLUMNS), rows: nf::build_extensions(&a) }
    })
}

/// Envois de fichiers (uploads) établis ou probables.
#[tauri::command]
fn uploads_view(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || ViewData { columns: cols_vec(nf::uploads::UPLOADS_COLUMNS), rows: nf::uploads::build_uploads(&lock(arts)) })
}

/// Logiciels P2P : une ligne par élément, tous logiciels confondus.
#[tauri::command]
fn p2p_view(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || ViewData { columns: cols_vec(nf::p2p::P2P_COLUMNS), rows: nf::p2p::build_p2p(&lock(arts)) })
}

/// Logiciels de communication : une ligne par compte (activité, volumes).
#[tauri::command]
fn comms_view(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || ViewData { columns: cols_vec(nf::comms::COMMS_COLUMNS), rows: nf::comms::build_comms(&lock(arts)) })
}

/// Réseau social / messagerie : éléments d'une application (`nf::social::SOCIAL_APPS`).
#[tauri::command]
fn social_view(state: tauri::State<AppState>, app: String) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || ViewData { columns: cols_vec(nf::social::SOCIAL_COLUMNS), rows: nf::social::build_social_app(&lock(arts), &app) })
}

/// Vue fusionnée (`nf::MERGED_VIEWS`) : une catégorie de toutes les sources.
#[tauri::command]
fn merged_view(state: tauri::State<AppState>, key: String) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        nf::build_merged(&a, &key).map(|(columns, rows)| ViewData { columns, rows }).ok_or_else(|| "Vue inconnue".to_string())
    })?
}

#[tauri::command]
fn still_open_tabs(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::OPEN_TABS_COLUMNS), rows: nf::build_still_open_tabs(&a) }
    })
}

#[tauri::command]
fn quit(app: tauri::AppHandle) {
    app.exit(0);
}

#[tauri::command]
fn heatmap(state: tauri::State<AppState>, tz: String) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::HEATMAP_COLUMNS), rows: nf::build_heatmap(&a, &tz) }
    })
}

// --- Marquage / annotation d'investigation ---------------------------------

#[tauri::command]
fn set_tag(state: tauri::State<AppState>, entry: TagEntry) -> Result<(), String> {
    let mut t = lock_tags(&state.tags);
    if let Some(e) = t.iter_mut().find(|e| e.sig == entry.sig) {
        *e = entry;
    } else {
        t.push(entry);
    }
    Ok(())
}

#[tauri::command]
fn remove_tag(state: tauri::State<AppState>, sig: String) -> Result<(), String> {
    lock_tags(&state.tags).retain(|e| e.sig != sig);
    Ok(())
}

/// Marquage par lot (multi-selection).
#[tauri::command]
fn set_tags(state: tauri::State<AppState>, entries: Vec<TagEntry>) -> Result<(), String> {
    let mut t = lock_tags(&state.tags);
    for entry in entries {
        if let Some(e) = t.iter_mut().find(|e| e.sig == entry.sig) {
            *e = entry;
        } else {
            t.push(entry);
        }
    }
    Ok(())
}

#[tauri::command]
fn remove_tags(state: tauri::State<AppState>, sigs: Vec<String>) -> Result<(), String> {
    lock_tags(&state.tags).retain(|e| !sigs.contains(&e.sig));
    Ok(())
}

#[tauri::command]
fn list_tags(state: tauri::State<AppState>) -> Result<Vec<TagEntry>, String> {
    Ok(lock_tags(&state.tags).clone())
}

#[tauri::command]
fn save_tags(state: tauri::State<AppState>, path: String) -> Result<(), String> {
    let t = lock_tags(&state.tags);
    let json = serde_json::to_string_pretty(&*t).map_err(|e| e.to_string())?;
    std::fs::write(&path, json).map_err(|e| e.to_string())
}

#[tauri::command]
fn load_tags(state: tauri::State<AppState>, path: String) -> Result<Vec<TagEntry>, String> {
    let data = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let loaded: Vec<TagEntry> = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    let mut t = lock_tags(&state.tags);
    *t = loaded.clone();
    Ok(loaded)
}

// --- Auto-detection des profils de navigateurs (machine locale, Windows) ---

fn exists_push(out: &mut Vec<String>, p: std::path::PathBuf) {
    if p.is_file() {
        out.push(p.to_string_lossy().to_string());
    }
}

fn chromium_profile_files(out: &mut Vec<String>, profile: &Path) {
    for f in [
        "History", "Cookies", "Web Data", "Login Data", "Login Data For Account", "Bookmarks", "Shortcuts", "Extension Cookies", "Collections/collectionsSQLite",
        "Top Sites", "Favicons", "Preferences", "Network Action Predictor",
    ] {
        exists_push(out, profile.join(f));
    }
    // Chromium recent : cookies dans Network/
    exists_push(out, profile.join("Network").join("Cookies"));
    dir_files_push(out, &profile.join("Sessions"));
    // IndexedDB des applications web : un dossier LevelDB par origine.
    for e in std::fs::read_dir(profile.join("IndexedDB")).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().ends_with(".indexeddb.leveldb") {
            exists_push(out, e.path().join("CURRENT"));
        }
    }
}

/// Fichiers d'un dossier de sessions (derniers onglets ouverts).
fn dir_files_push(out: &mut Vec<String>, dir: &Path) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        exists_push(out, e.path());
    }
}

fn scan_chromium_root(out: &mut Vec<String>, root: &Path) {
    if !root.is_dir() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(root) {
        for e in rd.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let name = p.file_name().and_then(|x| x.to_str()).unwrap_or("");
            if name == "Default" || name.starts_with("Profile ") || p.join("History").is_file() {
                chromium_profile_files(out, &p);
            }
        }
    }
}

fn autodetect_paths() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let l = Path::new(&local);
        scan_chromium_root(out.as_mut(), &l.join("Google").join("Chrome").join("User Data"));
        scan_chromium_root(out.as_mut(), &l.join("Microsoft").join("Edge").join("User Data"));
        scan_chromium_root(
            out.as_mut(),
            &l.join("BraveSoftware").join("Brave-Browser").join("User Data"),
        );
        scan_chromium_root(out.as_mut(), &l.join("Vivaldi").join("User Data"));
        exists_push(
            &mut out,
            l.join("Microsoft").join("Windows").join("WebCache").join("WebCacheV01.dat"),
        );
    }
    if let Ok(roaming) = std::env::var("APPDATA") {
        let r = Path::new(&roaming);
        chromium_profile_files(&mut out, &r.join("Opera Software").join("Opera Stable"));
        // Firefox et ses dérivés (LibreWolf, Waterfox, Floorp, Zen).
        for (root, _) in nf::e01::FIREFOX_ROOTS {
            let Ok(rd) = std::fs::read_dir(r.join(root)) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    for f in [
                        "places.sqlite", "cookies.sqlite", "formhistory.sqlite", "logins.json",
                        "favicons.sqlite", "sessionstore.jsonlz4", "permissions.sqlite", "content-prefs.sqlite",
                        "SiteSecurityServiceState.txt", "SiteSecurityServiceState.bin",
                    ] {
                        exists_push(&mut out, p.join(f));
                    }
                    dir_files_push(&mut out, &p.join("sessionstore-backups"));
                    for o in std::fs::read_dir(p.join("storage").join("default")).into_iter().flatten().flatten() {
                        for f in std::fs::read_dir(o.path().join("idb")).into_iter().flatten().flatten() {
                            if f.path().extension().is_some_and(|x| x == "sqlite") {
                                exists_push(&mut out, f.path());
                            }
                        }
                    }
                }
            }
        }
    }
    // Tor Browser (portable) aux emplacements habituels du profil utilisateur.
    if let Ok(home) = std::env::var("USERPROFILE") {
        let h = Path::new(&home);
        for sub in ["Desktop", "Downloads", "Documents", "OneDrive/Desktop", "OneDrive/Bureau", "AppData/Local"] {
            let Ok(rd) = std::fs::read_dir(h.join(sub)) else { continue };
            for e in rd.flatten() {
                let tor = e.path();
                if !tor.is_dir() || !nf::e01::is_tor_dir(&e.file_name().to_string_lossy()) {
                    continue;
                }
                let prof = tor.join(nf::e01::TOR_PROFILE);
                for f in ["places.sqlite", "cookies.sqlite", "formhistory.sqlite", "logins.json", "favicons.sqlite", "sessionstore.jsonlz4", "permissions.sqlite", "content-prefs.sqlite", "SiteSecurityServiceState.txt", "SiteSecurityServiceState.bin"] {
                    exists_push(&mut out, prof.join(f));
                }
                dir_files_push(&mut out, &prof.join("sessionstore-backups"));
                for f in nf::e01::TOR_FILES {
                    exists_push(&mut out, tor.join(nf::e01::TOR_DATA).join(f));
                }
            }
        }
    }
    // Origine des fichiers téléchargés de l'utilisateur courant (flux Zone.Identifier).
    if let Ok(home) = std::env::var("USERPROFILE") {
        let mut found = Vec::new();
        for sub in ["Downloads", "Desktop", "Documents"] {
            found.extend(nf::zone::collect_local(&Path::new(&home).join(sub), 200_000));
        }
        if let Ok(p) = session::scratch(&format!("navforensics_poste_local{}", nf::zone::ZONE_SUFFIX)) {
            if !found.is_empty() && nf::zone::write_tsv(&p, &found).is_ok() {
                out.push(p.to_string_lossy().to_string());
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

#[tauri::command]
async fn autodetect(app: tauri::AppHandle) -> Result<LoadSummary, String> {
    in_background(app, |state, emit| {
        emit("Recherche des profils de navigateurs et de l'origine des téléchargements…", 0, 0);
        let mut paths = run(autodetect_paths)?;
        // Logiciels P2P : fichiers copiés (avec leur date) depuis Users et Program Files,
        // puis registre de la machine (HKCU, HKLM\SOFTWARE, HKLM\SYSTEM) en lecture seule.
        emit("Recherche des logiciels P2P (fichiers et registre)…", 0, 0);
        let tmp = session::scratch("navforensics_p2p")?;
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\";
        let mut found = Vec::new();
        nf::p2p::collect(&mut nf::deepscan::LocalDir(drive.clone().into()), &tmp, &mut found);
        // Activité Windows : ActivitiesCache.db est souvent verrouillée en live, ignorée alors.
        nf::winact::collect(&mut nf::deepscan::LocalDir(drive.into()), &tmp, &mut found);
        paths.extend(found.iter().map(|p| p.to_string_lossy().into_owned()));
        let reg = nf::p2p::live_registry();
        let n_reg = reg.len();
        lock(&state.arts).extend(reg);
        let sum = if paths.is_empty() && n_reg == 0 {
            Ok(LoadSummary {
                loaded: 0,
                errors: vec![
                    "Aucun profil de navigateur detecte sur cette machine (ou profils \
                     verrouilles : fermez les navigateurs et reessayez)."
                        .into(),
                ],
            })
        } else {
            load_with_progress(&state.arts, paths, emit).map(|s| LoadSummary { loaded: s.loaded + n_reg, ..s })
        };
        register(&state, "auto", vec![], sum)
    })
    .await
}

#[tauri::command]
fn version() -> Result<String, String> {
    Ok(env!("CARGO_PKG_VERSION").to_string())
}

/// Extrait les images/vidéos d'un dossier de cache (ou profil) pour la galerie.
#[tauri::command]
fn cache_media(folder: String) -> Result<Vec<nf::MediaItem>, String> {
    run(move || {
        nf::carve_cache_media(Path::new(&folder), nf::MEDIA_MAX_ITEMS, nf::MEDIA_MAX_BYTES)
    })
}

/// Exporte un média (base64) vers un fichier choisi.
#[tauri::command]
fn save_media(path: String, data: String) -> Result<(), String> {
    let bytes = nf::b64_decode(&data);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())
}

/// Extrait les pages HTML en cache (code source décompressé + ressources liées).
#[tauri::command]
fn cache_html(folder: String) -> Result<Vec<nf::HtmlItem>, String> {
    run(move || nf::carve_cache_html(Path::new(&folder), nf::HTML_MAX_ITEMS))
}

fn tags_to_rows(tags: &[TagEntry]) -> Vec<Row> {
    tags.iter()
        .map(|t| {
            let mut rr = Row::new();
            rr.set("Marqueur", Cell::text(t.label.clone()));
            rr.set("Navigateur", Cell::text(t.browser.clone()));
            rr.set("Source (chemin)", Cell::text(t.path.clone()));
            rr.set("Date fichier", t.modified.map(Cell::Time).unwrap_or(Cell::Null));
            rr.set("Taille", t.size.map(Cell::Int).unwrap_or(Cell::Null));
            rr.set("Element", Cell::text(t.summary.clone()));
            rr.set("Note", Cell::text(t.note.clone()));
            rr.set("Marque le", Cell::text(t.when.clone()));
            rr.set("_couleur", Cell::text(t.color.clone())); // valeur cachee (non affichee)
            rr.set("_contexte", Cell::text(t.context.clone())); // vue d'origine (cachee)
            rr
        })
        .collect()
}

fn write_table(
    path: &str,
    columns: &[String],
    rows: &[Row],
    tz: &str,
    format: &str,
    sheet: &str,
) -> Result<(), String> {
    if format == "xlsx" {
        nf::report::export_xlsx(path, columns, rows, tz, sheet)
    } else {
        nf::report::export_csv(path, columns, rows, tz)
    }
}

/// Exporte tous les artefacts chargés dans une base SQLite unique (schéma relationnel).
#[tauri::command]
fn export_sqlite(
    state: tauri::State<AppState>,
    path: String,
    tz: String,
    noisy: bool,
    options: Option<nf::ReportOptions>,
) -> Result<nf::SqliteStats, String> {
    let arts = &state.arts;
    let sections = chosen_sections(&state, options);
    run(move || -> Result<nf::SqliteStats, String> {
        let a = lock(arts);
        let (secs, limits) = sections(&a);
        nf::export_sqlite(&a, Path::new(&path), &tz, &noisy_set(noisy), &secs, &limits)
    })?
}

/// Sections des résultats cochés (vues de synthèse, résultats, mots de passe,
/// mots-clés), calculées sur les artefacts au moment de l'export.
fn chosen_sections(
    state: &AppState,
    options: Option<nf::ReportOptions>,
) -> impl Fn(&[Artifact]) -> (Vec<nf::report::Section>, Vec<Row>) + Send + use<> {
    let fx_rows = lock_kw(&state.fx_results).clone();
    let kw_hits = lock_kw(&state.kw_results).clone();
    let kw_terms = lock_terms(&state.kw_terms).clone();
    let app = app_limits(state);
    move |a: &[Artifact]| {
        let mut limits = app.clone();
        let Some(mut o) = options.clone() else { return (vec![], nf::build_limits(a, &limits)) };
        let (extra, failed) = report_extras(a, &fx_rows, &kw_hits, &kw_terms, &o);
        o.extra_sections = extra;
        limits.extend(failed);
        (nf::report::export_sections(a, &o), nf::build_limits(a, &limits))
    }
}

/// Classeur XLSX : une feuille par résultat coché.
#[tauri::command]
fn export_results_xlsx(state: tauri::State<AppState>, path: String, tz: String, options: nf::ReportOptions) -> Result<usize, String> {
    let arts = &state.arts;
    let sections = chosen_sections(&state, Some(options));
    run(move || -> Result<usize, String> {
        let (secs, _) = sections(&lock(arts));
        nf::report::export_xlsx_sections(&path, &secs, &tz)?;
        Ok(secs.len())
    })?
}

/// Résultats supplémentaires proposés dans le choix des exports : (clé, titre).
#[tauri::command]
fn export_view_choices() -> Vec<(String, String)> {
    nf::report::view_choices()
}

/// Images et vidéos consultées (URL d'historique au format média).
#[tauri::command]
fn viewed_media(state: tauri::State<AppState>) -> Result<ViewData, String> {
    let arts = &state.arts;
    run(move || {
        let a = lock(arts);
        ViewData { columns: cols_vec(nf::MEDIA_VIEW_COLUMNS), rows: nf::build_viewed_media(&a) }
    })
}

/// Vignettes : médias d'un dossier de cache associés aux URL de l'historique.
#[tauri::command]
fn media_thumbnails(folder: String, urls: Vec<String>) -> Result<Vec<nf::ThumbItem>, String> {
    let wanted: std::collections::HashSet<String> = urls.into_iter().collect();
    run(move || nf::carve_cache_thumbs(Path::new(&folder), &wanted, 2 * 1024 * 1024))
}

#[tauri::command]
fn export_category(
    state: tauri::State<AppState>,
    ai: usize,
    ci: usize,
    path: String,
    tz: String,
    format: String,
) -> Result<(), String> {
    let arts = &state.arts;
    run(move || -> Result<(), String> {
        let a = lock(arts);
        let cat = a
            .get(ai)
            .and_then(|x| x.categories.get(ci))
            .ok_or("Categorie introuvable")?;
        write_table(&path, &cat.columns, &cat.rows, &tz, &format, &cat.name)
    })?
}

/// Chronologie complète (cookies, autofill, formulaires compris) au format Timesketch.
#[tauri::command]
fn export_timesketch(state: tauri::State<AppState>, path: String) -> Result<usize, String> {
    let arts = &state.arts;
    run(move || nf::report::export_timesketch(&path, &nf::build_timeline(&lock(arts), &noisy_set(true))))?
}

#[tauri::command]
fn export_view(
    state: tauri::State<AppState>,
    view: String,
    term: Option<String>,
    noisy: bool,
    path: String,
    tz: String,
    format: String,
) -> Result<(), String> {
    let arts = &state.arts;
    let kwres = &state.kw_results;
    let kwterms = &state.kw_terms;
    let iocres = &state.ioc_results;
    let fxres = &state.fx_results;
    let extra = app_limits(&state);
    run(move || -> Result<(), String> {
        let a = lock(arts);
        let (columns, rows, sheet) = match view.as_str() {
            "timeline" => (
                cols_vec(nf::TIMELINE_COLUMNS),
                nf::build_timeline(&a, &noisy_set(noisy)),
                "Timeline",
            ),
            "domains" => (
                cols_vec(nf::DOMAIN_COLUMNS),
                nf::build_domain_summary(&a, &noisy_set(noisy)),
                "Domaines",
            ),
            "search" => (
                cols_vec(nf::SEARCH_COLUMNS),
                nf::search_all(&a, &term.clone().unwrap_or_default()),
                "Recherche",
            ),
            "flagged" => (
                cols_vec(nf::FLAGGED_COLUMNS),
                nf::build_flagged(&a, term.as_deref()),
                "Liens signales",
            ),
            "search_terms" => (
                cols_vec(nf::SEARCH_TERMS_COLUMNS),
                nf::build_search_terms(&a),
                "Termes recherches",
            ),
            "stats" => (
                cols_vec(nf::STATS_COLUMNS),
                nf::build_stats(&a),
                "Statistiques",
            ),
            "ga" => (
                cols_vec(nf::GA_COLUMNS),
                nf::build_ga_cookies(&a),
                "Cookies GA",
            ),
            "histogram" => (
                cols_vec(nf::HISTO_COLUMNS),
                nf::build_histogram(&a),
                "Histogramme",
            ),
            "online" => (
                cols_vec(nf::ONLINE_COLUMNS),
                nf::build_online_services(&a),
                "Services en ligne",
            ),
            "identity" => (cols_vec(nf::IDENTITY_COLUMNS), nf::build_identity(&a), "Identite"),
            "downloads" => (cols_vec(nf::DOWNLOADS_COLUMNS), nf::build_downloads(&a), "Telechargements"),
            "geolocation" => (cols_vec(nf::GEO_COLUMNS), nf::build_geolocation(&a), "Geolocalisations"),
            "vpn" => (cols_vec(nf::VPN_COLUMNS), nf::build_vpn(&a), "VPN"),
            "recovered" => (cols_vec(nf::RECOVERED_COLUMNS), nf::build_recovered(&a), "Recuperes"),
            "crypto" => (cols_vec(nf::CRYPTO_COLUMNS), nf::build_crypto(&a), "Crypto-actifs"),
            "kwresults" => {
                let hits = lock_kw(kwres).clone();
                let terms = lock_terms(kwterms).clone();
                (
                    cols_vec(nf::SEARCH_KW_COLUMNS),
                    build_kw_view_rows(&hits, &terms),
                    "Recherches mots-cles",
                )
            }
            "ioc" => (cols_vec(nf::IOC_COLUMNS), lock_kw(iocres).clone(), "Correspondances IOC"),
            "fxpasswords" => (cols_vec(FX_COLUMNS), lock_kw(fxres).clone(), "Mots de passe Firefox"),
            "sync" => (cols_vec(nf::SYNC_COLUMNS), nf::build_sync_accounts(&a), "Comptes sync"),
            "extensions" => (cols_vec(nf::EXT_COLUMNS), nf::build_extensions(&a), "Extensions"),
            "syncdevices" => (cols_vec(nf::SYNC_DEVICE_COLUMNS), nf::build_sync_devices(&a), "Appareils synchronises"),
            "cast" => (cols_vec(nf::CAST_COLUMNS), nf::build_cast_devices(&a), "Appareils Cast"),
            "topdomains" => (cols_vec(nf::TOP_DOMAIN_COLUMNS), nf::build_top_domains(&a), "Top domaines"),
            "sessions" => (cols_vec(nf::SESSIONS_COLUMNS), nf::build_sessions(&a), "Sessions de navigation"),
            "limits" => (cols_vec(nf::LIMITS_COLUMNS), nf::build_limits(&a, &extra), "Limites rencontrees"),
            "vssvanished" => (cols_vec(nf::VSS_VANISHED_COLUMNS), nf::build_vss_vanished(&a), "Disparu depuis un cliche VSS"),
            "darkweb" => (cols_vec(nf::DARKWEB_COLUMNS), nf::build_darkweb(&a), "Dark web"),
            "opentabs" => (cols_vec(nf::OPEN_TABS_COLUMNS), nf::build_open_tabs(&a), "Derniers onglets ouverts"),
            "opentabs_live" => (cols_vec(nf::OPEN_TABS_COLUMNS), nf::build_still_open_tabs(&a), "Onglets encore ouverts"),
            "uploads" => (cols_vec(nf::uploads::UPLOADS_COLUMNS), nf::uploads::build_uploads(&a), "Envois de fichiers"),
            "p2p" => (cols_vec(nf::p2p::P2P_COLUMNS), nf::p2p::build_p2p(&a), "Logiciels P2P"),
            "comms" => (cols_vec(nf::comms::COMMS_COLUMNS), nf::comms::build_comms(&a), "Logiciels de communication"),
            "social" => {
                let key = term.clone().unwrap_or_default();
                let name = nf::social::SOCIAL_APPS.iter().find(|a| a.0 == key).map_or("Reseau social", |a| a.1);
                (cols_vec(nf::social::SOCIAL_COLUMNS), nf::social::build_social_app(&a, &key), name)
            }
            "merged" => {
                let key = term.clone().unwrap_or_default();
                let (c, r) = nf::build_merged(&a, &key).ok_or("Vue inconnue")?;
                let title = nf::MERGED_VIEWS.iter().find(|v| v.0 == key).map_or("Vue", |v| v.1);
                (c, r, title)
            }
            "heatmap" => (cols_vec(nf::HEATMAP_COLUMNS), nf::build_heatmap(&a, &tz), "Pattern of life"),
            _ => return Err("Vue inconnue".into()),
        };
        write_table(&path, &columns, &rows, &tz, &format, sheet)
    })?
}

/// Reconstruit des `Row` moteur à partir des éléments d'identité
/// sélectionnés côté interface (map colonne → texte affiché). La vue
/// Identité ne contient que des chaînes, donc la conversion est fidèle.
fn picks_to_rows(picks: Vec<std::collections::HashMap<String, String>>) -> Vec<nf::model::Row> {
    picks
        .into_iter()
        .map(|m| {
            let mut r = nf::model::Row::new();
            for (k, v) in m {
                if !v.is_empty() {
                    r.set(&k, nf::model::Cell::text(&v));
                }
            }
            r
        })
        .collect()
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn export_report(
    state: tauri::State<AppState>,
    path: String,
    tz: String,
    noisy: bool,
    case: CaseInfo,
    mut options: nf::ReportOptions,
    identity_pick: Vec<std::collections::HashMap<String, String>>,
) -> Result<(), String> {
    let arts = &state.arts;
    let tag_rows = tags_to_rows(&lock_tags(&state.tags));
    let picks = picks_to_rows(identity_pick);
    let ioc_rows = lock_kw(&state.ioc_results).clone();
    let fx_rows = lock_kw(&state.fx_results).clone();
    let kw_hits = lock_kw(&state.kw_results).clone();
    let kw_terms = lock_terms(&state.kw_terms).clone();
    let limits = app_limits(&state);
    run(move || -> Result<(), String> {
        let a = lock(arts);
        let (extra, failed) = report_extras(&a, &fx_rows, &kw_hits, &kw_terms, &options);
        options.extra_sections = extra;
        options.extra_limits = limits;
        options.extra_limits.extend(failed);
        let tl = nf::build_timeline(&a, &noisy_set(noisy));
        let dom = nf::build_domain_summary(&a, &noisy_set(noisy));
        let tags = if tag_rows.is_empty() {
            None
        } else {
            Some(tag_rows.as_slice())
        };
        let pick = if picks.is_empty() {
            None
        } else {
            Some(picks.as_slice())
        };
        let iocs = if ioc_rows.is_empty() {
            None
        } else {
            Some(ioc_rows.as_slice())
        };
        nf::report::build_html_report(
            &path,
            &case,
            &a,
            &tz,
            Some(&tl),
            Some(&dom),
            tags,
            pick,
            iocs,
            &options,
        )
    })?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn export_report_pdf(
    state: tauri::State<AppState>,
    path: String,
    tz: String,
    noisy: bool,
    case: CaseInfo,
    mut options: nf::ReportOptions,
    identity_pick: Vec<std::collections::HashMap<String, String>>,
) -> Result<(), String> {
    let arts = &state.arts;
    let tag_rows = tags_to_rows(&lock_tags(&state.tags));
    let picks = picks_to_rows(identity_pick);
    let ioc_rows = lock_kw(&state.ioc_results).clone();
    let fx_rows = lock_kw(&state.fx_results).clone();
    let kw_hits = lock_kw(&state.kw_results).clone();
    let kw_terms = lock_terms(&state.kw_terms).clone();
    let limits = app_limits(&state);
    run(move || -> Result<(), String> {
        let a = lock(arts);
        let (extra, failed) = report_extras(&a, &fx_rows, &kw_hits, &kw_terms, &options);
        options.extra_sections = extra;
        options.extra_limits = limits;
        options.extra_limits.extend(failed);
        let tl = nf::build_timeline(&a, &noisy_set(noisy));
        let dom = nf::build_domain_summary(&a, &noisy_set(noisy));
        let tags = if tag_rows.is_empty() {
            None
        } else {
            Some(tag_rows.as_slice())
        };
        let pick = if picks.is_empty() {
            None
        } else {
            Some(picks.as_slice())
        };
        let iocs = if ioc_rows.is_empty() {
            None
        } else {
            Some(ioc_rows.as_slice())
        };
        nf::pdf::build_pdf_report(
            &path,
            &case,
            &a,
            &tz,
            Some(&tl),
            Some(&dom),
            tags,
            pick,
            iocs,
            &options,
        )
    })?
}

/// Journalise toute panique rattrapable dans %TEMP%/navforensics-panic.log.
/// (Un debordement de pile n'est PAS rattrapable et n'apparaitra pas ici ; il
/// est traite par la grosse pile du thread de travail ci-dessus.)
fn init_panic_log() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let path = std::env::temp_dir().join("navforensics-panic.log");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            use std::io::Write;
            let _ = writeln!(f, "[NavForensics] {}", info);
        }
        previous(info);
    }));
}

fn main() {
    init_panic_log();
    session::purge();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(AppState::default())
        .invoke_handler(tauri::generate_handler![
            cancel_load,
            path_is_dir,
            add_paths,
            add_folder,
            add_cache,
            clear,
            overview,
            set_browser,
            category,
            timeline,
            domains,
            search,
            browser_groups,
            flagged,
            search_terms,
            stats,
            ga_cookies,
            histogram,
            online_services,
            keyword_search,
            last_visit,
            identity,
            downloads,
            geolocation,
            vpn,
            recovered,
            crypto,
            kw_results_view,
            ioc_load,
            ioc_results_view,
            firefox_passwords,
            chromium_passwords,
            export_sqlite,
            export_timesketch,
            viewed_media,
            media_thumbnails,
            results_counts,
            sync_accounts,
            sync_devices,
            cast_devices,
            top_domains,
            browsing_sessions,
            vss_vanished,
            limits_view,
            darkweb,
            open_tabs,
            add_source,
            list_sources,
            save_case,
            open_case,
            extensions,
            still_open_tabs,
            merged_view,
            social_view,
            uploads_view,
            p2p_view,
            comms_view,
            export_results_xlsx,
            export_view_choices,
            quit,
            heatmap,
            load_e01,
            sha256_of,
            set_tag,
            set_tags,
            remove_tag,
            remove_tags,
            list_tags,
            save_tags,
            load_tags,
            autodetect,
            version,
            cache_media,
            save_media,
            cache_html,
            export_category,
            export_view,
            export_report,
            export_report_pdf
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de NavForensics");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erreurs_de_chargement_conservees() {
        let st = AppState::default();
        let sum = LoadSummary { loaded: 1, errors: vec!["History : base verrouillée".into()] };
        register(&st, "dossier", vec!["D:/scelle/profil".into()], Ok(sum)).ok().unwrap();
        assert!(register(&st, "e01", vec!["D:/b.E01".into()], Err("Image E01 illisible : x".into())).is_err());
        let l = app_limits(&st);
        assert_eq!(l[0], Limit::new("profil", "History", "base verrouillée"));
        assert_eq!(l[1].source, "b.E01");
        assert_eq!(lock_src(&st.sources).len(), 2, "une source illisible reste au cas : son échec reparaît à la réouverture");
        assert!(register(&st, "e01", vec!["D:/b.E01".into()], Err("Image E01 illisible : x".into())).is_err());
        assert_eq!(lock_src(&st.sources).len(), 2, "un nouvel essai n'inscrit pas la source deux fois");
        register(&st, "auto", vec![], Ok(LoadSummary { loaded: 0, errors: vec![] })).ok().unwrap();
        assert_eq!(lock_src(&st.sources).len(), 2, "rien trouvé, rien en échec : rien à rejouer");
    }

    #[test]
    fn chargement_annule_ne_laisse_pas_de_limite() {
        let st = AppState::default();
        lock_any(&st.limits).push(Limit::new("a", "b", "c"));
        let r = guarded(&st, || {
            lock_any(&st.limits).push(Limit::new("x", "y", "z"));
            nf::cancel::request();
            Ok(())
        });
        assert!(r.is_err());
        assert_eq!(app_limits(&st).len(), 1);
    }

    #[test]
    fn essai_firefox_remplace_lignes_et_echecs_ensemble() {
        let st = AppState::default();
        let fail = |s: &str| vec![Limit::new(s, "Mots de passe Firefox (p)", "identifiants non déchiffrés")];
        let state = |st: &AppState| (lock_kw(&st.fx_results).len(), app_limits(st).len());
        store_fx(&st, &[], fail("S1 / places.sqlite"));
        assert_eq!(state(&st), (0, 1));
        // Même profil ouvert ensuite par « choisir un dossier » : l'échec ne vaut plus.
        store_fx(&st, &[Row::new()], vec![]);
        assert_eq!(state(&st), (1, 0));
        // Mot de passe mal saisi : le résultat obtenu reste, sans échec contradictoire.
        store_fx(&st, &[], fail("S1 / places.sqlite"));
        assert_eq!(state(&st), (1, 0));
    }

    #[test]
    fn bandeau_des_resultats_partiels() {
        let st = AppState::default();
        assert_eq!(partial_note(&st, "fx"), None);
        lock_any(&st.partial).insert("fx", (0..7).map(|i| Limit::new("S1", &format!("p{i}"), "échec")).collect());
        let n = partial_note(&st, "fx").unwrap();
        assert!(n.contains("S1 — p0 : échec") && n.contains("et 2 autre(s)") && !n.contains("p5"), "{n}");
        assert_eq!(app_limits(&st).len(), 7);
    }
}
