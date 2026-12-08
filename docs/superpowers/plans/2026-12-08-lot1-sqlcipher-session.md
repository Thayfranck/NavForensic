# Lot 1 : déchiffreur SQLCipher + Session — plan de mise en œuvre

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal :** lire la messagerie Session (comptes, conversations, messages datés) en déchiffrant sa base SQLCipher, et ouvrir le bloc « Communications » du volet.

**Architecture :** `engine/src/sqlcipher.rs` déchiffre une base page par page vers un fichier temporaire en clair, ouvert ensuite par `db::ReadOnlyDb`. `engine/src/comms/` (un `mod.rs` + `session.rs`) expose les mêmes accroches que `p2p.rs` (`wanted`, `detect`, `load`, `is_comm`, `build_comms`) ; la collecte (dossier, image, AD1, « Ce poste ») passe par la marche existante de `p2p.rs`.

**Tech Stack :** Rust (crates déjà présentes : `aes`, `cbc`, `cipher`, `pbkdf2`, `hmac`, `sha1`, `sha2`, `hex`, `serde_json`, `rusqlite`), Tauri 2, React/TypeScript.

**Spec :** `docs/superpowers/specs/2026-12-08-communications-design.md`

## Global Constraints

- Aucune nouvelle crate Rust ; aucune dépendance npm.
- Lecture seule : la source n'est jamais ouverte en écriture ; le clair va dans un `tempfile::TempDir`.
- Formats non validés sur fichiers réels : le dire dans le CHANGELOG.
- Un échec de déchiffrement apparaît dans `Artifact.notes`, jamais silencieux, jamais une base vide.
- Champ illisible = cellule vide (`Cell::Null`), jamais deviné.
- Nom affiché du logiciel : `Session`. Bloc du volet : « Communications ».
- Version livrée : 2.31.0, commitée avec son MSI.

## Review Focus

