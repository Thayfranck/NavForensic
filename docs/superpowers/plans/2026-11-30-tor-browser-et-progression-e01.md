# Tor Browser, Tor dissimulé, liens .onion, cas multi-sources, progression — Plan d'implémentation

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** (A) Exploiter Tor Browser. (B) Afficher une progression avec message pendant le chargement d'une image. (C) Retrouver un dossier Tor dissimulé (renommé ou déplacé) n'importe où dans le volume, puis l'analyser. (D) Retrouver les liens .onion, en clair ou dissimulés, dans tous les fichiers du volume. (E) Enregistrer et rouvrir un cas, et lui ajouter une ou plusieurs sources (dont plusieurs images E01 à la fois) nommées comme des scellés.

**Architecture :**
- **(A)** Tor Browser est un Firefox ESR : on réutilise les parseurs Firefox. Le nouveau module `tor.rs` parse `state` et `torrc`.
- **(B)** `load_e01` est une commande Tauri **synchrone**, donc exécutée sur le thread principal, ce qui fige la WebView : c'est la cause du « planté ». Elle devient `async`, l'extraction appelle un callback de progression, le backend émet `load-progress` et l'UI affiche une modale.
- **(C) et (D)** reposent sur le même parcours récursif du volume (`deepscan.rs`, « analyse approfondie »). Il passe par un trait `VolumeFs` implémenté pour NTFS, ext4, FAT et un dossier local ; ce dernier sert aux tests et aux sources « dossier ». Chaque fichier est confronté aux signatures Tor, qui combinent des regex sur le chemin et sur le contenu. Son texte est extrait (`doctext.rs` : zip/OOXML/ODF, PDF, UTF-16) puis passé à `onion.rs`, qui normalise les obfuscations et valide la somme de contrôle des adresses v3.
- **(E)** Le module `case.rs` définit le fichier `.nfcase` en JSON (infos du cas, sources, tags, empreintes). Le backend tient la liste des sources ajoutées. Rouvrir un cas rejoue ses sources.

**Tech Stack :** Rust (crate `navforensics-engine`, Tauri 2), React/TypeScript (`src/App.tsx`), `@tauri-apps/api/event`.

**Spec :** pas de document séparé. Demandes utilisateur du 2026-11-30 : (1) « ajoute l'exploitation du navigateur tor, de même quand une grosse image charge, on ne sait pas si le logiciel la charge ou qu'il est planté, implante une progression de chargement avec un message » ; (2) « une regex pour retrouver un dossier tor dissimulé et procéder à son analyse, une regex également pour retrouver des liens onion dissimulé ou non à l'intérieur de documents, […] la possibilité d'ajouter une ou des sources supplémentaires à un cas ». Choix de l'utilisateur : cas enregistrable **et** ajout de plusieurs images d'un coup ; recherche des documents sur **tout le volume** de l'image.

## Global Constraints

- Lecture seule sur copie. Aucun fichier de preuve n'est modifié.
- Libellés exacts :
  - navigateur `"Tor Browser"` ;
  - catégories `"Activite Tor (state)"`, `"Configuration Tor (torrc)"`, `"Emplacements Tor"`, `"Liens .onion (documents)"` (sans accents, comme les catégories existantes) ;
  - artefact de l'analyse approfondie : navigateur `"Analyse approfondie"`, type `"Volume complet"`.
- Événement Tauri `"load-progress"`, avec le payload `{ message: string, done: number, total: number }` ; `total == 0` signifie progression indéterminée.
- Dépendances :
  - une seule nouvelle crate, `sha3 = "0.10"` (RustCrypto, même famille que `sha2`, pour la somme de contrôle .onion v3) ;
  - `zip = { version = "2", default-features = false, features = ["deflate"] }` passe en dépendance directe (déjà présent dans `Cargo.lock` via `rust_xlsxwriter`) ;
  - aucune dépendance npm.
- Plafonds de l'analyse approfondie :
  - fichier lu entier : ≤ `DEEP_MAX_BYTES = 32 MiB` (au-delà, ignoré et compté) ;
  - membre de zip : ≤ 32 MiB, au plus `ZIP_MAX_MEMBERS = 2000`, un seul niveau d'imbrication ;
  - profondeur d'arborescence ≤ 64.
- Exclusions de l'analyse approfondie (chemin relatif au volume, insensible à la casse) :
  - dossiers : `Windows`, `Program Files`, `Program Files (x86)`, `ProgramData/Microsoft`, `System Volume Information`, `proc`, `sys`, `system` (racine ext4) ;
  - extensions : `exe dll sys mui cat msi cab jpg jpeg png gif bmp ico webp heic tif tiff mp3 mp4 m4a avi mkv mov wmv wav flac ogg iso vmdk vhd vhdx pf etl evtx` ;
  - fichiers `pagefile.sys`, `hiberfil.sys`, `swapfile.sys`.
  - La corbeille (`$Recycle.Bin`) **n'est pas** exclue. Les signatures Tor sur les noms (`tor.exe`…) sont testées **avant** l'exclusion par extension.
- Fichier de cas : extension `.nfcase`, JSON, champ `"format": 1`.
- Textes UI en français. Version `2.13.0`.
- Hors périmètre : bouton Annuler ; ROT13 et autres chiffrements ; OCR d'images ; archives 7z/rar ; volumes APFS/F2FS ; texte PDF découpé entre opérateurs `Tj`.

## Review Focus

1. **Faux positifs .onion** : les longues chaînes base32 aléatoires (hashes, clés, journaux) sont nombreuses sur un disque. Une adresse sans suffixe `.onion`, ou reconstituée à partir de morceaux, n'est retenue que si sa somme de contrôle v3 est valide. Test : `pas_de_faux_positif_base32` (Task 9).
2. **Adresse coupée par la mise en forme Word** : une adresse peut être découpée entre deux balises `<w:t>`. Elle doit être retrouvée. Test : `docx_adresse_coupee_entre_runs` (Task 10).
3. **Fichier `state` qui n'est pas celui de Tor** : il doit être ignoré. La détection exige l'en-tête `# Tor state file`. Test : `detect_ignore_state_non_tor` (Task 2).
4. **Cas rouvert alors qu'une source a été déplacée ou modifiée** : les autres sources se chargent, un avertissement nomme la source absente ou dont l'empreinte a changé, et la source reste inscrite dans le cas. Test : `comparer_empreintes_signale_absente_et_modifiee` (Task 12).
5. **Fichier corrompu ou démesuré** (zip tronqué, bombe zip, PDF cassé) : il ne doit jamais provoquer de plantage ni lire au-delà des plafonds. Tests : `zip_corrompu_sans_panique` et `membre_au_dela_du_plafond_ignore` (Task 10).

