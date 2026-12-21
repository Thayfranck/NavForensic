# NavForensics 2.36.1 (Tauri + React)

NavForensics est une application de bureau forensique écrite en Rust (Tauri 2) + React/TypeScript. Elle lit **en lecture seule** les bases de données des navigateurs extraites via X-Ways ou d'une image E01 (Chromium, Firefox, Safari, Internet Explorer / Edge Legacy, sur bureau comme sur mobile) ainsi que les artefacts des **logiciels P2P** (eMule, Shareaza, clients BitTorrent…) et l'**activité Windows** (Prefetch, Amcache, raccourcis LNK, Jump Lists, Timeline), y compris dans les **clichés instantanés (VSS)**, en tire des vues d'analyse (chronologie interactive, domaines, identité, géolocalisations, téléchargements, VPN, crypto-actifs, mots de passe Firefox, etc.), **récupère les enregistrements supprimés** par carving SQLite, et génère un rapport horodaté — **HTML ou PDF** — avec empreinte **SHA-256** pour chaque export.

Historique détaillé des versions : voir [CHANGELOG.md](CHANGELOG.md).

## Architecture

```text
navforensics-tauri/
├── engine/            Cœur Rust (crate pur, testable) — toute la logique d'analyse
│   ├── src/
│   │   ├── lib.rs           détection, load_artifact, scan_folder, nommage des navigateurs
│   │   ├── model.rs         Cell / Row / Category / Artifact (sérialisables)
│   │   ├── time.rs          conversions WebKit / PRTime / CFAbsolute / FILETIME
│   │   ├── db.rs            ouverture SQLite lecture seule sur copie (-wal/-shm)
│   │   ├── ese.rs           parseur ESE/EDB pur Rust (WebCacheV01.dat, IE/Edge Legacy)
│   │   ├── e01.rs           image E01 / brute / VHD : partitions, NTFS en lecture seule, profils
│   │   ├── vhd.rs           disques virtuels VHD / VHDX (fixes, dynamiques, différenciation)
│   │   ├── ad1.rs           images logiques AD1 (FTK Imager), crate `ad1-core`
│   │   ├── p2p.rs           logiciels P2P : eMule/aMule (.met), Shareaza (CArchive), BitTorrent (bencode)
│   │   ├── registry.rs      registre Windows : ruches hors ligne (regf) et registre de la machine
│   │   ├── winact.rs        activité Windows : Timeline, LNK, Jump Lists, Prefetch, Amcache, SRUM
│   │   ├── vss.rs           clichés instantanés de volume (VSS) : reconstitution bloc par bloc
│   │   ├── carve.rs         carving SQLite : récupération des enregistrements supprimés
│   │   ├── crypto.rs        crypto-actifs (adresses, plateformes, phrases mnémoniques)
│   │   ├── firefox_login.rs déchiffrement des identifiants Firefox (NSS : key4.db, logins.json)
│   │   ├── ioc.rs           liste de surveillance (IOC) et correspondances
│   │   ├── profiles.rs      comptes et appareils synchronisés, appareils Cast, extensions
│   │   ├── leveldb.rs       lecteur LevelDB minimal (journaux .log, tables .ldb Snappy)
│   │   ├── parsers.rs       Chromium / Firefox / Safari + fichiers JSON/plist
│   │   ├── sessions.rs      SNSS (carving) + sessionstore mozLz4
│   │   ├── views.rs         chronologie, domaines, recherche, identité, téléchargements,
│   │   │                    géolocalisations, VPN, récupérés, heatmap, points géolocalisés,
│   │   │                    médias consultés et vignettes du cache
│   │   ├── taxonomy.rs      liens signalés (catégorisation automatique)
│   │   ├── sqlite_export.rs base SQLite unique (artefacts, categories, lignes, synthèses, bibliothèque)
│   │   ├── report.rs        export CSV / XLSX / rapport HTML
│   │   └── pdf.rs           export du rapport en PDF (printpdf)
│   └── tests/               tests d'intégration (bases synthétiques, ESE, carving, crypto)
├── src-tauri/         Coquille Tauri : commandes exposant le cœur au front
│   ├── src/main.rs
│   ├── tauri.conf.json
│   └── capabilities/default.json
└── src/               Interface React + TypeScript
    ├── api.ts             typage + appels invoke()
    └── App.tsx            navigation, frise temporelle, table virtualisée, tri/filtre,
                           carte Leaflet, thèmes, exports
```

Le cœur Rust est indépendant de Tauri : `cargo test -p navforensics-engine` valide toute la logique (conversions, parsing, chronologie, domaines, recherche, identité, ESE, carving, crypto, déchiffrement Firefox, export PDF) sans dépendance graphique.

## Principes forensiques