1. Session protégé par mot de passe (`config.json` sans `key`) : artefact chargé avec la note « base protégée par mot de passe, non déchiffrée », pas d'erreur bloquante. → test Task 2.
2. Mauvaise clé (`config.json` d'un autre profil) : erreur explicite « clé incorrecte » (HMAC de la page 1), pas de lignes inventées. → test Task 1.
3. Base tronquée ou non SQLCipher : `Err`, pas de panique ; les autres fichiers du dossier restent chargés. → tests Task 1 et Task 3.
4. Faux positifs : un dossier `Sessions` de Chrome ou `sessionstore` de Firefox n'est jamais pris pour Session. → test Task 2.
5. Grosse base (plusieurs Go) : déchiffrement en flux, page par page, sans tout charger en mémoire. → revue de code Task 1 (lecture par `page_size`).

---

### Task 1 : déchiffreur SQLCipher

**Files :**
- Create : `engine/src/sqlcipher.rs`
- Modify : `engine/src/lib.rs` (`pub mod sqlcipher;`)
- Create : `engine/tests/data/sqlcipher/` (fixtures), `engine/tests/data/sqlcipher/make_fixtures.py`
- Test : `engine/tests/sqlcipher.rs`

**Interfaces :**
- Produces :
  - `pub enum Key { Raw([u8; 32]), Passphrase(Vec<u8>) }`
  - `pub struct Profile { pub page_size: usize, pub kdf_iter: u32, pub sha512: bool }` et `pub const V4: Profile`, `pub const V3: Profile`
  - `pub fn decrypt_to_temp(path: &Path, key: &Key, profiles: &[Profile]) -> Result<crate::db::ReadOnlyDb, String>` (essaie chaque profil ; le premier dont le HMAC de la page 1 est valide gagne)
  - `pub fn is_plain_sqlite(path: &Path) -> bool` (en-tête `SQLite format 3\0`)

Valeurs fixées : V4 = page 4096, PBKDF2-HMAC-SHA512 256 000 itérations, HMAC-SHA512 (64 o), réserve 80 ; V3 = page 1024, PBKDF2-HMAC-SHA1 64 000, HMAC-SHA1 (20 o), réserve 48. Sel = 16 premiers octets du fichier. Clé HMAC = PBKDF2(même hash, clé de chiffrement, sel XOR 0x3a octet par octet, 2 itérations, 32 o). `Key::Raw` : la clé sert directement (pas de PBKDF2 pour la clé de chiffrement).

Algorithme par page n (1-indexé), `res` = réserve, `ps` = page_size :
```
page = fichier[(n-1)*ps .. n*ps]
début = 16 si n == 1 sinon 0
chiffré = page[début .. ps-res] ; iv = page[ps-res .. ps-res+16]
hmac attendu = page[ps-res+16 .. ps-res+16+taille_hmac]
HMAC(clé_hmac, chiffré || iv || (n as u32).to_le_bytes()) doit égaler hmac attendu (au moins pour n == 1)
clair = AES-256-CBC-déchiffre(clé, iv, chiffré)   // sans padding
sortie = (n == 1 ? b"SQLite format 3\0" : rien) || clair || page[ps-res .. ps]
```

- [ ] **Step 1 : produire les fixtures avec l'outil de référence**

Dans un venv du scratchpad : `pip install sqlcipher3-wheels`. `make_fixtures.py` (commité, pour reproduire) écrit dans `engine/tests/data/sqlcipher/` :
- `v4_raw.db` : `PRAGMA key = "x'<64 hex>'"`, table `t(id INTEGER, nom TEXT)` avec 3 lignes (`1,'alpha'`, `2,'bêta'`, `3,'gamma'`), plus 300 lignes de remplissage pour dépasser une page ;
- `v4_pass.db` : `PRAGMA key = 'motdepasse'`, même contenu ;
- `v3_pass.db` : `PRAGMA cipher_compatibility = 3; PRAGMA key = 'motdepasse'`, même contenu ;
- `keys.txt` : la clé hexadécimale utilisée.
Vérifier : `ls engine/tests/data/sqlcipher` montre les 3 bases (quelques Ko à quelques dizaines de Ko) ; `head -c 16 v4_raw.db` n'est pas `SQLite format 3`.

- [ ] **Step 2 : écrire les tests qui échouent** (`engine/tests/sqlcipher.rs`)

```rust
fn rows(db: &navforensics_engine::db::ReadOnlyDb) -> Vec<(i64, String)>  // SELECT id, nom FROM t WHERE id <= 3 ORDER BY id
#[test] fn v4_cle_brute()      // decrypt_to_temp(v4_raw, Key::Raw(clé), &[V4]) → rows == [(1,"alpha"),(2,"bêta"),(3,"gamma")]
#[test] fn v4_mot_de_passe()   // Key::Passphrase(b"motdepasse"), &[V3, V4] → mêmes lignes (le profil V4 est trouvé après échec de V3)
#[test] fn v3_mot_de_passe()   // Key::Passphrase(b"motdepasse"), &[V4, V3] → mêmes lignes
#[test] fn mauvaise_cle()      // Key::Raw([0u8;32]) → Err contenant "clé incorrecte"
#[test] fn base_en_clair_ou_tronquee() // fichier de 100 octets → Err ; is_plain_sqlite(base rusqlite normale) == true
```

- [ ] **Step 3 : vérifier l'échec** — `cargo test -p navforensics-engine --test sqlcipher` → erreur de compilation (`sqlcipher` absent).

- [ ] **Step 4 : implémenter `sqlcipher.rs`** selon l'algorithme ci-dessus. Lire le fichier source par blocs de `page_size` (`std::io::Read` + `BufWriter` vers le temporaire), jamais en entier. Le `TempDir` vit dans le `ReadOnlyDb` : ajouter `pub fn from_plain_temp(dir: TempDir, file: PathBuf) -> Result<ReadOnlyDb, String>` dans `engine/src/db.rs` à côté de `open`, sur le modèle de `open` (même `OpenFlags`).

- [ ] **Step 5 : vérifier** — `cargo test -p navforensics-engine --test sqlcipher` → 5 passed ; `cargo test -p navforensics-engine` → tout vert.

- [ ] **Step 6 : commit** — `git add engine/src/sqlcipher.rs engine/src/db.rs engine/src/lib.rs engine/tests/sqlcipher.rs engine/tests/data/sqlcipher` ; message « Déchiffreur SQLCipher (v3, v4, clé brute ou mot de passe) ».

### Task 2 : lecteur Session

**Files :**
- Create : `engine/src/comms/mod.rs`, `engine/src/comms/session.rs`
- Modify : `engine/src/lib.rs` (`pub mod comms;`)
- Create : `engine/tests/data/session/` (fixture), étendre `make_fixtures.py`
- Test : `engine/tests/comms_session.rs`

**Interfaces :**
- Consumes : `sqlcipher::{decrypt_to_temp, Key, V4}`, `p2p::exe_install` (rendu `pub(crate)`), `p2p::CAT_INSTALL`.
- Produces (`comms/mod.rs`) :
  - `pub const SESSION: &str = "Session";`
  - `pub fn is_comm(name: &str) -> bool`
  - `pub fn software_dir(dir_lower: &str) -> bool` (nom de dossier qui mérite d'être parcouru : `session`)
  - `pub fn wanted(path: &str) -> bool`
  - `pub fn detect(path: &Path) -> Option<&'static str>` → `comm_session_config` | `comm_session_db` | `comm_session_exe`
  - `pub fn load(kind: &str, path_str: &str, evidence: String, sha256: String) -> Result<Artifact, String>`
  - Catégories (constantes) : `CAT_ACCOUNTS = "Comptes"`, `CAT_CONVERSATIONS = "Conversations"`, `CAT_MESSAGES = "Messages"`

Reconnaissance par chemin normalisé (minuscules, `/`) : `…/appdata/roaming/session/config.json`, `…/appdata/roaming/session/sql/db.sqlite`, `…/appdata/local/programs/session/session.exe`. Rien d'autre.

Lecture de `db.sqlite` : clé = champ `key` (64 hex) de `../config.json`. Colonnes lues seulement si présentes (`PRAGMA table_info`), sinon `Cell::Null` :
- Comptes (`items`) : ligne `id = 'number_id'` → « Identifiant Session » (valeur JSON `value`, préfixe `05…`, suffixe `.<n>` retiré) ; autres `items` en colonnes « Clé » / « Valeur » d'une catégorie « Paramètres du compte ».
- Conversations : `id`, `type`, `displayNameInProfile`, `nickname`, `active_at` (ms Unix) → colonnes « Identifiant », « Type », « Nom affiché », « Surnom », « Dernière activité ».
- Messages : `conversationId`, `source`, `type`, `sent_at`, `received_at` (ms Unix), `body` → « Conversation », « Expéditeur », « Sens » (`incoming`/`outgoing`), « Envoyé », « Reçu », « Texte ».

`config.json` seul : catégorie « Configuration » (clés JSON de premier niveau sauf `key`, dont on note seulement « présente / absente »).

- [ ] **Step 1 : fixture** — `make_fixtures.py` écrit `engine/tests/data/session/Roaming/Session/config.json` (`{"key":"<hex>"}`) et `…/sql/db.sqlite` chiffrée V4 clé brute, avec `items(id,json)` contenant `number_id` = `05aa…aa.1`, `conversations` (2 lignes, `active_at` = 1765200000000), `messages` (3 lignes, dont 1 `outgoing`). Plus `engine/tests/data/session/Roaming/SessionMdp/config.json` = `{"dbHasPassword":true}` à côté d'une copie de la base (pour le cas mot de passe).

- [ ] **Step 2 : tests qui échouent**

```rust
#[test] fn session_comptes_conversations_messages() // load("comm_session_db", …) → browser == "Session" ;
    // Comptes : Identifiant Session == "05aa…aa" ; Conversations : 2 lignes, Dernière activité time_ms == 1765200000000 ;
    // Messages : 3 lignes, une ligne Sens == "outgoing"
#[test] fn session_mot_de_passe()   // base de SessionMdp → Ok(artifact), categories vides, notes contient "protégée par mot de passe"
#[test] fn session_cle_fausse()     // config.json avec une autre clé → Ok(artifact), notes contient "clé incorrecte"
#[test] fn pas_de_faux_positif()    // detect / wanted == None/false pour
    // ".../google/chrome/user data/default/sessions/session_13300000000000000",
    // ".../mozilla/firefox/profiles/x.default/sessionstore.jsonlz4", ".../appdata/roaming/session/logs/app.log"
```

- [ ] **Step 3 : vérifier l'échec** — `cargo test -p navforensics-engine --test comms_session` → échec de compilation.

- [ ] **Step 4 : implémenter** `comms/mod.rs` et `comms/session.rs`. Échec de déchiffrement → `Ok(Artifact)` sans catégories, message dans `notes`. Rendre `p2p::exe_install` `pub(crate)` et accepter aussi les désinstalleurs nommés `uninstall <nom>.exe` (electron-builder) dans sa recherche, sans toucher à `p2p::wanted`.

- [ ] **Step 5 : vérifier** — `cargo test -p navforensics-engine` → tout vert.

- [ ] **Step 6 : commit** — « Session : comptes, conversations et messages (base SQLCipher) ».

### Task 3 : collecte et chargement (dossier, image, AD1, « Ce poste »)

**Files :**
- Modify : `engine/src/lib.rs` (`detect_head` : `p2p::detect(path).or_else(|| comms::detect(path)).or_else(|| winact::detect(path))` ; `load_detected` : branche `kind.starts_with("comm_")` → `comms::load`, à côté de la branche `p2p_`)
- Modify : `engine/src/p2p.rs` (`walk` : entrer aussi dans un dossier si `comms::software_dir(&n)` ; copier si `wanted(&child) || comms::wanted(&child)`)
- Modify : `engine/src/ad1.rs:157` (ajouter `|| crate::comms::wanted(p)`)
- Test : `engine/tests/comms_session.rs`

**Interfaces :**
- Consumes : `comms::{wanted, detect, load, software_dir}` (Task 2).

- [ ] **Step 1 : tests qui échouent**

```rust
#[test] fn collecte_dossier_utilisateur()  // LocalDir sur une arbo Users/u/AppData/Roaming/Session/{config.json,sql/db.sqlite}
    // + Users/u/AppData/Local/Google/Chrome/User Data/Default/Sessions/Session_1 ;
    // p2p::collect(...) → extracted contient config.json et db.sqlite, pas Session_1
#[test] fn chargement_par_load_artifacts() // load_artifacts(chemin de db.sqlite extrait, None) → 1 artefact "Session"
#[test] fn base_tronquee_isolee()          // db.sqlite tronqué à 100 o → load_artifacts → Ok, notes non vides, aucune panique
```

- [ ] **Step 2 : vérifier l'échec**, **Step 3 : implémenter**, **Step 4 : `cargo test -p navforensics-engine` vert**.

- [ ] **Step 5 : commit** — « Session : collecte (dossier, image, AD1, Ce poste) et chargement ».

### Task 4 : synthèse « Communications » et commandes Tauri

**Files :**
- Modify : `engine/src/comms/mod.rs` (synthèse), `engine/src/report.rs:140,157,929` (entrée `comms` à côté de `p2p`)
- Modify : `src-tauri/src/main.rs` : `BrowserGroup` (ligne ~193) gagne `comm: bool` ; regroupement ligne ~739 (`nf::comms::is_comm(b)` → `comm: true`, `p2p: false`, `version_install` comme le P2P) ; `results_counts` (~1107) clé `"comms"` ; commande `comms_view` (sur le modèle de `p2p_view`, ~1413) enregistrée ligne ~2170 ; export ~1929 clé `"comms"`.
- Test : `engine/tests/comms_session.rs`

**Interfaces :**
- Produces :
  - `pub const COMMS_COLUMNS: &[&str] = &["Logiciel", "Compte", "Version", "Installation", "Premiere activite", "Derniere activite", "Conversations", "Messages", "Source"];`
  - `pub fn build_comms(arts: &[Artifact]) -> Vec<Row>` : une ligne par (logiciel, compte) ; activité = min / max de toutes les cellules datées des artefacts du logiciel ; comptes de lignes des catégories `CAT_CONVERSATIONS` / `CAT_MESSAGES`.
  - Commande Tauri `comms_view() -> ViewData`.

- [ ] **Step 1 : test qui échoue** — `fn synthese_session()` : `build_comms` sur l'artefact de la fixture → 1 ligne, Logiciel « Session », Compte « 05aa…aa », Conversations « 2 », Messages « 3 », Premiere/Derniere activite non nulles.
- [ ] **Step 2 : échec**, **Step 3 : implémenter**, **Step 4 : `cargo test -p navforensics-engine` vert et `cargo build -p navforensics` sans avertissement**.
- [ ] **Step 5 : commit** — « Synthèse Communications (vue, rapport, exports) ».

### Task 5 : bloc « Communications » dans l'interface

**Files :**
- Modify : `src/api.ts` (`BrowserGroup.comm: boolean` ; `commsView: () => invoke<ViewData>("comms_view")`)
- Modify : `src/model.ts` (`| { kind: "comms" }` dans `Selection`)
- Modify : `src/App.tsx` : chargement de la vue (à côté de la ligne 367 : titre « Synthèse communications ») ; lignes 1893-1894 excluent aussi `g.comm` des navigateurs ; nouveau bloc après le bloc P2P (1895-1903), même structure : en-tête « Communications », nœud « 💬 Synthèse communications (n) » avec `resCounts.comms`, puis `groups.filter((g) => g.comm).map(renderGroup)` ; ligne 1546 affiche version / installation aussi pour `g.comm`.

- [ ] **Step 1 :** implémenter.
- [ ] **Step 2 : vérifier** — `npm run build` (tsc + vite) sans erreur ; capture d'écran du volet avec un artefact Session simulé (même méthode que pour l'interface 2.30.6 : Tauri simulé dans le navigateur, `browser_groups` renvoyant un groupe `comm: true`) : le bloc « Communications » apparaît sous le P2P.
- [ ] **Step 3 : commit** — « Bloc Communications dans le volet ».

### Task 6 : version 2.31.0 et MSI

- [ ] **Step 1 :** passer 2.31.0 dans `engine/Cargo.toml`, `src-tauri/Cargo.toml`, `package.json`, `src-tauri/tauri.conf.json`, `README.md` (ligne 1), `Cargo.lock` (paquets `navforensics` et `navforensics-engine`) ; entrée `## [2.31.0]` du CHANGELOG avec une section « Non validé » : format de la base Session, champs `items` / `conversations` / `messages`, profil SQLCipher de Session.
- [ ] **Step 2 :** `cargo test -p navforensics-engine` vert ; `npx tauri build --bundles msi` → `target/release/bundle/msi/NavForensics_2.31.0_x64_en-US.msi` (en cas de LGHT0217 : relancer `light.exe -sval`, voir la note mémoire).
- [ ] **Step 3 :** commit « Version 2.31.0 : messagerie Session (base SQLCipher déchiffrée) ».