---

## Partie A — Tor Browser

### Task 1 : Reconnaître « Tor Browser » (chemin **et** contenu)

**Files:**
- Modify: `engine/src/lib.rs` (`refine_browser`, `load_artifact`, `browser_tests`)
- Modify: `engine/src/profiles.rs:58`, `:424` (comparaisons `browser == "Firefox"`)
- Modify: `src/App.tsx:456` (liste des navigateurs), `src/App.tsx:~585` (aide des chemins)
- Test: `engine/src/lib.rs` (`browser_tests`), `engine/tests/ioc_profiles.rs`

**Interfaces:**
- Produces: `pub const TOR_BROWSER: &str = "Tor Browser";`
- Produces: `pub fn is_firefox_family(browser: &str) -> bool`, vrai pour `"Firefox"` et `TOR_BROWSER`.
- Produces: `pub fn is_tor_prefs(text: &str) -> bool`, vrai si `TOR_PREFS_RE = (?i)user_pref\("(?:extensions\.torlauncher|extensions\.torbutton|torbrowser\.)` trouve une correspondance.
- Produces: `refine_browser("Firefox", p)` renvoie `TOR_BROWSER` si le chemin normalisé (minuscules, `\` → `/`) contient `torbrowser`, `tor browser` ou `tor-browser`. Ensuite, dans `load_artifact`, un artefact `firefox_*` dont le `prefs.js` voisin vérifie `is_tor_prefs` devient `TOR_BROWSER`. C'est ce qui reconnaît un dossier Tor **renommé**.

- [x] **Step 1 : tests en échec.** Dans `refine_real_browser` :

```rust
assert_eq!(refine_browser("Firefox", "C:\\Users\\x\\Desktop\\Tor Browser\\Browser\\TorBrowser\\Data\\Browser\\profile.default\\places.sqlite"), "Tor Browser");
assert_eq!(refine_browser("Firefox", "/home/x/tor-browser/Browser/TorBrowser/Data/Browser/profile.default/places.sqlite"), "Tor Browser");
assert_eq!(refine_browser("Firefox", "/Users/x/Library/Application Support/TorBrowser-Data/Browser/abc.default/places.sqlite"), "Tor Browser");
assert_eq!(refine_browser("Firefox", "C:/Users/x/AppData/Roaming/Mozilla/Firefox/Profiles/a.default/places.sqlite"), "Firefox");
assert_eq!(refine_browser(CHROMIUM, "D:/Tor Browser/History"), CHROMIUM);
```

Ajouter dans `engine/tests/ioc_profiles.rs` :
- `extensions_tor_browser` : `build_extensions` sur un artefact `"Tor Browser"` muni d'un `extensions.json` (contenu du test Firefox existant) n'est pas vide.
- `tor_renomme_reconnu_par_prefs` : dans un tempdir `compta/2019/` (aucun « tor » dans le chemin), copier une `places.sqlite` créée par rusqlite avec la table `moz_places` et un `prefs.js` contenant `user_pref("extensions.torlauncher.prompt_at_startup", false);`. Vérifier que `nf::load_artifact(..).browser == "Tor Browser"`. Le même dossier avec un `prefs.js` Firefox ordinaire doit donner `"Firefox"`.

- [x] **Step 2 :** `cargo test -p navforensics-engine`. Attendu : les nouveaux tests échouent.
- [x] **Step 3 : implémenter.** Remplacer les deux `browser == "Firefox"` de `profiles.rs` par `crate::is_firefox_family(&browser)`. Dans `App.tsx`, ajouter `"Tor Browser"` à la liste et l'entrée d'aide `{ b: "Tor Browser", win: "<installation>\\Tor Browser\\Browser\\TorBrowser\\Data\\Browser\\profile.default (+ Data\\Tor\\state, torrc)", other: "Linux : tor-browser/Browser/TorBrowser/Data/… · macOS : ~/Library/Application Support/TorBrowser-Data" }`.
- [x] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [x] **Step 5 :** `git commit -m "feat(tor): reconnaissance de Tor Browser par chemin et par prefs.js"`

### Task 2 : Parser `state` et `torrc` de Tor

**Files:**
- Create: `engine/src/tor.rs`
- Modify: `engine/src/lib.rs` (`pub mod tor;`, `detect`, `labels`, `load_artifact`, `browser_version_install`), `engine/src/views.rs` (`timeline_cfg`, `TIMELINE_CORE`)
- Test: `engine/tests/tor.rs`

**Interfaces:**
- Produces: `pub fn tor_state(path: &Path) -> Result<Vec<Category>, String>`, qui renvoie la catégorie `"Activite Tor (state)"` avec les colonnes `["Element","Valeur","Date"]`.
- Produces: `pub fn tor_torrc(path: &Path) -> Result<Vec<Category>, String>`, qui renvoie la catégorie `"Configuration Tor (torrc)"` avec les colonnes `["Directive","Valeur"]`.
- Produces: `pub fn is_tor_state(head: &[u8]) -> bool` (commence par `# Tor state file`) et `pub fn is_torrc_text(text: &str) -> bool`. Ce dernier exige au moins 2 correspondances de `TORRC_RE = (?im)^\s*(?:SocksPort|ControlPort|DataDirectory|HiddenServiceDir|ClientOnionAuthDir|UseBridges|Bridge|ClientTransportPlugin)\s+\S`. Les deux sont réutilisés en Task 8.
- Produces: genres `detect` `"tor_state"` (nom quelconque + `is_tor_state`) et `"tor_torrc"` (nom `torrc*` + `is_torrc_text`). Leurs libellés sont `TOR_BROWSER` / `"Tor state"` / `"torrc"`.

Lignes de `state` (dates UTC au format `YYYY-MM-DD HH:MM:SS` ou `YYYY-MM-DDTHH:MM:SS`) :

| Ligne | Element | Valeur | Date |
|---|---|---|---|
| `LastWritten <date>` | `Derniere ecriture (dernier usage de Tor)` | `""` | date |
| `TorVersion <v>` | `Version Tor` | `<v>` | — |
| `Guard … nickname=N rsa_id=R sampled_on=S [confirmed_on=C] …` | `Noeud de garde` | `N (R)` | `C`, sinon `S` |
| `TransportProxy …` | `Transport (pont)` | reste de la ligne | — |

Pour `torrc`, on ignore les lignes vides et les commentaires `#` ; Directive = premier mot, Valeur = reste de la ligne.

- [ ] **Step 1 : tests en échec** (`engine/tests/tor.rs`, fichiers créés dans `tempfile::tempdir()`, sous `Tor Browser/Browser/TorBrowser/Data/Tor/`) :

```rust
const STATE: &str = "# Tor state file last generated on 2026-11-02 10:22:33 local time\n# Other times below are in UTC\n\nGuard in=default rsa_id=AAAABBBB nickname=relayX sampled_on=2026-10-01T12:00:00 sampled_idx=0 listed=1 confirmed_on=2026-10-03T08:00:00 confirmed_idx=0\nGuard in=default rsa_id=CCCCDDDD nickname=relayY sampled_on=2026-10-05T09:30:00 listed=1\nTorVersion Tor 0.4.8.13\nLastWritten 2026-11-02 09:22:33\nTotalBuildTimes 120\n";
// state_lignes_et_dates : browser "Tor Browser", kind "Tor state", 4 lignes ; "Derniere ecriture…" datée 1_793_611_353_000 ms ;
//   relayX datée du confirmed_on, relayY du sampled_on ; "Version Tor" == "Tor 0.4.8.13"
// torrc_directives : "# c\nUseBridges 1\nBridge obfs4 1.2.3.4:443 FP cert=x iat-mode=0\n\n" -> 2 lignes, ("Bridge", "obfs4 1.2.3.4:443 FP cert=x iat-mode=0")
// detect_ignore_state_non_tor : fichier "state" contenant {"a":1} -> detect == None ; STATE -> Some("tor_state")
// timeline_inclut_activite_tor : build_timeline(.., TIMELINE_CORE) contient Type "Activite Tor" à 1_793_611_353_000
// version_tor_via_tbb_version_json : Browser/tbb_version.json {"version":"14.0.3"} -> browser_version_install(<profil>/places.sqlite).0 == Some("14.0.3")
```

- [ ] **Step 2 :** `cargo test -p navforensics-engine --test tor`. Attendu : échec.
- [ ] **Step 3 : implémenter.** Ne pas ajouter les genres Tor à `carve_target`. Dans `browser_version_install`, remonter jusqu'à 6 dossiers parents pour trouver `tbb_version.json` ou `Browser/tbb_version.json` (clé `"version"`) ; cette version prime sur celle de `compatibility.ini`. Dans `views.rs`, ajouter `"Activite Tor (state)" => Some(("Activite Tor", "Date", vec!["Element", "Valeur"]))` et `"Activite Tor"` à `TIMELINE_CORE`. Si `App.tsx` liste les types en dur (`grep -n "Saisie omnibox" src/App.tsx`), l'y ajouter aussi.
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(tor): parsing de state et torrc, version tbb, chronologie"`

### Task 3 : Tor aux emplacements habituels (E01, FAT, détection auto)

**Files:**
- Modify: `engine/src/e01.rs` (`extract_volume`, `extract_fat`), `src-tauri/src/main.rs` (`autodetect_paths` ~l.1115)
- Test: `engine/src/e01.rs` (`tests`)

**Interfaces:**
- Produces: `fn is_tor_dir(name: &str) -> bool`, vrai si le nom en minuscules commence par `tor browser` ou `tor-browser`, ou vaut `torbrowser`.
- Produces: `const TOR_PROFILE: &str = "Browser/TorBrowser/Data/Browser/profile.default";`, `const TOR_DATA: &str = "Browser/TorBrowser/Data/Tor";`, `const TOR_FILES: &[&str] = &["state", "torrc", "torrc-defaults"];`.

Comportement :
- **NTFS.** Dossiers parcourus : pour chaque utilisateur, `Desktop`, `Downloads`, `Documents`, `OneDrive/Desktop`, `OneDrive/Bureau`, `AppData/Local` ; pour le volume, la racine, `Program Files` et `Program Files (x86)`. On garde leurs sous-dossiers qui vérifient `is_tor_dir`. Destination : `out/<user|_racine>/<dossier Tor>/Browser/TorBrowser/Data/…`. Copier aussi `Browser/tbb_version.json`, sans l'ajouter à `extracted`.
- **FAT.** Un dossier qui contient un `state` vérifiant `is_tor_state`, ou un `torrc*`, copie les `TOR_FILES` présents.
- **Détection auto locale.** Même parcours sous `%USERPROFILE%`, avec `exists_push`.
- Les emplacements cachés ailleurs relèvent de la Task 8.

- [x] **Step 1 : test en échec** `is_tor_dir_variantes` : vrais pour `["Tor Browser", "tor browser (2)", "Tor-Browser_fr", "TorBrowser"]`, faux pour `["Torrent", "Tor", "Browser", "Mozilla"]`.
- [x] **Step 2 :** `cargo test -p navforensics-engine is_tor_dir`. Attendu : échec de compilation.
- [x] **Step 3 :** implémenter `extract_tor_ntfs(fs, out, extracted)` (appelée depuis `extract_volume`), compléter `extract_fat` et `autodetect_paths`.
- [x] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
> Réalisé le 2026-12-05 sur la partie NTFS seulement : le profil Firefox du dossier Tor est extrait. Non faits : copie de `state`/`torrc`/`tbb_version.json` (inutiles sans la Task 2), FAT (déjà couvert, le parcours récursif trouve `places.sqlite`), détection auto locale.

- [x] **Step 5 :** `git commit -m "feat(tor): extraction de Tor Browser depuis E01/FAT et détection auto"`

---

## Partie B — Progression du chargement

### Task 4 : Callback de progression dans l'extraction

**Files:** Modify: `engine/src/e01.rs`. Test : module `tests` du même fichier.

**Interfaces:**
- Produces: `pub fn extract_browser_files_with(image_path: &str, out_dir: &Path, progress: &dyn Fn(&str)) -> R<Vec<PathBuf>>`. `extract_browser_files` devient un appel avec `&|_| {}`.
- Messages, dans l'ordre et au texte près :
  1. `"Ouverture de l'image…"`
  2. `"Recherche des partitions…"`
  3. `"Volume NTFS {i}/{n} — utilisateur « {user} »…"`, `"Volume ext4 {i}/{n} (Android)…"`, `"Volume FAT {i}/{n}…"`
  4. `"{k} fichier(s) de navigateur extrait(s)."`

- [ ] **Step 1 : test en échec** `progression_signale_ouverture_meme_en_erreur` : un fichier `x.E01` contenant `b"pas une image"` donne `Err`, et le premier message reçu (collecté dans un `RefCell<Vec<String>>`) vaut `"Ouverture de l'image…"`.
- [ ] **Step 2 :** `cargo test -p navforensics-engine progression_signale`. Attendu : échec de compilation.
- [ ] **Step 3 :** faire passer `progress: &dyn Fn(&str)` aux fonctions `extract_*`.
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(e01): callback de progression pendant l'extraction"`

### Task 5 : Commandes asynchrones et événement `load-progress`

**Files:** Modify: `src-tauri/src/main.rs` (`load_e01` ~l.235, `load_into` ~l.202).

**Interfaces:**
- Produces: `#[derive(Clone, Serialize)] struct LoadProgress { message: String, done: u32, total: u32 }`, émis sous le nom `"load-progress"` avec `tauri::Emitter::emit`. Les erreurs d'émission sont ignorées.
- Produces: `fn emitter(app: &tauri::AppHandle) -> impl Fn(&str, u32, u32) + '_`. Elle est réutilisée en Tasks 11 et 12.
- Produces: `fn load_into_with(arts: &mut Vec<Artifact>, paths: Vec<String>, scelle: Option<&str>, on: &dyn Fn(usize, usize, &str)) -> LoadSummary`. Si `scelle` vaut `Some(s)`, l'évidence devient `"{s} / {label_for(p)}"`. `load_into(a, p)` devient `load_into_with(a, p, None, &|_, _, _| {})`.
- Produces: `async fn load_e01(app: tauri::AppHandle, path: String) -> Result<LoadSummary, String>`, qui exécute le travail dans `tauri::async_runtime::spawn_blocking` puis `run(...)`. Le nom d'invocation et les arguments restent ceux d'aujourd'hui.
- Pendant l'extraction, les messages partent avec `done = total = 0`. Pendant l'analyse, le message est `"Analyse {i}/{n} : {fichier}"`.

- [ ] **Step 1 :** implémenter. C'est de la plomberie Tauri : elle est vérifiée par la compilation et en Task 6.
- [ ] **Step 2 :** `cargo build` dans `src-tauri` et `cargo test --workspace`. Attendu : compilation sans nouvel avertissement, tests verts.
- [ ] **Step 3 :** `git commit -m "feat(e01): load_e01 asynchrone, émission de load-progress"`

### Task 6 : Modale de progression

**Files:** Modify: `src/App.tsx` (`loadE01` ~l.1324, modales ~l.2770), `src/styles.css` (près de `.overlay`, l.203).

**Interfaces:**
- Produces: `async function withProgress<T>(title: string, job: () => Promise<T>): Promise<T>` dans `App`. Elle ouvre la modale, s'abonne avec `listen("load-progress")`, lance `job`, puis dans un `finally` se désabonne et ferme la modale. Elle est réutilisée en Task 13.
- État : `progress: { title: string; message: string; done: number; total: number; start: number } | null`.

Modale : `<div className="overlay busy" role="dialog" aria-live="polite">`, sans fermeture au clic. Elle contient :
- le titre ;
- un `.spinner` en CSS, sans animation si `prefers-reduced-motion` ;
- le message courant ;
- `<progress value={done} max={total}>` si `total > 0`, sinon `<progress>` sans valeur (indéterminée) ;
- `Temps écoulé : mm:ss`, mis à jour chaque seconde par un `setInterval` ;
- la ligne `Une grosse image peut prendre plusieurs minutes ; le compteur prouve que le traitement continue.`

Le résumé ou l'erreur ne s'affiche qu'après la fermeture de la modale.

- [ ] **Step 1 :** implémenter, avec `loadE01` qui passe par `withProgress("Chargement de l'image…", …)`.
- [ ] **Step 2 :** `npx tsc --noEmit`. Attendu : aucune erreur.
- [ ] **Step 3 :** `npm run tauri dev`, puis « 💽 Image E01 » sur une grosse image. Attendu : le spinner tourne, le compteur avance, les messages « Volume NTFS… » défilent, puis la barre se remplit pendant « Analyse i/n ». Un clic sur le fond ne ferme rien.
- [ ] **Step 4 :** charger un `.E01` qui est un texte renommé. Attendu : la modale disparaît, puis la boîte d'erreur s'affiche.
- [ ] **Step 5 :** `git commit -m "feat(ui): fenêtre de progression du chargement"`

---

## Partie C — Analyse approfondie : Tor dissimulé

### Task 7 : Parcours générique de volume (`VolumeFs`)

**Files:**
- Create: `engine/src/deepscan.rs`
- Modify: `engine/src/e01.rs` (adaptateurs NTFS, ext4 et FAT, lecture plafonnée), `engine/src/lib.rs` (`pub mod deepscan;`)
- Test: `engine/src/deepscan.rs` (`tests`)

**Interfaces:**
- Produces, dans `deepscan.rs` :

```rust
pub struct FsEntry { pub name: String, pub is_dir: bool, pub size: u64 }
pub trait VolumeFs {
    fn list(&mut self, rel: &str) -> Vec<FsEntry>;                 // rel : "" = racine, séparateur "/"
    fn read(&mut self, rel: &str, cap: u64) -> Option<Vec<u8>>;    // None si absent ou size > cap (ne lit rien)
}
pub struct LocalDir(pub PathBuf);                                  // impl VolumeFs, pour dossiers et tests
pub fn walk(fs: &mut dyn VolumeFs, visit: &mut dyn FnMut(&mut dyn VolumeFs, &str, &FsEntry), progress: &dyn Fn(&str));
pub fn is_excluded(rel: &str) -> bool;                             // dossiers et noms des Global Constraints
pub const DEEP_MAX_BYTES: u64 = 32 * 1024 * 1024;
```

- `walk` est un parcours en profondeur, limité à une profondeur de 64. Il ne descend pas dans les dossiers qui vérifient `is_excluded`. Il appelle `visit` pour **chaque fichier**, y compris ceux dont l'extension est exclue, car les signatures Tor sur les noms passent avant cette exclusion. Tous les 500 fichiers, il émet `progress("{n} fichiers parcourus — {dossier courant}")`.
- Dans `e01.rs`, ajouter `pub(crate) fn volumes(img: &Image) -> Vec<(String /*"NTFS 1/2"…*/, Box<dyn VolumeFs + '_>)>`, avec des adaptateurs fondés sur `list_dir`/`resolve_path` (NTFS), `Ext4` et `FatFs`. La taille d'un fichier NTFS vient de ses métadonnées ; un fichier qui dépasse `cap` est ignoré sans être lu.

- [ ] **Step 1 : tests en échec**, sur `LocalDir(tempdir)` :
  - `walk_visite_tout_sauf_exclus` : l'arborescence `a/b/c.txt`, `Windows/x.txt`, `Users/u/Desktop/d.docx` donne exactement les visites `["a/b/c.txt", "Users/u/Desktop/d.docx"]`.
  - `read_refuse_au_dela_du_plafond` : un fichier de 10 octets lu avec `cap = 5` donne `None`.
  - `is_excluded` : vrai pour `"windows/system32"`, `"Program Files (x86)/x"`, `"pagefile.sys"` ; faux pour `"$Recycle.Bin/S-1/x"` et `"Users/u/Documents"`.
- [ ] **Step 2 :** `cargo test -p navforensics-engine deepscan`. Attendu : échec de compilation.
- [ ] **Step 3 :** implémenter `deepscan.rs` et les adaptateurs dans `e01.rs`.
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(deepscan): parcours récursif générique des volumes"`

### Task 8 : Signatures Tor et extraction des dossiers dissimulés

**Files:** Modify: `engine/src/deepscan.rs`. Test : `engine/tests/deepscan_tor.rs`.

**Interfaces:**
- Consumes: `walk`, `VolumeFs`, `LocalDir` (Task 7) ; `is_tor_state`, `is_torrc_text` (Task 2) ; `is_tor_prefs` (Task 1) ; `FIREFOX_FILES`, `TOR_FILES`, rendus `pub(crate)` dans `e01.rs`.
- Produces : `pub struct TorHit { pub dir: String, pub signature: &'static str, pub hidden: bool }`.
- Produces : `pub fn scan_tor(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> (Vec<TorHit>, Vec<PathBuf>)`, qui renvoie les emplacements trouvés et les fichiers extraits à charger.

Signatures (une ligne `TorHit` par dossier et par signature) :

| Signature (texte exact) | Règle |
|---|---|
| `Arborescence Tor Browser` | chemin du dossier vérifiant `(?i)(?:^|/)(?:browser/torbrowser/data/(?:browser|tor)|torbrowser-data)(?:/|$)` |
| `Executable Tor / transport` | nom de fichier vérifiant `(?i)^(?:tor|lyrebird|obfs4proxy|snowflake-client|conjure-client)(?:\.exe)?$` |
| `Profil Tor Browser (prefs.js)` | fichier `prefs.js` ≤ 4 MiB vérifiant `is_tor_prefs` |
| `Fichier state Tor` | fichier ≤ 1 MiB vérifiant `is_tor_state` (lecture des 16 premiers octets d'abord), quel que soit son nom |
| `Configuration torrc` | fichier ≤ 64 KiB dont le nom commence par `torrc`, **ou** qui n'a pas d'extension, et qui vérifie `is_torrc_text` |

- `hidden` vaut `true` quand aucun composant du chemin ne vérifie `is_tor_dir` et que le chemin ne contient pas `torbrowser`. C'est le cas d'un dossier renommé ou déplacé.
- Pour les signatures « Profil… », « state » et « torrc », le contenu du dossier qui porte la signature (`FIREFOX_FILES` + `TOR_FILES` + sidecars `-wal`/`-shm`) est copié vers `out/deep/<rel sûr>/`. Chaque composant passe par `safe_name`. Les chemins copiés, sauf les sidecars, sont renvoyés. Grâce à la Task 1, `load_artifact` les étiquette ensuite `Tor Browser` d'après le `prefs.js`.

- [ ] **Step 1 : test en échec** `tor_dissimule_trouve_et_extrait` (`LocalDir`). L'arborescence est la suivante :
  - `Users/u/Documents/compta/2019/` contient `prefs.js` (avec `extensions.torlauncher`) et `places.sqlite` (table `moz_places`) ;
  - `Users/u/AppData/Roaming/x/` contient `state` (contenu `STATE` de la Task 2) ;
  - `Users/u/Desktop/Tor Browser/Browser/TorBrowser/Data/Tor/torrc`.

  Attendu :
  - un hit `Profil Tor Browser (prefs.js)` sur `Users/u/Documents/compta/2019` avec `hidden == true` ;
  - un hit `Fichier state Tor` avec `hidden == true` ;
  - les hits du `Desktop/Tor Browser` ont `hidden == false` ;
  - parmi les chemins renvoyés, un `places.sqlite`, et `nf::load_artifact` sur ce chemin donne `browser == "Tor Browser"` ;
  - un `prefs.js` Firefox ordinaire ne produit aucun hit.
- [ ] **Step 2 :** `cargo test -p navforensics-engine --test deepscan_tor`. Attendu : échec.
- [ ] **Step 3 :** implémenter `scan_tor` (un seul `walk`).
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(deepscan): détection et extraction des dossiers Tor dissimulés"`

---

## Partie D — Liens .onion dans les documents

### Task 9 : Détecteur `.onion` (`onion.rs`)

**Files:** Create: `engine/src/onion.rs`. Modify: `engine/Cargo.toml` (`sha3 = "0.10"`), `engine/src/lib.rs`. Test : `engine/src/onion.rs` (`tests`).

**Interfaces:**
- Produces :

```rust
pub struct OnionHit { pub address: String /* "<56|16 car>.onion" en minuscules */, pub form: &'static str, pub v3_valid: Option<bool>, pub context: String /* ≤ 120 car. autour */ }
pub fn find_onions(text: &str) -> Vec<OnionHit>;     // dédoublonné par (address, form)
pub fn v3_valid(addr56: &str) -> bool;                // base32 RFC 4648 minuscule, 35 octets : pk[32] | checksum[2] | version=3 ; checksum = SHA3-256(".onion checksum" | pk | 0x03)[..2]
pub fn v3_from_pubkey(pk: &[u8; 32]) -> String;       // 56 car., sans suffixe
```

Valeurs de `form` (texte exact) : `"En clair"`, `"Obfusque"`, `"Sans suffixe"`, `"Inverse"`, `"Base64"`.

Algorithme. Il n'est pas déterminé par la signature, d'où le détail ci-dessous.
1. **En clair** : `STRICT_RE = (?i)\b(?:[a-z0-9-]+\.)*([a-z2-7]{56}|[a-z2-7]{16})\.onion\b` sur le texte brut. Seul le groupe capturé + `.onion` est retenu. `v3_valid` est calculé pour 56 caractères et vaut `None` pour 16 caractères.
2. **Normalisation**, appliquée dans cet ordre :
   - supprimer U+200B, U+200C, U+200D, U+2060, U+FEFF et U+00AD ;
   - remplacer `%2e`, `&#46;`, `&#x2e;` et `&period;` (insensible à la casse) par `.` ;
   - remplacer `(?i)\s*[\[\(\{<]\s*(?:\.|dot|point|punto|punkt)\s*[\]\)\}>]\s*` par `.` ;
   - remplacer `(?i)(?:\s*\.\s*|\s+(?:dot|point)\s+)onion\b` par `.onion`.

   Puis `STRICT_RE` : chaque adresse absente de l'étape 1 prend la forme `"Obfusque"`.
3. **Morceaux et sans suffixe** : sur le texte normalisé, chaque correspondance de `CHUNK_RE = (?i)(?:[a-z2-7][\s\-_.]{0,2}){56,}` est débarrassée de ses séparateurs, puis on fait glisser une fenêtre de 56 caractères. Seules les fenêtres dont le 56ᵉ caractère est `d` (octet de version 3) sont testées avec `v3_valid`. Une fenêtre valide et pas déjà trouvée prend la forme `"Obfusque"` si la correspondance contenait des séparateurs, sinon `"Sans suffixe"`. **Aucune adresse n'est retenue à cette étape sans somme de contrôle valide.**
4. **Inverse** : appliquer les étapes 1 à 3 au texte retourné (`chars().rev()`) ; les nouvelles adresses prennent la forme `"Inverse"`.
5. **Base64** : pour chaque `[A-Za-z0-9+/]{60,}={0,2}`, décoder avec `crate::views::b64_decode`. Si le résultat est de l'UTF-8 valide, appliquer les étapes 1 à 3 ; les nouvelles adresses prennent la forme `"Base64"`.

- [ ] **Step 1 : tests en échec.** La valeur `A` est `v3_from_pubkey(&[7u8; 32])` :
  - `somme_controle` : `v3_valid(&A)` est vrai. En changeant le 1ᵉʳ caractère de `A`, `v3_valid` devient faux. `v3_valid("duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad")` est vrai (vecteur public connu ; s'il échoue, vérifier l'implémentation avant de mettre en doute le vecteur).
  - `en_clair` : `"voir http://{A}.onion/x"` donne une seule ligne, forme `"En clair"`, `v3_valid == Some(true)`.
  - `obfusques` : chacun des textes `"{A}[.]onion"`, `"{A} (dot) onion"`, `"{A}%2Eonion"`, `"{A}&#46;onion"`, `"{A[..20]}\u{200B}{A[20..]}.onion"`, `"{A[..28]} {A[28..]} . onion"`, et `A` découpée en groupes de 8 séparés par `-` suivie de `.onion` donne `{A}.onion` avec la forme `"Obfusque"`.
  - `sans_suffixe` : `"clé: {A} fin"` donne la forme `"Sans suffixe"`.
  - `inverse` : `"{A}.onion"` retourné donne la forme `"Inverse"`.
  - `base64` : l'encodage base64 de `"http://{A}.onion"` (fixer la valeur encodée dans le test) donne la forme `"Base64"`.
  - `v2_en_clair` : `"expyuzz4wqqyqhjn.onion"` donne `v3_valid == None`.
  - `pas_de_faux_positif_base32` : 200 chaînes de 56 caractères de `[a-z2-7]` générées par un LCG fixe (graine 42), chacune ajoutée seule ou entourée de prose, ne produisent aucune adresse ; un texte français ordinaire de 2 Ko non plus.
- [ ] **Step 2 :** `cargo test -p navforensics-engine onion`. Attendu : échec de compilation.
- [ ] **Step 3 :** implémenter.
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(onion): détection des liens .onion en clair et obfusqués, validation v3"`

### Task 10 : Extraction de texte des documents (`doctext.rs`)

**Files:** Create: `engine/src/doctext.rs`. Modify: `engine/Cargo.toml` (`zip`, cf. Global Constraints), `engine/src/lib.rs`. Test : `engine/src/doctext.rs` (`tests`).

**Interfaces:**
- Produces : `pub fn texts(name: &str, data: &[u8]) -> Vec<(String /*sous-partie, "" = fichier*/, String /*texte*/)>`.

Règles :
- **Zip** (`PK\x03\x04`, ce qui couvre docx, xlsx, pptx, odt, ods, odp, epub et les zip ordinaires) : membres ≤ 32 MiB, au plus 2000, un seul niveau. Un membre `.xml`, `.rels`, `.html`, `.htm` ou `.txt` produit trois textes : brut, balises remplacées par `""`, balises remplacées par `" "`. Tout autre membre passe par la règle « autres ». Une erreur zip renvoie les textes déjà obtenus, sans panique.
- **PDF** (`%PDF`) : le brut en latin-1, plus chaque `stream\r?\n…endstream` décompressé avec `flate2::read::ZlibDecoder`, limité à 32 MiB ; un échec de décompression est ignoré.
- **Autres** : UTF-8 avec pertes. En plus, si au moins 20 % des 4 premiers Kio sont des octets nuls, un décodage UTF-16LE.

- [ ] **Step 1 : tests en échec.** Les zips sont construits en mémoire avec `zip::ZipWriter`, et `A` est la valeur de la Task 9 :
  - `docx_adresse_coupee_entre_runs` : `word/document.xml` contenant `<w:t>{A[..30]}</w:t><w:t>{A[30..]}.onion</w:t>`. Attendu : `find_onions` sur au moins un texte renvoyé trouve `{A}.onion`.
  - `rels_lien_hypertexte` : `Target="http://{A}.onion/"` dans `word/_rels/document.xml.rels` est trouvé.
  - `pdf_flux_compresse` : un PDF minimal dont un flux compressé avec zlib contient `({A}.onion) Tj` est trouvé.
  - `utf16le` : `"x {A}.onion"` encodé en UTF-16LE est trouvé.
  - `zip_corrompu_sans_panique` : un docx tronqué à la moitié renvoie un résultat, éventuellement vide.
  - `membre_au_dela_du_plafond_ignore` : appeler la fonction interne `texts_capped(name, data, cap = 16)` sur un zip contenant un membre de 32 octets ; ce membre est absent du résultat. `texts` appelle `texts_capped` avec le plafond de 32 MiB.
- [ ] **Step 2 :** `cargo test -p navforensics-engine doctext`. Attendu : échec de compilation.
- [ ] **Step 3 :** implémenter.
- [ ] **Step 4 :** `cargo test -p navforensics-engine`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(doctext): texte des documents zip/OOXML/ODF, PDF, UTF-16"`

### Task 11 : Analyse approfondie complète et branchement

**Files:** Modify: `engine/src/deepscan.rs`, `src-tauri/src/main.rs`. Test : `engine/tests/deepscan_tor.rs` (même fichier qu'en Task 8).

**Interfaces:**
- Consumes: `scan_tor` (Task 8), `texts` (Task 10), `find_onions` (Task 9), `volumes` (Task 7), `emitter` et `load_into_with` (Task 5).
- Produces : `pub struct DeepScan { pub tor: Vec<TorHit>, pub onions: Vec<(String /*chemin[!sous-partie]*/, OnionHit)>, pub extracted: Vec<PathBuf>, pub files_seen: u64, pub skipped_large: u64 }`.
- Produces : `pub fn deep_scan_fs(fs: &mut dyn VolumeFs, out: &Path, progress: &dyn Fn(&str)) -> DeepScan`. Un **seul** `walk` traite à la fois les signatures Tor et les .onion. Les fichiers dont l'extension est exclue ne sont pas lus pour les .onion. Un fichier de plus de 32 MiB est compté dans `skipped_large`.
- Produces : `pub fn deep_scan_image(image_path: &str, out: &Path, progress: &dyn Fn(&str)) -> R<DeepScan>`, qui préfixe les chemins par le libellé du volume (`"NTFS 1/2:"`).
- Produces : `pub fn deep_scan_artifact(scan: &DeepScan, evidence: &str, source_path: &str) -> Artifact`. L'artefact a pour navigateur `"Analyse approfondie"`, pour type `"Volume complet"` et pour `sha256` `"—"`. Ses catégories :
  - `"Emplacements Tor"`, colonnes `["Chemin","Signature","Dissimule"]` (`Oui`/`Non`) ;
  - `"Liens .onion (documents)"`, colonnes `["Adresse","Forme","v3 valide","Fichier","Contexte"]` (`Oui`/`Non`/`—`).

  Une note `"{files_seen} fichiers parcourus, {skipped_large} ignorés (> 32 Mio)."` accompagne l'artefact. La vue Dark web existante reprend la colonne `Adresse` sans modification.
- Côté Tauri, une source E01 ou dossier marquée `deep` enchaîne l'extraction des navigateurs, puis `deep_scan_*` avec les messages `"Analyse approfondie — {msg}"`, puis `load_into_with(extracted)`, et enfin pousse `deep_scan_artifact`.

- [ ] **Step 1 : test en échec** `analyse_complete_dossier`. Avec l'arborescence de la Task 8, plus `Users/u/Documents/note.docx` (contenant `{A}[.]onion`) et `Windows/x.txt` (contenant `{A}.onion`, qui doit être exclu). Attendu : une adresse `{A}.onion` de forme `"Obfusque"`, dont le fichier se termine par `note.docx` ; aucun résultat sous `Windows` ; l'artefact contient bien les deux catégories avec les colonnes exactes.
- [ ] **Step 2 :** `cargo test -p navforensics-engine --test deepscan_tor`. Attendu : échec.
- [ ] **Step 3 :** implémenter le côté engine, puis le branchement Tauri, qui sera piloté par `add_source` en Task 12.
- [ ] **Step 4 :** `cargo test --workspace`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(deepscan): analyse approfondie Tor + .onion sur tout le volume"`

---

## Partie E — Cas et sources multiples

### Task 12 : Fichier de cas et registre des sources

**Files:** Create: `engine/src/case.rs`. Modify: `engine/src/lib.rs`, `engine/src/report.rs` (`CaseInfo` dérive `Deserialize` et `Clone`), `src-tauri/src/main.rs` (`AppState`, `clear`, commandes). Test : `engine/src/case.rs` (`tests`).

**Interfaces:**
- Produces, dans `case.rs` :

```rust
#[derive(Clone, Serialize, Deserialize)]
pub struct SourceSpec { pub scelle: String, pub kind: String /* "fichiers"|"dossier"|"e01"|"cache"|"auto" */, pub paths: Vec<String>, pub deep: bool, pub added_ms: i64 }
#[derive(Serialize, Deserialize)]
pub struct CaseFile { pub format: u32 /* 1 */, pub app_version: String, pub case: CaseInfo, pub sources: Vec<SourceSpec>, pub tags: serde_json::Value, pub hashes: BTreeMap<String, String> /* evidence -> sha256 */ }
pub fn hashes_of(arts: &[Artifact]) -> BTreeMap<String, String>;          // ignore sha256 == "—"
pub fn compare_hashes(saved: &BTreeMap<String, String>, now: &[Artifact], missing_paths: &[String]) -> Vec<String>;
pub fn save_case(path: &Path, file: &CaseFile) -> Result<(), String>;      // écriture atomique : .tmp puis rename
pub fn read_case(path: &Path) -> Result<CaseFile, String>;                 // format != 1 -> Err("Format de cas non pris en charge : {n}")
```

- `compare_hashes` produit, au texte près, `"Source introuvable : {chemin}"` pour chaque chemin manquant, `"Empreinte différente : {evidence}"` quand le SHA-256 a changé, et `"Base absente au rechargement : {evidence}"` pour une évidence attendue mais non rechargée.
- Dans `main.rs` :
  - `AppState.sources: Mutex<Vec<SourceSpec>>` ; `clear` vide aussi `sources` ;
  - `async fn add_source(app, spec: SourceSpec) -> Result<LoadSummary, String>` traite `spec.paths` un par un, ce qui permet **plusieurs images E01**, avec le message `"Image {i}/{n} : {nom}"` ; l'évidence vaut `"{scelle} / …"` ; il applique l'analyse approfondie si `deep` (Task 11), puis ajoute `spec` au registre ;
  - `add_paths`, `add_folder`, `load_e01`, `add_cache` et `autodetect` enregistrent eux aussi une `SourceSpec` (scellé par défaut : nom du fichier ou du dossier, `deep: false`) ;
  - `list_sources() -> Vec<SourceSpec>` ;
  - `save_case(state, path, case: CaseInfo)` ;
  - `async fn open_case(app, path) -> Result<OpenedCase { case: CaseInfo, summary: LoadSummary, warnings: Vec<String> }, String>`. Elle vide l'état, rejoue chaque source (une source dont les chemins manquent est sautée mais reste dans le registre), restaure les tags, puis appelle `compare_hashes`.

- [ ] **Step 1 : tests en échec** :
  - `aller_retour_fichier_de_cas` : `save_case` puis `read_case` donnent des sources et des hashes identiques.
  - `format_inconnu_refuse` : un fichier avec `"format": 2` renvoie `Err` contenant `"Format de cas non pris en charge"`.
  - `comparer_empreintes_signale_absente_et_modifiee` : les hashes sauvegardés `{S1/a: h1, S1/b: h2}`, avec des artefacts rechargés `[S1/a: h1x]` et un chemin manquant `D:/img.E01`, produisent exactement les trois messages, triés.
- [ ] **Step 2 :** `cargo test -p navforensics-engine case`. Attendu : échec de compilation.
- [ ] **Step 3 :** implémenter `case.rs`, puis les commandes Tauri.
- [ ] **Step 4 :** `cargo test --workspace`. Attendu : tout passe.
- [ ] **Step 5 :** `git commit -m "feat(cas): fichier .nfcase, registre des sources, ajout multi-images"`

### Task 13 : Interface — ajouter une source, enregistrer et ouvrir un cas

**Files:** Modify: `src/api.ts`, `src/App.tsx` (barre d'outils ~l.2076, modale « Sources » ~l.3026), `src/styles.css`.

**Interfaces:**
- Consumes : les commandes de la Task 12, et `withProgress` (Task 6).
- Produces, dans `api.ts` :
  - `addSource(spec: SourceSpec)` ;
  - `listSources()` ;
  - `saveCase(path: string, caseInfo: CaseInfo)` ;
  - `openCase(path: string): Promise<{ case: CaseInfo; summary: LoadSummary; warnings: string[] }>` ;
  - l'interface `SourceSpec`, qui reprend les champs Rust.

Comportement :
- Barre d'outils : `＋ Source`, `💾 Enregistrer le cas` (boîte de sauvegarde, filtre `.nfcase`) et `📂 Ouvrir un cas`.
- Modale « Ajouter une source » :
  - type : Fichiers, Dossier, Image(s) E01 ou Cache ;
  - bouton `Choisir…`, en sélection **multiple** pour Fichiers et E01 ;
  - `Nom du scellé`, obligatoire, prérempli avec le nom du premier élément choisi ;
  - case `Analyse approfondie (Tor dissimulé, liens .onion dans tous les fichiers — peut être long)`, visible pour E01 et Dossier, cochée par défaut ;
  - `Ajouter`, désactivé sans chemin ou sans nom, lance `withProgress("Ajout de la source « {scellé} »…", …)`.
- La modale « Sources » existante gagne une section `Sources du cas` : un tableau Scellé / Type / Éléments / Ajouté le / Approfondie, avec le bouton `＋ Source`.
- Ouvrir un cas : `withProgress("Ouverture du cas…")`, puis mise à jour de l'état `CaseInfo` du rapport ; les avertissements s'affichent dans une boîte `kind: "warning"`.
- Les boutons actuels (Fichiers, Dossier, Image E01…) restent tels quels.

- [ ] **Step 1 :** implémenter.
- [ ] **Step 2 :** `npx tsc --noEmit`. Attendu : aucune erreur.
- [ ] **Step 3 :** `npm run tauri dev`. Ajouter deux images E01 en une fois sous le scellé « S1 » avec l'analyse approfondie : la progression affiche `Image 1/2…` puis `Analyse approfondie — … fichiers parcourus`. Les vues « Emplacements Tor » et « Liens .onion (documents) » apparaissent. Enregistrer le cas, fermer, rouvrir : les mêmes données reviennent, sans avertissement.
- [ ] **Step 4 :** renommer une image, puis rouvrir le cas. Attendu : `Source introuvable : …`, les autres sources sont chargées, et un nouvel enregistrement conserve la source manquante.
- [ ] **Step 5 :** `git commit -m "feat(ui): ajout de sources nommées, enregistrement et ouverture de cas"`

---

### Task 14 : Version 2.13.0 et documentation

**Files:** Modify: `engine/Cargo.toml`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json`, `package.json`, `CHANGELOG.md`, `README.md`.

- [ ] **Step 1 :** dans `CHANGELOG.md`, ajouter `## [2.13.0]`.
  - Section « Ajouté » : Tor Browser (profil, state, torrc, version, chronologie) ; analyse approfondie (Tor dissimulé par signatures, liens .onion en clair, obfusqués, sans suffixe, inversés et en base64, avec validation v3) ; cas `.nfcase` ; sources nommées ; ajout de plusieurs images ; fenêtre de progression.
  - Section « Limites » : les exclusions et plafonds des Global Constraints, et la liste « Hors périmètre ».
  - Mettre à jour la liste des navigateurs du README.
- [ ] **Step 2 :** `cargo test --workspace` et `npx tsc --noEmit`. Attendu : tout vert.
- [ ] **Step 3 :** `git commit -m "Version 2.13.0 : Tor Browser, analyse approfondie, cas multi-sources, progression"`
