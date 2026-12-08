# Logiciels de communication : IRC, Freenet, I2P, Skype, Zoom, Teams, Session

Date : 08/12/2026. Version de départ : 2.30.8.

## Intention

L'enquêteur doit **prouver l'usage** de ces logiciels sur un poste saisi : installation,
**comptes** (identifiant, nom affiché, adresse), **dates** (première et dernière activité,
réunions, appels, messages). Les bases chiffrées (Session, Zoom) sont **déchiffrées** quand la
clé est disponible, pour en tirer comptes et dates ; le contenu des messages vient avec, puisqu'il
est dans les mêmes tables.

## Objectifs

- Détecter les fichiers de ces sept logiciels dans un dossier, une image (E01, AD1, VHD) et sur
  « Ce poste », comme le P2P.
- Pour chacun : catégories « Installation », « Comptes », puis activité datée (conversations,
  messages, appels, réunions, salons, tunnels selon le logiciel), avec le fichier source et son
  SHA-256 comme pour tout artefact.
- Une vue de synthèse « Communications » : une ligne par logiciel et par compte, avec première
  et dernière activité.
- Déchiffrement SQLCipher maison, sans nouvelle dépendance.

## Hors champ

- Pièces jointes, médias, avatars (au-delà de leur chemin et de leur date).
- DPAPI hors ligne (clé maître + mot de passe) : reste dans le lot C. Conséquence : sur une image,
  la base chiffrée de Zoom n'est pas lue (voir Zoom).
- Session protégé par mot de passe : pas d'attaque du mot de passe ; on le signale.
- macOS, Linux, Android, iOS : Windows d'abord. Les chemins des autres systèmes ne sont ajoutés
  que s'ils ne coûtent qu'une signature de chemin.
- Frost, FMS, Freemail (surcouches Freenet), Skype Entreprise / Lync.

## Anti-objectifs

- Une valeur inventée ou une date mal convertie présentée comme une preuve. Tout champ illisible
  reste vide, jamais deviné ; toute date dont l'unité est supposée est marquée « non validé »
  dans le code et le CHANGELOG.
- Un échec de déchiffrement silencieux : il doit apparaître dans les notes de l'artefact
  (« base chiffrée, clé absente / mot de passe / DPAPI indisponible sur image »).
- Ralentir le chargement des navigateurs : la détection reste une signature de chemin, puis
  quelques octets d'en-tête, comme `p2p::detect`.

## Contraintes

- Lecture seule : jamais d'écriture sur la source. La base déchiffrée est écrite dans un dossier
  temporaire (`tempfile`), comme `ReadOnlyDb` le fait déjà pour les copies.
- Aucun échantillon réel : formats écrits d'après la documentation publique et la littérature
  forensique. Chaque format est marqué « non validé » dans le CHANGELOG, comme en 2.30.
- Pas de nouvelle crate : `aes`, `cbc`, `pbkdf2`, `hmac`, `sha1`, `sha2`, `base64`, la lecture
  LevelDB / IndexedDB (`leveldb.rs`, `indexeddb.rs`) et `chromium_crypt::dpapi_decrypt` existent.

## Approches considérées

1. **Retenue : un module par logiciel sur le modèle de `p2p.rs`, et un déchiffreur SQLCipher
   maison.** Les fichiers deviennent des artefacts ordinaires (export, recherche, rapport, base
   SQLite les reprennent sans code particulier) ; aucune dépendance de build ajoutée.
2. rusqlite compilé avec SQLCipher : moins de code, mais OpenSSL à compiler sous Windows, build
   du MSI plus lourd et plus fragile.
3. Présence seule d'abord : plus rapide, mais ne donne pas ce que l'enquêteur demande pour Zoom
   et Session.

L'utilisateur a choisi l'approche 1.

## Architecture

### Branchement (identique au P2P)

Nouveau module `engine/src/comms/` (un fichier par logiciel + `mod.rs`) exposant les mêmes
points d'accroche que `p2p.rs` :