- Lecture seule sur copie, avec les sidecars `-wal` / `-shm`.
- SHA-256 de chaque source **et de chaque fichier exporté** (CSV, XLSX, base SQLite, rapport HTML, rapport PDF).
- Horodatages convertis par navigateur ; valeurs brutes conservées (détail). Une date antérieure à 1990 est traitée comme absente (champ vide ou nul : « 1601 », « 1970 »).
- Les fichiers extraits d'une image gardent leur date de modification d'origine (NTFS, FAT/exFAT, ext4, AD1) ; une copie extraite ne reçoit pas de date d'installation déduite de son dossier temporaire.
- Les extractions temporaires (`%TEMP%\navforensics_session_*`) sont supprimées au démarrage, à « Tout effacer » et à l'ouverture d'un cas. Chaque fenêtre de NavForensics a son propre dossier verrouillé : elle n'efface jamais les extractions d'une autre fenêtre ouverte, mais supprime celles qu'une fenêtre fermée ou arrêtée brutalement a laissées.
- **Ce qui n'a pas été lu est dit** : la vue « Limites rencontrées » réunit les erreurs de chargement, les volumes non lus (BitLocker, système non reconnu), les lectures incomplètes, les recherches interrompues par un plafond et les profils non déchiffrés. Elle figure dans chaque rapport HTML et PDF et dans la table `limites` de la base SQLite, quelles que soient les cases cochées.
- **Aucun accès réseau sans accord** : les cartes s'affichent sans fond. Le fond OpenStreetMap se charge sur demande, car il révèle la zone consultée ; dans le rapport HTML, la carte en ligne est décochée par défaut.
- Le parcours d'un dossier ne suit ni les jonctions ni les liens symboliques : sur une image montée, il ne sort pas du scellé vers le disque du poste.
- **Déchiffrement limité aux identifiants enregistrés** : le module « Mots de passe Firefox » ne s'applique qu'à la demande, sur une copie, avec le mot de passe maître fourni par l'opérateur (vide si le profil n'en a pas). Les mots de passe Chromium ne sont déchiffrés que si la base est sur ce poste et appartient au compte Windows courant (DPAPI). Les cookies chiffrés ne le sont pas.

## Installation rapide (scripts)

Des scripts automatisent la vérification/installation de Rust et Node, les dépendances système, `npm install`, la génération des icônes puis le build.