| Accroche | Rôle | Appelée par |
|---|---|---|
| `wanted(path)` | chemin à extraire d'une image | `ad1.rs`, `e01.rs` (à côté de `p2p::wanted`) |
| `detect(path)` | type `comm_<logiciel>_<fichier>` | `lib.rs::detect_head`, après `p2p` et `winact` |
| `load(kind, …)` | `Artifact` dont `browser` = nom du logiciel | `lib.rs::load_detected` |
| `is_comm(name)` | regroupement dans le volet | `main.rs::browser_groups` |
| `version_install` | version et date d'installation | réutilise celle de `p2p` |
| `build_comms(arts)` | vue de synthèse | nouvelle commande Tauri `comms_view` |
| `collect(fs, …)` | « Ce poste » et images | à côté de `p2p::collect` / `collect_image` |

`BrowserGroup` gagne un champ `comm: bool` ; l'interface ajoute un bloc **« Communications »**
sous le bloc P2P, avec un nœud « Synthèse communications » en tête, sur le modèle exact des
lignes 1895-1903 de `App.tsx`. Le rapport et les exports reçoivent la vue de synthèse comme la
vue P2P (`main.rs` ligne ~1929).

### Déchiffreur SQLCipher (`engine/src/sqlcipher.rs`)

`decrypt_to_temp(path, key: Key, profile) -> Result<ReadOnlyDb>` :

- `Key::Raw([u8; 32])` (clé brute, Session) ou `Key::Passphrase(Vec<u8>)` (PBKDF2).
- Profils : SQLCipher 4 (page 4096, PBKDF2-HMAC-SHA512 256 000 itérations, HMAC-SHA512,
  réserve 80 octets) et SQLCipher 3 (page 1024, PBKDF2-HMAC-SHA1 64 000, HMAC-SHA1, réserve 48).
  Paramètres surchargeables (taille de page, itérations) pour Zoom.
- Les 16 premiers octets du fichier sont le sel ; chaque page est déchiffrée en AES-256-CBC avec
  l'IV stocké dans sa réserve ; la page 1 reçoit l'en-tête `SQLite format 3\0`.
- Contrôle : HMAC de la page 1 vérifié ; si les profils échouent tous, erreur explicite (pas de
  base vide renvoyée).
- Le résultat est écrit dans un `TempDir` puis ouvert par `ReadOnlyDb` (lecture seule).

## Par logiciel (Windows)

Chemins et tables d'après la documentation publique, **non validés**.

### Lot 1 — SQLCipher + Session (messagerie)

- `%APPDATA%\Session\config.json` : champ `key` (64 hex, clé brute) ; absence de `key` avec
  `dbHasPassword` → note « protégée par mot de passe ».
- `%APPDATA%\Session\sql\db.sqlite` : SQLCipher 4, clé brute.
- Comptes : table `items` (identifiant Session du propriétaire, nom affiché).
- Conversations : `conversations` (identifiant, type privé/groupe, nom, surnom, `active_at`).
- Messages : `messages` (`conversationId`, `source`, `sent_at`, `received_at`, `type`, `body`).
- Installation : `%LOCALAPPDATA%\Programs\Session\Session.exe` (version de l'exécutable).

### Lot 2 — Zoom

- `%APPDATA%\Zoom\data\Zoom.us.ini` : `win_osencrypt_key` (blob DPAPI en base64) → clé des
  bases `zoomus.enc.db`, `zoommeeting.enc.db` et `<id>@xmpp.zoom.us\*.asyn.db`. Dérivation exacte
  et profil SQLCipher à confirmer à l'implémentation (essayer v3 puis v4 ; documenter ce qui marche).
- Déchiffrement : « Ce poste » uniquement (DPAPI vivant). Sur image : note explicite.
- En clair, toujours lus : `Zoom.us.ini` (compte, e-mail si présent), journaux
  `%APPDATA%\Zoom\logs\*.log` (dates de réunions), dossiers d'enregistrement
  `Documents\Zoom\<AAAA-MM-JJ HH.MM.SS Nom de la réunion>` (date et nom tirés du nom du dossier).
- Installation : `%APPDATA%\Zoom\bin\Zoom.exe`.

### Lot 3 — Teams et Skype

- Teams classique : `%APPDATA%\Microsoft\Teams\IndexedDB\https_teams.microsoft.com_0.indexeddb.leveldb`,
  `storage.json` / `settings.json` (compte), `logs.txt` (changements de statut datés).
- Nouveau Teams : `%LOCALAPPDATA%\Packages\MSTeams_8wekyb3d8bbwe\LocalCache\Microsoft\MSTeams\EBWebView\WV2Profile_tfw\IndexedDB\https_teams.microsoft.com_0.indexeddb.leveldb`.
- IndexedDB : magasins des personnes (UPN, nom, e-mail), conversations et messages (expéditeur,
  date, aperçu), appels.
- Skype 8 : `%APPDATA%\Microsoft\Skype for Desktop\IndexedDB\file__0.indexeddb.leveldb` et la
  variante Store (`Packages\Microsoft.SkypeApp_kzf8qxf38zg5c\…`), plus `s4l-<compte>.db` (SQLite)
  s'il existe.
- Skype 7 : `%APPDATA%\Skype\<compte>\main.db` (SQLite) : `Accounts`, `Contacts`,
  `Conversations`, `Messages`, `Calls`, `CallMembers`, `Transfers`.

### Lot 4 — IRC, I2P, Freenet (texte)

- mIRC : `%APPDATA%\mIRC\mirc.ini` (`nick`, `anick`, `user`, `email`, serveurs) et `logs\*.log`
  (salon et réseau tirés du nom, horodatages des lignes, sessions « Session Start/Close »).
- HexChat : `%APPDATA%\HexChat\hexchat.conf` (`irc_nick1..3`, `irc_user_name`, `irc_real_name`),
  `servlist.conf` (réseaux), `logs\<réseau>\<salon>.log` (« BEGIN/END LOGGING AT »).
- I2P (Java) : `%APPDATA%\I2P\` (ou `%LOCALAPPDATA%\I2P\`) : `router.config`, `clients.config`,
  `i2ptunnel.config` et `i2ptunnel.config.d\` (tunnels), `hosts.txt`, `addressbook\`,
  `i2psnark.config` et torrents I2PSnark, `logs\log-router-*.txt`, `wrapper.log`.
- i2pd : `%APPDATA%\i2pd\i2pd.conf`, `tunnels.conf`, `addressbook\addresses.csv`.
- Freenet / Hyphanet : `%LOCALAPPDATA%\Freenet\` : `freenet.ini` (nom du nœud, ports, dossiers),
  `bookmarks.dat` (freesites USK), `wrapper.log` (démarrages datés), `downloads\`.
- Les adresses `.i2p` restent aussi signalées par la vue Dark web existante.

## Tests

- Chaque lecteur : un test sur une fixture synthétique construite dans le test (fichier texte,
  SQLite en clair, LevelDB) qui vérifie compte, dates et nombre de lignes, sur le modèle de
  `cache.rs` et `p2p.rs`.
- SQLCipher : un test de vecteur connu. La fixture chiffrée est produite une fois par un outil
  SQLCipher de référence (paquet Python `sqlcipher3`, en développement seulement) et commitée
  (quelques Ko), avec la clé. Le test ne doit pas reposer sur un chiffreur écrit par nous-mêmes.
- La suite `cargo test -p navforensics-engine` reste verte à chaque lot.

## Livraison

Quatre versions, chacune commitée avec son MSI et une entrée de CHANGELOG qui liste ce qui n'est
pas validé : 2.31.0 (SQLCipher + Session et le bloc « Communications »), 2.32.0 (Zoom), 2.33.0
(Teams + Skype), 2.34.0 (IRC, I2P, Freenet).

## Laissé à l'implémenteur

- Noms exacts des catégories et colonnes, en suivant le style de `p2p.rs`.
- Conversion des dates par format (ms, s, µs depuis 1601) via `crate::time`, avec un test par
  format.
- Tri et dédoublonnage de la synthèse.

## Décisions prises par Claude (à vérifier)

- Le contenu des messages est conservé en colonne quand la base est lue (même table que les dates).
- Windows seulement ; Skype Entreprise et surcouches Freenet hors champ.
- Bloc « Communications » distinct du bloc P2P, avec sa synthèse.
- Fixture SQLCipher générée par un outil de référence plutôt que par notre propre chiffreur.