Windows (PowerShell) :

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
powershell -ExecutionPolicy Bypass -File install.ps1 -Action dev
```

Linux / macOS :

```bash
chmod +x install.sh
./install.sh build
./install.sh
```

Un logo par défaut (`assets/logo.png`) est fourni ; les scripts génèrent automatiquement les icônes de l'application. Remplacez-le par le vôtre au besoin.

## Prérequis de build

- Rust (stable) : https://rustup.rs
- Node.js 18+ et npm
- Tauri 2 (prérequis système) :
  - Windows : Microsoft Edge WebView2 (préinstallé sur Win 11) + Visual Studio Build Tools (C++).
  - Linux : webkit2gtk, libayatana-appindicator, librsvg (voir doc Tauri).
  - macOS : Xcode Command Line Tools.
- CLI Tauri : fournie en devDependency (`npm run tauri …`) ou via `cargo tauri`.
- Accès à crates.io au premier build (nouvelles dépendances de la version 2.6 : `aes`, `des`, `cbc`, `pbkdf2`, `hmac`, `sha1`, `base64`).

## Lancer en développement

```powershell
npm install
npm run tauri dev
```

## Construire l'exécutable / l'installeur

Générer les icônes (une fois) à partir d'un logo PNG :

```powershell
npx tauri icon chemin/vers/logo.png
```

Construire :

```powershell
npm run tauri build
```

ou, pour l'installeur Windows seul :

```powershell
cargo tauri build --bundles msi
```

Les binaires et installeurs sont produits dans `src-tauri/target/release/` et `src-tauri/target/release/bundle/` (`.msi` / `.exe` NSIS sous Windows).

## Signature de code (Authenticode)

Signer l'exécutable et l'installeur est la bonne façon d'éviter les faux positifs antivirus
et les blocages SmartScreen : on **ne** cherche **pas** à masquer le code (l'obfuscation
déclenche au contraire les heuristiques et rend le binaire non certifiable). La signature
prouve l'éditeur et l'intégrité du fichier, ce qui est aussi attendu d'un outil forensique
produit pour une procédure.

Prérequis : un certificat de signature de code (OV, ou EV pour une bonne réputation
SmartScreen immédiate) présent dans le magasin de certificats Windows, et `signtool.exe`
(fourni par le SDK Windows). Relever l'empreinte SHA-1 du certificat :

```powershell
Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Format-List Subject, Thumbprint
```

Mise en place (une fois) :

1. Copier le modèle en un fichier local, ignoré par Git :

   ```powershell
   Copy-Item src-tauri/tauri.sign.conf.example.json src-tauri/tauri.sign.conf.json
   ```

2. Dans `src-tauri/tauri.sign.conf.json`, remplacer `certificateThumbprint` par l'empreinte
   relevée (et au besoin l'URL d'horodatage).

Construire un installeur signé (la surcharge est fusionnée par-dessus `tauri.conf.json`,
le build par défaut reste non signé) :

```powershell
npx tauri build --bundles msi --config src-tauri/tauri.sign.conf.json
```

Tauri appelle alors `signtool` pour signer `navforensics.exe` **et** le `.msi`, avec
horodatage (la signature reste valide après l'expiration du certificat). Vérifier :

```powershell
signtool verify /pa /v "src-tauri/target/release/bundle/msi/NavForensics_<version>_x64_en-US.msi"
```

Si un antivirus signale quand même un faux positif, le soumettre à l'éditeur concerné
(Microsoft via le portail de soumission, les autres via VirusTotal ou leur formulaire) :
c'est la procédure d'allowlisting, et non l'obfuscation, qui résout durablement le problème.

## Tester le cœur Rust

```powershell
cargo test -p navforensics-engine
```

## Fonctionnalités

### Navigateurs et artefacts

- **Chromium** : History (historique, visites, téléchargements, recherches), Cookies, Web Data (autofill), Login Data (métadonnées), Bookmarks, Shortcuts, Top Sites, Favicons, Preferences, Session (SNSS).
- **Navigateurs reconnus par signature de chemin** : Google Chrome, Microsoft Edge, Brave, Opera / Opera GX, Vivaldi, Yandex, Arc, Chromium, **Tor Browser** (profil reconnu par le chemin ou par le contenu de `prefs.js`, y compris dossier renommé ; `Data/Tor/state` et `torrc` analysés), **Mi Browser** (`browser2.db`), Samsung Internet, UC Browser, y compris les paquets Android (`com.*`) et les conteneurs iOS.
- **Firefox** et dérivés (**LibreWolf, Waterfox, Floorp, Zen, Mullvad Browser**) : places, cookies, formhistory, logins.json, favicons, sessionstore, permissions.sqlite, SiteSecurityServiceState (txt / bin), IndexedDB (`storage/default/*/idb`).
- **Chromium (suite)** : Network Action Predictor, IndexedDB (`*.indexeddb.leveldb`), cache HTTP lu par son index (blockfile `index`/`data_n`/`f_xxxxxx` et Simple cache `<hash>_0`).
- **Safari** : History.db, Downloads.plist, Bookmarks.plist (macOS et iOS), BrowserState.db (onglets ouverts iOS, navigation privée).
- **Windows** : flux `Zone.Identifier` des fichiers téléchargés (URL et page d'origine).
- **Internet Explorer / Edge Legacy** : `WebCacheV01.dat` (base ESE/EDB) lue par un parseur Rust pur — historique, cache, cookies, stockage DOM, avec le compte Windows isolé dans une colonne dédiée.
- **Mots de passe Firefox** : déchiffrement des identifiants enregistrés (`key4.db` + `logins.json`), schémas 3DES-CBC et AES-256-CBC / PBES2, mot de passe maître optionnel. Lecture seule sur copie.

### Images E01 / brutes

Extraction directe des artefacts de navigateurs depuis une image forensique E01 (EWF, crate `ewf`) ou brute (`.dd`/`.001`/`.raw`), ou d'un disque virtuel **VHD / VHDX** (`.vhd`, `.vhdx`, `.avhdx` : fixe, dynamique ou de différenciation — la chaîne de parents est suivie ; un parent introuvable par son chemin d'origine est cherché sous son nom dans le dossier de l'image), ou d'une image logique **AD1** (FTK Imager « Custom Content Image », segments `.ad2`… compris, crate `ad1-core` ; les fichiers de navigateur sont copiés avec leur arborescence puis triés comme un dossier — un AD1 chiffré ADCRYPT est refusé avec un message explicite) : partitions MBR/GPT, volume NTFS en lecture seule (crate `ntfs-core`), parcours des profils sous `Users/<user>/AppData` (Chromium et variantes Yandex/Opera, Firefox, IE/Edge Legacy).

Sont aussi extraits, pour chaque profil Chromium et sur tous ces systèmes de fichiers : `Sync Data/LevelDB`, `Local Storage/leveldb`, le `chrome.storage` de l'extension Media Router et leurs équivalents SQLite des anciens Chrome (`SyncData.sqlite3`, `*.localstorage`).

Plusieurs images peuvent être chargées en une fois. **Fichier › Ajouter une source** nomme le scellé, accepte plusieurs images ou dossiers et propose l'**analyse approfondie** : parcours de tout le volume (hors Windows / Program Files) pour retrouver un Tor Browser déplacé ou renommé (arborescence, exécutables, `prefs.js` Tor, `state`, `torrc`) et les adresses `.onion` — en clair, obfusquées, inversées ou en base64, somme de contrôle v3 vérifiée — dans les documents (docx, xlsx, pptx, odt, epub, pdf, txt, html, UTF-16). Les résultats apparaissent sous « Analyse approfondie » et dans la vue Dark web.

**Fichier de cas (`.nfcase`)** : Fichier › Enregistrer le cas conserve les sources, les informations du dossier, les marquages et les empreintes SHA-256 ; Ouvrir un cas recharge tout et signale les sources introuvables ou dont l'empreinte a changé.

**Clichés instantanés (VSS)** : chaque cliché d'un volume NTFS est relu comme un volume à part (le cliché, puis les zones de différences des clichés plus récents, puis le volume actuel) ; navigateurs, P2P et activité Windows y sont extraits et leurs sources portent `VSS1_date` dans le chemin — historiques et bases tels qu'ils étaient avant un effacement. Lecteur validé sur données de synthèse, à confirmer sur image réelle avec clichés.

Limites : une image E01 est lue pour ses volumes NTFS (Windows), ext4 (Android, données applicatives) et FAT12/16/32/exFAT (clés USB, cartes SD : tout dossier contenant un profil de navigateur est extrait, y compris les navigateurs portables). Les volumes **APFS** (iOS, macOS) et **F2FS** (Android récent) sont détectés mais ne sont pas lus : pour ces artefacts, extraire le système de fichiers (Cellebrite FFS, GrayKey, checkm8…) puis l'ouvrir avec « Dossier ». Le panneau d'aide liste les chemins à extraire.

### Logiciels P2P

Bloc **« P2P »** dans la colonne de gauche, sous les navigateurs, affiché dès qu'un logiciel est trouvé (image E01 / VHD / AD1 ou dossier) : un nœud par logiciel avec sa **version** et sa **date d'installation**, puis un sous-onglet par artefact.

- **Version / installation** : ressource de version de l'exécutable principal (`emule.exe`, `Shareaza.exe`, `qbittorrent.exe`…) et date de modification du désinstalleur (`Uninstall.exe`, `unins000.exe`, `uninst.exe`, écrit à l'installation ; date conservée à l'extraction depuis l'image) ; à défaut `AppVersion` + `statsDateTimeLastReset` (eMule), journal qBittorrent, `born_on` (µTorrent `settings.dat`).
- **eMule / aMule** : `known.met` (fichiers téléchargés ou partagés, conservés après suppression ; liens ed2k), `*.part.met` et `downloads.txt` (téléchargements en cours), `AC_SearchStrings.dat` et `StoredSearches.met` (recherches et résultats, pairs), `shareddir.dat` / `sharedfiles.dat`, `server.met`, `clients.met`, `emfriends.met`, `preferences.ini` / `amule.conf` (pseudo, dossiers), `preferences.dat` (hash utilisateur), `statistics.ini`, `*.emulecollection`.
- **Shareaza**  `Library1/2.dat` (bibliothèque partagée avec SHA1 / Tiger / MD5 / ED2K / BTH, fichiers récents, fichiers fantômes retirés, dernier torrent partagé), `Searches.dat` (recherches, résultats par pair : adresse, logiciel, pseudo), `Profile.xml` (pseudo, GUID), `Incomplete/*.sd`, collections.
- **BitTorrent** : `*.torrent` (contenu, info-hash calculé, trackers, lien magnet), `*.fastresume` (qBittorrent / libtorrent), `*.resume` (Transmission), `resume.dat`, `settings.dat`, `dht.dat` (µTorrent / BitTorrent : pairs, nœuds DHT, IP externe), `qBittorrent.ini`, `qbittorrent.log` ; FrostWire / LimeWire (`*.props`).
- **Synthèse P2P** : une vue regroupant tout (logiciel, version, installation, artefact, élément, date), exportable en CSV / XLSX et proposée dans les rapports HTML / PDF / XLSX ; la base SQLite contient tous les artefacts et 10 requêtes P2P dans sa bibliothèque.
- **Registre Windows** : ruches `NTUSER.DAT`, `SOFTWARE` et `SYSTEM` extraites de l'image (ou registre de la machine avec « Ce poste », en lecture seule) — clés de désinstallation (`DisplayVersion`, date = dernière écriture de la clé, `InstallLocation`), exécutions UserAssist (nombre, dernière exécution, temps au premier plan), dernière exécution BAM, démarrage automatique (`Run`), associations `magnet` / `ed2k` / `.torrent`, règles du pare-feu, `.torrent` ouverts (`RecentDocs`) et toutes les valeurs des clés des éditeurs (`Software\Shareaza`, `BitTorrent`…). Lecteur de ruches sans dépendance (`registry.rs`).
- **Ce poste** : l'auto-détection cherche aussi les fichiers P2P (Users, Program Files) et lit le registre de la machine.
- Limites : journaux de transactions des ruches non rejoués ; `UsrClass.dat` non lu sur une image ; fichiers chiffrés d'Ares non pris en charge ; dates du journal qBittorrent en heure locale du poste.

### Activité Windows

Bloc **« Activité Windows »** dans la colonne de gauche (images E01 / VHD / AD1, dossiers, « Ce poste ») ; `Recent`, `Prefetch` et les dossiers de Jump Lists forment chacun **une seule source**.

- **Prefetch** (`Windows\Prefetch\*.pf`, versions XP à 11, compressés « MAM » décompressés par l'API Windows) : programme, nombre d'exécutions, dernière exécution et les 7 précédentes, documents de l'utilisateur chargés au lancement.
- **Amcache.hve** : exécutables vus par le système (chemin, SHA-1, éditeur, produit, version, date de compilation), même supprimés depuis, et applications installées (formats Windows 10+ et 7/8).
- **Raccourcis LNK** (`Recent\*.lnk`) : cible et ses dates, arguments, volume (type, numéro de série, nom), machine NetBIOS et adresse MAC d'origine, SHA-256 de chaque raccourci.
- **Jump Lists** (`AutomaticDestinations` conteneur OLE + DestList Windows 7 à 11, `CustomDestinations`) : éléments récents par application, dernier accès, nombre d'accès, épinglage, machine.
- **Windows Timeline** (`ActivitiesCache.db`) : applications, fichiers et pages ouverts, durée au premier plan, presse-papiers synchronisé ; utile sur Windows 10 (Windows 11 n'y garde que des activités système).
- Limites : **SRUM** (`SRUDB.dat`) est repéré mais pas encore lu (base ESE à pages de 4 Kio) ; en live, Prefetch, Amcache et SRUM sont verrouillés ou réservés aux administrateurs et sont ignorés.

### Chemins de profils (aide intégrée)

Le panneau d'aide donne le référentiel des chemins de profils :
- **Bureau** : Windows Vista à 11 (26H2) avec la conversion pour Windows XP, macOS et Linux, pour les navigateurs usuels ;
- **Mobile** : iOS 14 à 27 (conteneurs d'application, identifiants de bundle) et Android 12 à 16 (paquets sous `/data/data/`).

### Vues de synthèse

- **Chronologie interactive** : frise de sélection sous les courbes multi-séries (type d'évènement), zoom à la molette ou au double-clic, sélection à la souris, déplacement au clic droit, infobulles au survol (date, nombre, détail par série), passage aux barres verticales sous 3 jours de fenêtre, axe de dates qui s'adapte au zoom. La frise est disponible sur toutes les vues datées (historiques, visites, termes recherchés, téléchargements…) et filtre le tableau.
- **URL décodées** : liens magnet et ed2k ouverts dans le navigateur, vidéos YouTube avec la position de lecture, Google Maps (itinéraires étape par étape, lieux, recherches, coordonnées).
- Regroupement par domaine, statistiques, histogramme horaire, termes recherchés, cookies Google Analytics, services en ligne, liens signalés.
- **Pattern of life** : heatmap jour × heure (24 h), selon le fuseau de la barre d'outils (UTC / locale).

### Colonne Résultats

Chaque entrée affiche son nombre d'éléments entre parenthèses.

- **Éléments d'identité** : reconstitués depuis l'autofill et les formulaires, avec validation (Luhn pour les cartes, NIR, IBAN, plaque, téléphone). Ils sont regroupés en catégories dépliantes — moyens de paiement, téléphones, emails, adresses, identité civile, sécurité sociale, véhicules, autres — et chaque catégorie se déplie sur ses types, avec leur nombre.
- **Recherches / mots-clés** : n'affiche que les **éléments marqués** issus de la recherche par mots-clés et de la recherche globale. Le libellé indique le nombre d'éléments tagués et le nombre trouvés. Marquer un résultat en retient l'intégralité (mot-clé, liste, colonne, valeur trouvée) ; le rapport comporte une section listant les mots-clés à réponse positive marqués.
- **Mots de passe Firefox** : identifiants déchiffrés (URL, identifiant, mot de passe, source), marquables, exportables et repris dans le rapport (case « Mots de passe »).
- **Liste de surveillance (IOC)** : import d'une liste d'indicateurs (domaines, URLs, emails, adresses crypto, numéros, mots-clés ; un par ligne, type déduit ou imposé par `valeur | type`), recherche automatique dans toutes les sources, vue « Correspondances IOC » et section dédiée dans le rapport.
- **Top des domaines** : domaines classés par nombre de visites cumulées sur tous les navigateurs, avec le détail par navigateur et les dates de première et dernière visite.
- **Dark web (.onion)** : adresses `.onion` (v2 et v3) et `.i2p` relevées dans toutes les données (historique, favoris, cookies, sessions…), avec le navigateur utilisé (Tor Browser reconnu par le chemin du profil), le nombre d'occurrences et les dates de première et dernière utilisation.
- **Réseaux sociaux / messageries** et **Stockage cloud** : accès aux services correspondants (Facebook, Instagram, X, TikTok, WhatsApp Web, Telegram… ; Dropbox, Google Drive, OneDrive, iCloud, MEGA, WeTransfer…).
  - **Une sous-ligne par application** (WhatsApp, Snapchat, Discord, Facebook / Messenger, Instagram, Telegram, X, TikTok, LinkedIn, Reddit) : compte connecté (cookies `c_user`, `ds_user_id`, `twid`… — identifiant utilisateur en clair sous Firefox, présence seule sous Chromium où la valeur est chiffrée), sessions ouvertes, identifiants enregistrés, contacts (numéros `wa.me` / `api.whatsapp.com`, comptes WhatsApp `…@c.us`, e-mails relevés dans IndexedDB), profils consultés (nom repris du titre de la page), conversations, groupes, serveurs / salons, invitations (`chat.whatsapp.com`, `discord.gg`, `t.me/+`), publications, fichiers reçus ou téléchargés (téléchargements, Zone.Identifier, pièces jointes Discord), pages visitées. Chaque élément est agrégé : occurrences, première et dernière date, navigateurs, URL d'exemple.
- **Appareils synchronisés** : appareils déclarés sur le compte de synchronisation Chromium (`Sync Data/LevelDB`, ou `Sync Data/SyncData.sqlite3` des anciens Chrome) : nom, type, fabricant, modèle, version, date de dernière mise à jour.
- **Appareils Cast découverts** : appareils de diffusion (Chromecast, TV…) mémorisés par l'extension Chrome Media Router (`pkedcjkdefgpdelpbcmbmeomcjbeemfm`) dans son Local Storage (LevelDB, ou `.localstorage` SQLite des anciens Chrome) et son `chrome.storage` : nom, modèle, adresse IP, réseau. Les clés `mr.temp.*` / `mr.persistent.*` (JSON) sont analysées ; les IP isolées sont signalées à recouper.
- **Comptes synchronisés & extensions** : compte de synchronisation lié au profil (Chromium `account_info`, Firefox Sync) et extensions installées avec leurs permissions (`Extensions/` + manifestes, `extensions.json` Firefox).
- **Derniers onglets ouverts** (sessions Chromium et Firefox/Tor, avec titre, date et état Ouvert / Fermé / Session précédente) et sa sous-partie **Onglets encore ouverts** (dernière session de chaque profil).
- **Téléchargements**, **Géolocalisations** (une seule vue, sans doublons : adresses saisies, recherches cartographiques et coordonnées GPS extraites des URLs, avec carte Leaflet intégrée, sans fond tant que le chargement d'OpenStreetMap n'est pas accepté ; les liens OSM s'ouvrent dans le navigateur), **VPN détectés**, **Récupérés (supprimés)**, **Crypto-actifs**.
- **Envois de fichiers (uploads)** : dossier ouvert pour un envoi, par site et daté (Firefox `content-prefs.sqlite` — `browser.upload.lastDir`, aussi dossier de téléchargement et zoom par site ; Chromium `Preferences` — dernier dossier du sélecteur, dossiers accordés aux sites), pages d'envoi (YouTube Studio, TikTok Studio, WeTransfer, SwissTransfer, VirusTotal, GitHub, imgur, rédaction Gmail / Outlook…), liens de partage créés ou reçus (WeTransfer, MEGA, Google Drive, Dropbox, OneDrive…) et espaces de fichiers personnels ; classés Fort / Moyen / Indice. Le navigateur ne conserve pas le contenu envoyé.
- **Traces qui survivent à l'effacement** :
  - **URLs saisies au clavier** (transition « Saisie URL ») et **Saisies barre d'adresse** (texte tapé → page choisie : Network Action Predictor, `moz_inputhistory`) ;
  - **Effacements détectés** : identifiants manquants dans les tables de visites et de téléchargements, et compteur `sqlite_sequence` supérieur au dernier identifiant ; les dates voisines bornent la période effacée (un trou en début de table peut venir de l'expiration automatique) ; date du dernier « Effacer les données de navigation » (Chromium `browser.last_clear_browsing_data_time`, aussi dans la chronologie), cases et période de la fenêtre d'effacement, effacement à la fermeture, navigation privée permanente et historique désactivé (`Preferences`, `prefs.js`) ;
  - **Visites synchronisées** : colonne « Origine » des visites Chromium (Locale, Synchronisée, Extension, Importée — table `visit_source`, GUID de l'appareil d'origine) et vue des visites reçues d'un autre appareil ;
  - **Temps passé par page** (Firefox 90+, `moz_places_metadata`) : temps de lecture, de frappe, touches, défilement, recherche d'origine et page précédente ;
  - **Chemins de navigation** : colonne « Venant de » des visites et suite des pages menant à chaque page finale (recherche → site → page) ;
  - **Interactions par site** (Chromium DIPS) et **Médias lus** (Media History : titre, artiste, position, temps regardé), **Historique Edge** (WebAssistDatabase) ;
  - **Sites HTTPS mémorisés Chromium** (`TransportSecurity`, hôtes retrouvés depuis l'historique et les cookies) et **Serveurs contactés** (`Network Persistent State`) ;
  - **Safari** : `Cookies.binarycookies`, onglets iCloud d'autres appareils (`CloudTabs.db`), onglets fermés récemment ;
  - **URLs saisies (registre)** : Internet Explorer / Edge Legacy, `NTUSER.DAT` TypedURLs et TypedURLsTime ;
  - **Liens visités** (Chromium `Visited Links`) : URL du profil dont l'empreinte figure dans la table, visitées même après effacement de l'historique ;
  - **Notifications** : Windows `wpndatabase.db` (texte, application, navigateur) et Chromium `Platform Notifications` ;
  - **Cache Firefox** (`cache2`) : URL, récupérations, statut HTTP, type, serveur ;
- **P2P (compléments)** : Deluge `torrents.fastresume`, Vuze `downloads.config`, flux RSS µTorrent `rss.dat` ; vue **Partage et diffusion** ; vue **Du navigateur au logiciel P2P** (magnet / ed2k / .torrent retrouvés par empreinte) ; listes d'empreintes **Project VIC / VICS** dans la liste de surveillance ;
- **Export Timesketch / Plaso** : chronologie complète en CSV UTC ;
  - **Engagement par site** et lecture de médias (`Preferences`), **Autorisations par site** (`permissions.sqlite`), **Sites HTTPS mémorisés** (HSTS, `SiteSecurityServiceState`) ;
  - **Origine des téléchargements** : flux NTFS `Zone.Identifier` (zone, URL, page d'origine) relevés dans l'image E01 (Users, hors AppData) ou en auto-détection (Téléchargements, Bureau, Documents).
- **Cache (index)** : URL, date de réponse, statut HTTP, type, serveur et fichier de contenu de chaque élément du cache Chromium (le carving complète).
- **Applications web (IndexedDB)** : e-mails, numéros / comptes (WhatsApp `…@c.us`), URL et textes extraits des bases IndexedDB par origine (WhatsApp Web, Telegram, Discord, messageries web…).
- **Éléments marqués** : récapitulatif de tous les marquages, avec chemin complet de la source et date du fichier.

### Navigation et interface

- Barre de menus : **Fichier** (Fichiers, Dossier, Image(s), Cache, Cache média/HTML, Auto-détection, Ajouter une source, Ouvrir / Enregistrer le cas, Vider, Quitter), **Analyse** (mots-clés, IOC, sources), **Cas** (informations du dossier, marquages), **Affichage** (thème, cookies / autofill, résultats vides, raccourcis), **Export** ; le fuseau (UTC / heure locale) reste dans la barre d'outils.
- Écran d'accueil (quatre boutons, derniers cas), glisser-déposer d'images, dossiers, bases ou cas `.nfcase`, nom du cas et des images dans la barre de titre, bouton **Annuler** pendant un chargement (rien n'est conservé à moitié).
- Colonne Résultats en groupes repliables (Vue d'ensemble, Activité, Identité et comptes, Fichiers et envois, Anonymisation et risques, Technique, Recherches et marquages), entrées vides masquées, recherche de vue ; préférences mémorisées (thème, fuseau, dépliage, largeur).
- Bandeau « Filtres actifs » ; plage de dates dans le fuseau affiché ; fenêtres fermées par Échap ou bouton seulement (confirmation si saisie en cours).
- Clavier : Ctrl+F, Ctrl+O / Ctrl+S, flèches / Pg / Début / Fin, Maj+flèches et Maj+clic, Ctrl+A, Ctrl+C, Entrée (détail), ← → (ligne précédente / suivante dans le détail), M (marquer), Échap.
- Arborescence repliable des navigateurs trouvés (badges de couleur), sous-catégories dépliantes (historiques, favoris…).
- Colonne de navigation redimensionnable à la souris.
- Table virtualisée avec tri par colonne, filtre plein texte, détail par ligne, marquage des éléments probants, colonnes qui s'adaptent à la largeur de la fenêtre.
- Thèmes sombre / clair / contraste ; fuseau UTC ou local (local par défaut).

### Recherche par mots-clés

Recherche libre et listes thématiques éditables. Les listes sont conservées dans le navigateur de l'application. Dans les résultats et dans le détail d'une ligne, le mot-clé trouvé est surligné en jaune et souligné (sans distinction de majuscules, comme la recherche).

### Récupération des enregistrements supprimés

Carving de l'espace libre SQLite (freelist, blocs libres intra-page, zone non allouée) et des versions anciennes de pages du journal `-wal`, pour reconstituer l'historique, les téléchargements et cookies effacés (URL, titre, horodatage quand reconstituables).

### Crypto-actifs

Extraction des adresses (Bitcoin legacy/P2SH/bech32, Ethereum/EVM, Litecoin, Tron, Monero, XRP, Dogecoin, Bitcoin Cash), détection des plateformes fréquentées (exchanges, wallets web, explorateurs de blocs, mixeurs) et repérage de phrases mnémoniques (seed) possibles dans les champs de formulaire.

### Sources et exports

- Version et date d'installation du navigateur déduites du profil ; forçage manuel du navigateur attribué à un scellé.
- Exports : menu groupé CSV / XLSX / base SQLite / rapport. Rapport **HTML** ou **PDF** (en-tête de dossier, tableau des sources avec version/installation/SHA-256, et une case à cocher par catégorie de la colonne Résultats : identité, téléchargements, top des domaines (100 premiers), réseaux sociaux, stockage cloud, dark web, géolocalisations, VPN, récupérés, crypto-actifs, mots de passe (Firefox déchiffrés, métadonnées Chromium), recherches par mots-clés, médias consultés, IOC, comptes et appareils synchronisés, appareils Cast, extensions, pattern of life, carte — et éléments d'identité retenus). Empreinte SHA-256 calculée pour chaque fichier produit.
- **Choix des résultats commun à tous les exports** (Export › Rapport HTML / PDF, classeur XLSX, base SQLite) : une case par section et par résultat — y compris onglets ouverts, URLs saisies, effacements détectés, traces persistantes, origine des téléchargements, cache (index), IndexedDB et chaque application de réseau social / messagerie — et une case **Tout cocher / tout décocher**. Le **classeur XLSX** contient une feuille par résultat coché ; la **base SQLite** ajoute une table `res_…` par résultat coché ; le rapport HTML / PDF limite chaque résultat supplémentaire à 5 000 lignes (mention dans le rapport). Les sous-vues des réseaux sociaux (une section par application) suivent directement la section « Réseaux sociaux / messageries » du rapport.

> **Note sur les éléments déduits.** Le carving ne récupère qu'une fraction du supprimé (pages recyclées et en-têtes écrasés définitivement perdus — limite commune à tous les outils). Les adresses crypto sont validées par motif, non confrontées à la chaîne ; les phrases mnémoniques sont signalées par heuristique. Les éléments d'identité sont reconstitués par motif et validation. Tous ces éléments sont des indices à recouper avec les artefacts bruts.

> **Note sur le déchiffrement Firefox.** Le déchiffrement suit l'algorithme NSS de référence. Il doit être vérifié sur un profil réel avant usage probatoire.

### Base SQLite unique

Bibliothèque de requêtes (table `bibliotheque`) couvrant aussi les ajouts récents : effacements détectés, sites présents dans les traces persistantes mais absents de l'historique, URLs saisies, autorisations, HSTS, origine des téléchargements (Zone.Identifier) et fichiers sans trace dans l'historique, cache, IndexedDB (contacts, textes), comptes de réseaux sociaux connectés, liens wa.me, invitations de groupes, profils Facebook consultés, activité par réseau social, onglets encore ouverts, .onion, logiciels P2P (installation et version, known.met, téléchargements en cours, recherches, bibliothèque Shareaza, torrents, recherche d'un hash, identité réseau). La vue `v_lignes` expose chaque ligne avec son navigateur, sa source et sa catégorie (`json_extract(valeurs, '$."Colonne"')`).

- Menu **Export › Base SQLite (tous navigateurs)** : tous les artefacts chargés dans un seul fichier SQLite.
- Tables `artefacts`, `categories` et `lignes` (contenu brut, JSON), reliées par clés étrangères ; tables de synthèse `chronologie`, `telechargements`, `domaines`, `medias_consultes` reliées aux sources par la colonne `navigateur` ; table `bibliotheque` de requêtes prêtes à l'emploi ; table `meta`.
- Le schéma illustré se trouve dans **Aide › SQLite**.

### Médias consultés

- Colonne Résultats › **Médias consultés** : images et vidéos dont l'URL figure dans l'historique (classement par extension), avec date, navigateur et domaine.
- « Charger les vignettes » associe les médias d'un dossier de cache à leur URL d'historique ; une vignette s'affiche quand le média est présent dans le cache, sinon le type est indiqué.

### Tableaux

- En-têtes et ligne de filtres figés : ils restent visibles pendant le défilement, pour trier, filtrer ou redimensionner sans remonter en haut du tableau.
- Bord de colonne visible : un trait au bord droit de chaque en-tête (surligné au survol) marque la poignée à glisser pour élargir ou rétrécir la colonne ; les bords se prolongent dans les lignes.
- Colonnes déplaçables par glisser-déposer de l'en-tête ; l'ordre est mémorisé par type de vue.
- Filtre texte par colonne (ligne sous les en-têtes), cumulable avec les autres filtres.
- Double-clic sur la poignée à droite d'un en-tête : la colonne s'ajuste à la largeur de son texte le plus long.
- Tailles affichées en octets, Ko, Mo ou Go (base 1024), valeur exacte en octets au survol ; tri numérique, exports en octets.
- Clic droit sur une ligne, ou sur une sélection (Ctrl+clic) : **Copier la ligne / les lignes** place en-têtes et valeurs, séparées par des tabulations, dans le presse-papiers (collage direct dans Excel ou un rapport).

## Avertissement d'usage

Outil destiné à un cadre d'investigation judiciaire. Travaillez sur une copie de travail du scellé, documentez les empreintes SHA-256 dans la procédure, et recoupez les éléments déduits (identité, VPN, géolocalisations, mots de passe déchiffrés) avec les artefacts bruts avant toute qualification.
