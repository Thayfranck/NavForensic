# Changelog — NavForensics

Toutes les modifications notables de NavForensics sont consignées ici.
Format inspiré de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/) ;
le versionnement suit [SemVer](https://semver.org/lang/fr/) à partir de 2.x.

## [2.36.1]

### Corrigé
- **Marquer un élément ne réinitialise plus le tableau** : après un marquage (lien suspect, fichier…),
  les largeurs de colonnes réglées, le tri, les filtres de colonnes et la position de défilement
  sont conservés. Ils ne sont remis à zéro qu'en changeant de vue.

## [2.36.0]

### Ajouté
- **Mot-clé surligné** dans les résultats de recherche par mots-clés : chaque occurrence du mot trouvé
  est surlignée en jaune et soulignée, dans le tableau et dans le détail de la ligne. La comparaison
  ignore les majuscules, comme la recherche.

## [2.35.0]

### Ajouté
- **« Limites rencontrées »** (groupe Technique) : ce que l'outil sait ne pas avoir lu, ou avoir lu en
  partie. Erreurs de chargement, dossiers refusés, volumes BitLocker, non reconnus ou endommagés, sources introuvables ou modifiées à l'ouverture d'un cas, segments
  AD1 absents, volumes APFS / F2FS, pages illisibles, plafonds atteints, profils non déchiffrés.
  Présente dans les rapports HTML et PDF, et dans la table `limites` de la base SQLite, quelles que
  soient les cases cochées.
- **Bandeau « Résultat partiel »** sur la liste de surveillance (IOC) et les mots de passe Firefox et
  Chromium. Un profil Firefox protégé n'empêche plus de voir qu'il a échoué quand d'autres réussissent.

### Modifié
- **Carte sans accès réseau par défaut** : les repères s'affichent sans fond. Le fond OpenStreetMap se
  charge sur demande, pour la session. Dans le rapport HTML, la carte en ligne est décochée par
  défaut et « Tout cocher » ne l'active pas ; le tableau des coordonnées reste présent.

### Corrigé
- **Deux fenêtres ouvertes** : la seconde effaçait les fichiers extraits par la première. Chaque
  fenêtre a désormais son dossier temporaire verrouillé. Ne pas ouvrir une version antérieure en même
  temps : elle efface encore toutes les extractions à son démarrage.
- Carte : l'icône des repères ne s'affichait pas.
- Le relevé Zone.Identifier de « Ce poste » restait dans le dossier temporaire.

### Connu
- Pas encore signalés dans les limites : un fichier d'une image écarté à cause de sa taille ou dont
  l'extraction échoue, et un journal `-wal` qui n'a pas pu être copié.
- Un écart d'empreinte constaté à l'ouverture d'un cas n'est plus signalé si ce cas est ensuite
  réenregistré : les empreintes du moment remplacent les anciennes.

## [2.34.0]

### Modifié
- **Détail d'une ligne : « Dernière visite »** remplace « Dernière modif. ». Date de la dernière
  visite de la page dans l'historique du même profil de navigateur ; à défaut (cookie,
  identifiant…), dernière visite du domaine, signalée « (domaine) ».

## [2.33.0]

### Ajouté
- **Clic droit › « Aller à l'emplacement »** sur un résultat de recherche (globale ou par
  mots-clés) : ouvre la catégorie d'origine dans la colonne de gauche et sélectionne la ligne.

### Corrigé
- **« Dernière modif. » du détail** : date du fichier d'origine, et non plus celle de
  l'extraction, pour les extractions téléphone et l'analyse approfondie. Date absente de la
  source : « — ».
- **Images NTFS** : date lue dans `$STANDARD_INFORMATION` (celle de l'Explorateur) au lieu de
  l'index du dossier, parfois périmé.

## [2.32.0]

### Ajouté
- **Extractions téléphone : Cellebrite UFED (.zip Full File System, .ufdr) et GrayKey (.zip)**,
  nouveau type de source. L'archive est lue sans être décompressée : son index suffit
  (zip64 de plusieurs centaines de milliers d'entrées compris). Pour un .ufdr, les chemins
  d'origine sont retrouvés dans `report.xml` (plusieurs minutes sur un gros rapport).
  - Android : Chrome, Edge, Samsung Internet, Opera, Firefox, Tor Browser et Mi Browser, pour
    chaque utilisateur (dont le Dossier sécurisé Samsung, `user95/` dans le chemin).
  - iPhone : Safari (historique, onglets, favoris) ainsi que Chrome et Edge iOS dans leur
    conteneur d'application.
  - L'analyse approfondie (Tor dissimulé, liens .onion) fonctionne aussi sur l'archive.
- **Safari iOS 17+ : `SafariTabs.db` (onglets ouverts par groupe d'onglets, date de dernière
  consultation) et `Bookmarks.db` (favoris)**, au schéma WebBookmarks, y compris les entrées
  marquées supprimées.
- **Firefox Android récent (« Fenix »)** : historique, visites et marque-pages lus dans le
  nouveau schéma (compteurs local et distant, dates en millisecondes).
- **Téléchargements Firefox et Tor Browser** (annotations `moz_annos` de places.sqlite) : fichier
  de destination, URL source, début, fin, taille, état, et « fichier supprimé depuis ». Ils
  rejoignent la vue Téléchargements commune.
- **Téléchargements Chromium** : URL réellement téléchargée (dernier maillon de la chaîne de
  redirections `downloads_url_chains`), page référente, fichier ouvert ou non, et avertissement
  de danger (`danger_type`), dont « conservé malgré l'avertissement ». La vue Téléchargements
  commune affiche une colonne « Danger / état ».
- **`Login Data For Account`** (Chrome 2023+ : mots de passe enregistrés dans le compte Google) :
  extrait des images et du poste, étiqueté à part, et inclus dans le déchiffrement des
  identifiants comme `Login Data`.
- **Visites Chromium › « Premier plan (s) »** : temps où la page était réellement affichée
  (`context_annotations`), à côté de la durée d'ouverture déjà présente (onglet en arrière-plan
  compris).
- **Collections Edge** (`Collections/collectionsSQLite`) : pages mises de côté par l'utilisateur,
  avec le nom de la collection, l'URL et les dates d'ajout et de modification.
- **`Extension Cookies`** (cookies propres aux extensions Chromium) : extraits et étiquetés.
- **Vue « Sessions de navigation »** : visites de tous les navigateurs regroupées en plages
  d'activité continue (nouvelle session après 30 min sans visite), avec début, fin, durée,
  nombre de visites, navigateurs et cinq domaines principaux. Exportable comme les autres vues.
- **Vue « Disparu depuis un cliché VSS »** : entrées présentes dans une base au moment d'un
  cliché instantané et absentes de la même base aujourd'hui (visites et téléchargements comparés
  sur URL et date, autres catégories sur l'URL). Indice d'effacement, postérieur à la date du
  cliché.
- **Fichier d'échange** (option à cocher pour une image, à part de l'analyse approfondie) :
  `pagefile.sys` et `swapfile.sys` lus par blocs de 32 Mio (UTF-8 et UTF-16), adresses .onion
  reprises dans la vue Dark web avec leur position dans le fichier, et tableau de couverture.
  `hiberfil.sys` (compressé) n'est pas traité.

## [2.31.3]

### Ajouté
- **Analyse approfondie › Couverture de l'analyse** : nombre de fichiers lus en entier, ignorés
  car plus gros que 32 Mio, en zone système (noms et configuration Tor seulement), à extension
  exclue (nom seul), et parcours interrompu (annulation, garde-fou). Un second onglet,
  « Fichiers non examinés (taille) », liste le chemin et la taille de chacun. Les deux figurent
  dans le rapport, pour indiquer dans un PV ce qui n'a pas été examiné et pourquoi.

### Corrigé
- **Tor Browser dans une image E01** : seuls les fichiers à la racine du profil étaient copiés.
  Le cache disque (`cache2`), les sauvegardes de session (`sessionstore-backups`) et les bases
  IndexedDB (`storage/default/*/idb`) le sont maintenant, comme pour Firefox. Une image trouve
  désormais autant de liens .onion que le dossier Tor extrait et ajouté à la main.
- **Dossiers NTFS vus vides dans une image** : quand NTFS range la liste des attributs d'un
  dossier hors de sa fiche MFT (dossier aux nombreux attributs, comme `profile.default` de Tor
  Browser), ce dossier paraissait vide, donc rien n'en était extrait (places.sqlite, favicons…),
  ni par l'extraction ni par l'analyse approfondie. Sur un cas réel, l'image donne maintenant
  les mêmes 54 adresses .onion que le dossier Tor extrait à la main.
- **Sauvegardes de favoris** (`bookmarkbackups`) copiées depuis une image pour Firefox et Tor.
- **Tor dissimulé ou renommé** (repéré par l'analyse approfondie) : même copie complète du
  profil (cache2, sauvegardes de session, IndexedDB) ; seuls les fichiers de premier niveau
  étaient copiés.

## [2.31.2]

### Modifié
- **Fichier › Image(s)…** ouvre la fenêtre « Ajouter une source » préremplie (nom = première
  image, type Image(s)) : la case « Analyse approfondie » (Tor dissimulé, liens .onion dans
  les documents) y est proposée. Avant, ce raccourci chargeait sans jamais l'offrir, d'où des
  liens .onion manquants par rapport à un chargement par « Ajouter une source ». Le
  glisser-déposer d'une image charge toujours directement.

## [2.31.1]

### Corrigé
- **Image sans donnée exploitable** (disque de données sans dossier `Users`, par exemple un VHD
  de stockage) : le chargement se terminait sans aucun message. L'image indique maintenant les
  volumes lus et qu'aucun profil n'y a été trouvé, en rappelant qu'une image de disque contenue
  dans le scellé (.vhd, .vhdx, .E01…) doit être extraite puis ouverte à part.

### Ajouté
- **Un niveau par utilisateur** dans la liste des navigateurs : quand un navigateur est utilisé
  par plusieurs comptes Windows, chaque compte a son nœud (👤 nom), avec ses historiques,
  marque-pages, téléchargements… Le compte est lu dans le chemin (`Users\<nom>` sur le poste,
  un dossier ou un AD1 ; dossier du compte dans une image, clichés VSS compris). Un seul compte :
  affichage inchangé.

### Non couvert
- Les blocs P2P, Communications et Activité Windows ne sont pas encore découpés par utilisateur.
- Une image de disque contenue dans une autre n'est pas ouverte automatiquement.

## [2.31.0]

### Ajouté
- **Messagerie Session** (premier logiciel du bloc « Communications ») : compte (identifiant
  Session, nom affiché), conversations (type, nom, surnom, dernière activité), messages
  (conversation, expéditeur, sens, envoi, réception, texte), paramètres du compte, configuration
  et installation (version de `Session.exe`, date du désinstalleur). Trouvée dans un dossier,
  une image (E01, brute, VHD, AD1) et sur « Ce poste ».
- **Déchiffreur SQLCipher** intégré (v3 et v4, clé brute ou mot de passe), sans dépendance
  ajoutée : la base est déchiffrée page par page vers une copie temporaire, la source n'est
  jamais écrite. Le journal `-wal` (chiffré lui aussi, où se trouvent les messages les plus
  récents) est rejoué sur la copie.
- **Bloc « Communications »** dans le volet, sous le P2P, avec une synthèse : une ligne par
  compte (logiciel, version, installation, première et dernière activité, conversations,
  messages), reprise dans le rapport et les exports.
- Tout ce qui n'a pas pu être lu est noté sur l'artefact : base protégée par mot de passe,
  clé incorrecte, pages illisibles, trames du journal ignorées, erreur de lecture d'une table.
- La clé de la base et la clé privée d'identité ne sont jamais recopiées dans les résultats
  (seule leur présence est indiquée).

### Non validé
- Aucun fichier Session réel n'a servi : chemins (`%APPDATA%\Session\config.json`,
  `sql\db.sqlite`, `%LOCALAPPDATA%\Programs\Session`), profil SQLCipher (v4, clé brute)
  et colonnes (`items`, `conversations`, `messages`) écrits d'après la documentation publique.
  Le déchiffreur, lui, est vérifié contre des bases produites par SQLCipher 4.12.

### Non couvert
- Base de plus de 2 Go dans une image, un AD1 ou « Ce poste » : non extraite, sans
  avertissement (limite commune à toute l'extraction ; un dossier sur disque n'est pas concerné).
- Session protégé par mot de passe : base non déchiffrée (signalé).
- Le rapport HTML n'affiche pas encore les notes des artefacts.

## [2.30.8]

### Corrigé
- **Vignettes des médias consultés absentes (Chrome / Edge sous Windows)** : ces navigateurs
  utilisent le cache « blockfile », où les fichiers `f_xxxxxx` ne contiennent que les octets de
  l'image ; l'URL n'est que dans l'index `data_1`. Les vignettes passaient par l'URL trouvée dans
  le fichier lui-même : aucune correspondance. Elles passent désormais par l'index du cache
  (y compris les petites images rangées dans `data_N`) ; l'ancienne méthode reste en repli pour
  le Simple Cache et Firefox. Sur un cache Chrome réel : 222 vignettes sur 272 images indexées
  (les 50 restantes sont des SVG et des icônes, sans signature binaire).

## [2.30.7]

### Amélioré
- **Chargement des bases SQLite plus rapide** : chaque base était copiée trois fois (deux
  détections du type, puis la lecture), la lecture seule passant par une copie temporaire.
  La copie ouverte pour la détection est désormais réutilisée pour la lecture : une seule copie
  par base (sensible sur les gros historiques, les images E01 et les dossiers à nombreux profils).

## [2.30.6]

### Modifié
- **Interface plus sobre** : palette ardoise et un seul bleu pour la sélection ; boutons de la
  barre d'outils plats (plus de pilules) ; en-tête de tableau clair et quadrillage visible en
  thème clair ; chiffres alignés (chasse fixe) ; sélection du volet en teinte avec filet
  d'accent ; groupes du volet sans majuscules ; menus et dialogues avec ombre ; accueil aéré ;
  icônes des champs date lisibles en thème sombre. Hauteur des lignes inchangée (24 px).

## [2.30.5]

### Corrigé
- **Vignettes des médias consultés toujours en carrés noirs** : l'URL associée à une image du
  cache était tirée d'un ensemble trié (URL arbitraire du fichier), et les clés partitionnées de
  Chromium (`_dk_… … URL`) n'étaient pas comprises. L'URL de la ressource est désormais lue dans
  l'en-tête Simple Cache (clé de l'entrée, dernier jeton http) ; repli sur la dernière URL http
  du fichier.
- **Lecture de cache tronquée** : `read_capped` ne faisait qu'un `read()` (image parfois coupée) ;
  lecture complète bornée désormais.
- **Gel de l'application au chargement des vignettes** : le backend renvoyait toutes les images du
  cache (jusqu'à 90 Mo). L'interface transmet la liste des médias consultés et seules ces vignettes
  sont renvoyées, la recherche s'arrêtant dès qu'elles sont toutes trouvées.

## [2.30.4]

### Corrigé
- **Vignettes des médias en carrés noirs** : la signature image/vidéo n'était cherchée qu'au
  premier octet du fichier de cache. Le cache moderne de Chromium (Simple Cache, fichiers `f_*`)
  préfixe les octets du média par un en-tête et l'URL : la signature est désormais localisée dans
  le fichier et l'encodage part de cet offset (galerie média et vignettes des médias consultés).

## [2.30.3]

### Ajouté
- **Appareil d'origine des visites synchronisées nommé** : le GUID de l'appareil qui a créé une
  visite reçue par la synchronisation est désormais résolu en « Nom — GUID » quand le profil
  déclare cet appareil (DeviceInfo de la synchronisation), au lieu du seul identifiant base64. Le
  GUID reste affiché pour la traçabilité ; non résolu si l'appareil n'est pas déclaré.

## [2.30.2]

### Ajouté
- **Entrées app-bound (`v20`) détectées et comptées** : la vue mots de passe Chromium a une colonne
  « Statut » (« Déchiffré », « Chiffré », « App-bound (v20) — non déchiffrable ») et le rapport
  mentionne le nombre d'identifiants déchiffrés et le nombre protégés par app-bound (Chrome / Edge
  ≥ 127). L'app-bound n'est pas contourné : le faire exige l'injection dans le navigateur ou le
  masquage du binaire, écartés comme l'obfuscation.
- **Export SQLite — nouvelles requêtes de la bibliothèque** : chemins de navigation, liens visités
  absents de l'historique (Visited Links), interactions par site (DIPS), médias lus (Media History),
  sites HTTPS mémorisés (HSTS), serveurs contactés, notifications (Windows et sites), cache Firefox,
  URLs saisies (registre), visites synchronisées, temps passé par page, onglets iCloud, partage et
  diffusion P2P, chaîne navigateur → P2P.
- **Export SQLite — nouvelles tables** `partage_diffusion` et `navigateur_vers_p2p` (vues P2P
  calculées, sans catégorie d'artefact propre).

### Vérifié
- Toutes les nouvelles vues de synthèse figurent dans tous les exports : CSV / XLSX de la vue
  courante, rapport HTML / PDF / XLSX (sélecteur alimenté par `view_choices`), base SQLite (table
  `lignes` pour les catégories, tables dédiées et `res_…` pour les vues calculées) et chronologie
  Timesketch (types d'évènements « Effacement » et « Notification » inclus).

## [2.30.1]

### Ajouté
- **Mots de passe Chromium déchiffrés** (Chrome, Edge, Brave, Opera…) : sur ce poste, avec le compte
  Windows courant, la clé du `Local State` (protégée par DPAPI) sert à déchiffrer les entrées `v10` /
  `v11` en AES-256-GCM, et les anciennes entrées par DPAPI direct. Colonne « Déchiffré » (Oui/Non).
  Sur une image ou un autre compte, DPAPI refuse la clé et la colonne garde l'état du champ ; les
  entrées « app-bound » (`v20`, Chrome / Edge 127+) restent non déchiffrables hors du navigateur.

### Corrigé (vérifié sur µTorrent 3.6.0.47390 et Chromium installés)
- **µTorrent `settings.dat`** : date d'installation (`born_on`, en secondes depuis 1601) affichée en
  2395 au lieu de la vraie date ; version interne décodée (113359134 → 3.6.0.47390).
- **µTorrent `resume.dat`** : « Dernière activité » lue dans `last seen complete` ; `last_active`,
  qui est une durée, n'est plus pris pour une date.
- **DIPS** : colonnes actuelles de Chromium (`first/last_user_activation_time`,
  `first/last_bounce_time`) ; les interactions n'apparaissaient pas.
- **Sites HTTPS mémorisés** : hôtes aussi cherchés dans `Network/Cookies`, les favicons et les
  serveurs contactés (4 hôtes sur 7 nommés au lieu de 2 sur le profil de test).
- **Serveurs contactés** : site de premier niveau décodé (`https://google.com` au lieu d'un texte
  base64).

### Build
- **Signature de code Authenticode** : surcharge `src-tauri/tauri.sign.conf.example.json` et
  procédure (README) pour signer l'exécutable et le `.msi` avec un certificat de signature de code,
  horodatage inclus. L'empreinte du certificat reste hors de Git (`tauri.sign.conf.json`, ignoré).
  C'est la réponse aux faux positifs antivirus — pas l'obfuscation, qui les aggrave.

## [2.30.0]

### Ajouté
- **Chemins de navigation** : colonne « Venant de » (URL de la page précédente) dans les visites
  Chromium et Firefox, et vue des chemins menant à chaque page finale (recherche → site → page).
- **Interactions par site (DIPS, Chromium)** : première et dernière interaction de l'utilisateur et
  écritures de stockage par site ; non vidées avec l'historique.
- **Médias lus (Media History, Chromium)** : titre, artiste, album, durée, position, temps regardé.
- **Edge WebAssistDatabase** : historique de navigation propre à Edge.
- **Sites HTTPS mémorisés (Chromium `TransportSecurity`)** : hôtes retrouvés à partir des empreintes
  grâce à l'historique et aux cookies du même profil ; **Serveurs contactés**
  (`Network Persistent State`, HTTP/2, QUIC, site d'origine).
- **Safari** : cookies `Cookies.binarycookies`, onglets d'autres appareils iCloud (`CloudTabs.db`),
  onglets fermés récemment (`RecentlyClosedTabs.plist`).
- **URLs saisies (registre)** : Internet Explorer / Edge Legacy, `NTUSER.DAT` TypedURLs avec date de
  saisie (TypedURLsTime).
- **Partage et diffusion (P2P)** : fichiers envoyés ou proposés à d'autres (octets envoyés, demandes
  reçues, partage actif), du plus envoyé au moins (known.met, reprise BitTorrent, Shareaza).
- **Export Timesketch / Plaso** : chronologie complète en CSV UTC (`message`, `datetime`,
  `timestamp`, `timestamp_desc`), menu Export.
- **Liens visités (Chromium `Visited Links`)** : URL du profil (favicons, cookies, raccourcis, sites
  les plus visités, saisies) dont l'empreinte figure dans la table : visitées même après effacement
  de l'historique (« Dans l'historique » = Non) ; table `visited_links` des Chrome récents.
- **Notifications** : base Windows `wpndatabase.db` (texte, application, navigateur émetteur, date,
  aussi dans la chronologie) et notifications des sites conservées par Chromium
  (`Platform Notifications`, lecture générique).
- **Cache Firefox (cache2)** : URL, dernière récupération, nombre de récupérations, statut HTTP, type,
  serveur, taille.
- **P2P** : Deluge (`torrents.fastresume`), Vuze (`downloads.config`), flux RSS µTorrent / BitTorrent
  (`rss.dat`).
- **Listes d'empreintes** (liste de surveillance) : JSON Project VIC / VICS (MD5, SHA1, SHA256, ED2K,
  BTH, avec la catégorie) ou une empreinte par ligne ; correspondance exacte, rapide sur des millions
  d'entrées.
- **Du navigateur au logiciel P2P** : lien magnet (hexadécimal ou base32) / ed2k ou fichier .torrent
  vu dans un navigateur, retrouvé dans un logiciel P2P (même empreinte, même nom).
- **Images E01** : extraction de DIPS, Media History, WebAssistDatabase, TransportSecurity,
  Network Persistent State, Visited Links, Platform Notifications, cache Firefox (20 000 entrées au
  plus par profil) et `wpndatabase.db`.

## [2.29.0]

### Ajouté
- **Réglages d'effacement** (vue « Effacements détectés ») : date du dernier « Effacer les données de
  navigation » (Chromium, placée dans la chronologie, type « Effacement »), cases cochées et période
  de la fenêtre d'effacement, cookies effacés à la fermeture, historique désactivé ; Firefox
  (`prefs.js`) : effacement à la fermeture et éléments concernés, navigation privée permanente,
  historique désactivé, période choisie.
- **Visites synchronisées** : colonne « Origine » des visites Chromium (Locale, Synchronisée, Extension,
  Importée) d'après `visit_source` et le GUID de l'appareil d'origine ; vue « Visites synchronisées ».
- **Temps passé par page** (Firefox 90+, `moz_places_metadata`) : temps de lecture, de frappe, touches,
  défilement, recherche d'origine et page précédente ; vue dédiée.

## [2.28.1]

### Ajouté
- **Tableaux** : en-têtes et ligne de filtres figés pendant le défilement ; bord de colonne visible
  (trait au bord droit de chaque en-tête, surligné au survol, prolongé dans les lignes) pour
  élargir ou rétrécir une colonne sans chercher la poignée.

### Corrigé
- **Statistiques** : la période d'activité ne prend plus les dates d'expiration (cookies jusqu'en
  2395) ni les dates impossibles ; « Première activité » n'affiche plus 1970-01-01.
- **Dates nulles** : une valeur antérieure à 1990 (champ vide, 0 FILETIME = 1601, quelques secondes
  Unix = 1970) est traitée comme absente dans tous les lecteurs, P2P et activité Windows compris.
- **Images E01** : les fichiers extraits (NTFS, FAT/exFAT, ext4) gardent leur date de modification
  d'origine ; la date d'installation d'un navigateur n'est plus celle du dossier temporaire
  d'extraction (c'était la date du chargement).
- **Rapport HTML** : le nom de lieu affiché dans la bulle de la carte est échappé ; un lieu forgé
  dans une URL du scellé ne peut plus exécuter de script à l'ouverture du rapport.
- **Analyse d'un dossier** : jonctions et liens symboliques ne sont plus suivis ; sur une image
  montée, le parcours ne sort plus du scellé vers le disque du poste d'analyse.
- **Fichiers temporaires** : les extractions `%TEMP%\navforensics_*` sont supprimées au démarrage,
  à « Tout effacer » et à l'ouverture d'un cas.
- **Images corrompues** : taille d'entrée GPT et taille décompressée des Prefetch plafonnées ; un
  en-tête abîmé ne fait plus fermer l'application faute de mémoire.

## [2.28.0]

### Ajouté
- **Clichés instantanés (VSS)** des volumes NTFS (E01, brute, VHD) : chaque cliché est relu comme
  un volume à part — navigateurs, P2P et activité Windows tels qu'ils étaient à la date du cliché
  (sources marquées `VSS1_date`). Lecteur pur Rust (`vss.rs`) : blocs copiés, superpositions
  partielles, blocs redirigés.
- **Activité Windows** (bloc dédié dans la colonne de gauche) : Prefetch (y compris compressés,
  Windows 8.1 à 11), Amcache.hve (exécutables avec SHA-1, applications installées), raccourcis LNK
  du dossier Recent (cible, volume, machine, adresse MAC, SHA-256), Jump Lists (DestList Windows 7
  à 11, CustomDestinations), Windows Timeline (ActivitiesCache.db, presse-papiers). Recent,
  Prefetch et Jump Lists sont chargés en bloc (une source par dossier).
- **URL décodées** (Vue d'ensemble) : liens magnet / ed2k ouverts dans le navigateur, vidéos
  YouTube avec position de lecture, Google Maps (itinéraires, lieux, recherches, coordonnées).
- Écusson sur l'écran d'accueil.
- Tests : parseurs eMule / .torrent, activité Windows, clichés VSS.

### Corrigé
- Images NTFS : les noms courts 8.3 (« JIMMYW~1 ») étaient listés en plus des noms longs ;
  profils utilisateurs et sources n'étaient plus lus deux fois.

### Connu
- SRUM (SRUDB.dat) repéré mais pas encore lu : base ESE à pages de 4 Kio non décodée par le
  lecteur ESE actuel ; la source l'indique.

## [2.27.0]

### Ajouté
- **Registre Windows pour les logiciels P2P** : lecteur de ruches hors ligne (NTUSER.DAT, SOFTWARE,
  SYSTEM extraites des images E01 / VHD / AD1 ou chargées depuis un dossier) et du registre de la
  machine. Traces rangées sous chaque logiciel : désinstallation (version, date), exécutions
  UserAssist, dernière exécution BAM, démarrage automatique, associations magnet / ed2k / .torrent,
  pare-feu, .torrent ouverts (RecentDocs), valeurs des clés des éditeurs.
- **« Ce poste »** cherche aussi les logiciels P2P : fichiers de Users et Program Files et registre
  de la machine (HKCU, HKLM\SOFTWARE, HKLM\SYSTEM), en lecture seule.
- Base SQLite : requête « Exécutions et traces P2P du registre Windows ».

### Corrigé
- Images NTFS : les gros dossiers dont l'index est rangé dans un enregistrement d'extension
  (liste d'attributs : Windows, Program Files…) étaient vus vides ; ils sont désormais lus.

## [2.26.0]

### Ajouté
- **Logiciels P2P** : bloc « P2P » dans la colonne de gauche (sous les navigateurs), affiché
  dès qu'un logiciel est trouvé ; un nœud par logiciel avec **version et date d'installation**,
  un sous-onglet par artefact.
- eMule / aMule : known.met, *.part.met, downloads.txt, AC_SearchStrings.dat,
  StoredSearches.met, shareddir.dat / sharedfiles.dat, server.met, clients.met, emfriends.met,
  preferences.ini / amule.conf, preferences.dat (hash utilisateur), statistics.ini,
  *.emulecollection ; liens ed2k reconstitués.
- Shareaza : conversion en Rust du parser ShareazaParser (Library1/2.dat, Searches.dat —
  mêmes 504 résultats que le script Python sur l'image de test), Profile.xml, Incomplete/*.sd,
  fichiers fantômes retirés de la bibliothèque.
- BitTorrent : *.torrent (info-hash calculé, lien magnet), *.fastresume (qBittorrent),
  *.resume (Transmission), resume.dat / settings.dat / dht.dat (µTorrent, BitTorrent),
  qBittorrent.ini, qbittorrent.log ; FrostWire / LimeWire (*.props).
- Version et installation : ressource de version de l'exécutable, date du désinstalleur
  (conservée à l'extraction E01 / AD1), à défaut AppVersion / statsDateTimeLastReset (eMule),
  journal (qBittorrent), born_on (µTorrent).
- Vue « Synthèse P2P » exportable (CSV, XLSX) et cochable dans les rapports HTML / PDF / XLSX ;
  rapport HTML : section « Logiciel P2P : nom — version — installé le » ; base SQLite :
  10 requêtes P2P dans la bibliothèque.
- Extraction depuis les images E01 / VHD (NTFS, ext4, FAT : Users, home, Program Files)
  et AD1 ; aide (guide, emplacements, fichiers reconnus) mise à jour.

### Modifié
- Une image AD1 ne contenant que des logiciels P2P (aucun navigateur) est désormais acceptée.

## [2.25.1]

### Corrigé
- Résultats › Géolocalisations (carte des points) avait disparu de la colonne Résultats en 2.25.0 :
  rétabli dans le groupe « Activité ».
- Mots de passe › Firefox était masqué tant que le déchiffrement n'avait pas été lancé
  (compteur à 0), ce qui cachait tout le bloc Mots de passe : l'entrée reste désormais visible.

## [2.25.0]

### Ajouté
- **Écran d'accueil** : Image, Dossier, Ouvrir un cas, Ce poste, et les derniers cas ouverts.
- **Glisser-déposer** d'une image (E01, brute, VHD / VHDX, AD1), d'un dossier, de bases ou d'un `.nfcase`.
- **Barre de titre** : nom du cas et des images chargées.
- **Annuler** dans la fenêtre de progression : le chargement s'arrête et tout ce qu'il avait
  ajouté est retiré (pas de cas à moitié chargé).
- **Colonne Résultats** en groupes repliables, entrées vides masquées (option pour les afficher),
  champ « chercher une vue… ».
- **Clavier** : Ctrl+F, Ctrl+O / Ctrl+S, déplacement dans le tableau (flèches, Pg↑ Pg↓,
  Début / Fin), Maj+flèches et Maj+clic, Ctrl+A, Ctrl+C, Entrée, M, Échap.
- **Détail** : ligne précédente / suivante (◀ ▶, ← →), copie de chaque valeur, liens cliquables.
- Bandeau **« Filtres actifs »** avec « Tout effacer » ; barre d'état : sélection, filtres,
  fuseau, cas.
- Préférences mémorisées : thème, fuseau, cookies / autofill, dépliage, largeur de la colonne.
- Galeries chargées au fil du défilement (plus de limite à 300 vignettes).

### Modifié
- Menu **Affichage** (thème, cookies / autofill, résultats vides) ; le fuseau reste visible.
- Les fenêtres ne se ferment plus par un clic à côté : bouton ou Échap, avec confirmation si
  une saisie est en cours.
- Couleurs liées aux thèmes (filtres de colonne, liens, bordures, sélection) ; libellés
  « Image(s) » à jour (E01, brute, VHD / VHDX, AD1).
- Interface découpée en modules (`model.ts`, `components/…`).

### Corrigé
- Le filtre de dates était toujours en UTC, même avec le fuseau « heure locale » : il suit
  désormais le fuseau affiché.

## [2.24.0]

### Ajouté
- **Images logiques AD1** (FTK Imager « Custom Content Image ») lues comme une image E01
  (menu « Image(s) E01… », sources de scellé, analyse approfondie) ; segments `.ad2`, `.ad3`…
  repris dans le même dossier, segments manquants signalés. Détection par signature.
- Les fichiers de navigateur (bases reconnues par leur nom ou leur en-tête, sidecars `-wal` /
  `-shm`, dossiers LevelDB / IndexedDB) sont copiés avec leur arborescence d'origine, puis triés
  comme une source « Dossier » : le navigateur est reconnu d'après le chemin (Chrome, Edge…).
- Lecture par la crate `ad1-core` ; validé sur une image AD1 réelle (11 913 éléments,
  109 bases reconnues).

### Limites
- AD1 chiffré (ADCRYPT) : refusé avec un message, à déchiffrer d'abord avec FTK Imager.

## [2.23.0]

### Ajouté
- **Disques virtuels VHD / VHDX** lus comme une image E01 (menu « Image(s) E01… » et sources de
  scellé) : VHD fixe, dynamique et de différenciation ; VHDX fixe, dynamique et de
  différenciation, instantanés Hyper-V `.avhdx` compris. Détection par signature, pas par
  extension. La chaîne de parents est suivie (chemin relatif, absolu, puis même nom de fichier
  dans le dossier de l'image) ; un parent manquant est signalé par un message explicite.
- Lecteur écrit dans le moteur (`engine/src/vhd.rs`), sans nouvelle dépendance ; validé sur des
  VHDX réels (WSL, différenciation d'un conteneur Windows) et un VHD fixe.

### Limites
- Le journal VHDX (écritures en attente après un arrêt brutal de la machine virtuelle) n'est pas
  rejoué : les blocs concernés sont lus dans leur état antérieur.

## [2.22.0]

### Ajouté
- **Envois de fichiers (uploads)** : vue Résultats, export, rapport et classeur. Trois niveaux :
  - *Fort* : dossier ouvert dans le sélecteur de fichiers d'un envoi, par site et daté —
    Firefox `content-prefs.sqlite` (`browser.upload.lastDir`) ; Chromium `Preferences`
    (dernier dossier du sélecteur, dossiers accordés aux sites par l'API d'accès aux fichiers) ;
  - *Moyen* : pages d'envoi ou d'édition de son contenu (YouTube Studio, TikTok Studio,
    WeTransfer, SwissTransfer, VirusTotal, envoi GitHub, publication Instagram / X / Reddit /
    Facebook, rédaction Gmail / Outlook) ;
  - *Indice* : liens de transfert ou de partage créés ou reçus (WeTransfer, MEGA, Google Drive,
    Dropbox, OneDrive, imgur, paste…), espaces de fichiers personnels, pages « upload ».
- Firefox `content-prefs.sqlite` lu, extrait des images E01 et auto-détecté : dossiers d'envoi
  et de téléchargement par site, zoom par site (visite mémorisée, survit à l'effacement).
- Bibliothèque SQLite : « Dossiers ouverts pour un envoi, par site » et « Pages d'envoi et liens
  de partage visités ».

## [2.21.0]

### Ajouté
- **Rapport PDF (et HTML) : sous-vues des réseaux sociaux** — une section par application
  (WhatsApp, Snapchat, Discord, Facebook / Messenger, Instagram, Telegram, X, TikTok, LinkedIn,
  Reddit) placée juste après « Réseaux sociaux / messageries » : compte connecté, identifiants,
  contacts, profils consultés, conversations, groupes, invitations, fichiers, pages visitées.
  Chaque application se coche séparément dans la fenêtre de choix des exports.
- Rapport PDF : la mention de limitation (5 000 lignes par résultat) est désormais imprimée sous
  le titre de la section concernée.

### Corrigé
- Facebook : les pages techniques (`/oidc/`, `/connect/`, `/sharer.php`, `/business/`…) ne sont
  plus prises pour des profils consultés.

## [2.20.1]

### Modifié
- Colonne gauche : les blocs navigateurs sont **fermés par défaut** ; un clic sur le nom du
  navigateur les déplie (sous-onglets alors visibles).

## [2.20.0]

### Ajouté
- **Bibliothèque de requêtes SQLite enrichie** (25 nouvelles requêtes, table `bibliotheque`) :
  effacements détectés et volume effacé, sites engagés ou HSTS absents de l'historique (visites
  probablement effacées), URLs saisies et texte tapé dans la barre d'adresse, engagement,
  autorisations sensibles accordées, HSTS récents, origine des fichiers (Zone.Identifier) et
  fichiers sans trace dans l'historique des téléchargements, cache par période et par type,
  contacts / comptes / e-mails et textes IndexedDB, comptes de réseaux sociaux connectés
  (cookies), liens wa.me, invitations de groupes et serveurs, profils Facebook consultés,
  activité par réseau social et par jour, onglets encore ouverts, .onion dans toutes les lignes,
  identifiants enregistrés, tables `res_…` exportées.
- Vue SQL **`v_lignes`** : chaque ligne avec navigateur, source et catégorie, colonnes lisibles
  par `json_extract(valeurs, '$."Colonne"')`. Les requêtes fonctionnent quels que soient les
  résultats cochés à l'export.

### Modifié
- Colonne Résultats : les blocs à sous-lignes (Derniers onglets ouverts, URLs saisies,
  Engagement par site, Réseaux sociaux / messageries) sont **fermés par défaut** et se déplient
  par leur chevron, comme les éléments d'identité et les mots de passe.

## [2.19.0]

### Ajouté
- **Choix des résultats pour tous les exports** : une seule fenêtre (Export › Rapport HTML / PDF,
  classeur XLSX, base SQLite) avec une case par section et par résultat — onglets ouverts et
  encore ouverts, URLs saisies, saisies de la barre d'adresse, effacements détectés, engagement,
  autorisations, HSTS, origine des téléchargements, cache (index), IndexedDB et chaque réseau
  social / messagerie — et une case **Tout cocher / tout décocher** (état intermédiaire affiché).
- **Classeur XLSX des résultats** : une feuille par résultat coché, sans limite de lignes.
- **Base SQLite** : une table `res_…` par résultat coché, en plus du schéma complet.

### Modifié
- Rapport HTML / PDF : les résultats supplémentaires sont limités à 5 000 lignes chacun (mention
  dans le rapport) ; le classeur XLSX et la base SQLite contiennent tout.

## [2.18.0]

### Ajouté
- **Réseaux sociaux / messageries par application** : sous-lignes WhatsApp, Snapchat, Discord,
  Facebook / Messenger, Instagram, Telegram, X, TikTok, LinkedIn et Reddit. Chacune regroupe le
  compte connecté (cookies de session, identifiant utilisateur), les identifiants enregistrés,
  les contacts (numéros wa.me, comptes `…@c.us`, e-mails IndexedDB), les profils consultés, les
  conversations, groupes, serveurs et invitations, les publications, les fichiers reçus ou
  téléchargés et les pages visitées, avec occurrences, première et dernière date et navigateurs.
  Vues exportables.

## [2.17.0]

### Ajouté
- **Ajustement automatique des colonnes** : double-clic sur la poignée à droite d'un en-tête,
  la colonne prend la largeur de son texte le plus long (en-tête et lignes affichées).
- **Tailles lisibles** : colonnes Taille, Reçu et Total affichées en octets, Ko, Mo ou Go
  (base 1024) ; valeur exacte en octets au survol et dans le détail. Tri numérique conservé ;
  les exports gardent les octets exacts.

## [2.16.1]

### Corrigé
- Fenêtre de progression de nouveau affichée pour l'**Auto-détection**, et désormais aussi pour
  **Fichiers**, **Dossier** et **Cache** (fichier en cours « Analyse i/n », barre d'avancement,
  temps écoulé) ; ces chargements ne figent plus la fenêtre. Idem au rechargement d'un cas.

## [2.16.0]

### Ajouté
- **Effacements détectés** : identifiants manquants dans les tables de visites et de
  téléchargements (Chromium, Firefox) et compteur `sqlite_sequence` supérieur au dernier
  identifiant ; dates des lignes voisines pour borner la période effacée.
- **Traces qui survivent à l'effacement de l'historique** : engagement et lecture de médias par
  site (`Preferences`), Network Action Predictor (texte tapé → URL choisie), `moz_inputhistory`,
  autorisations par site (`permissions.sqlite`), sites HTTPS mémorisés
  (`SiteSecurityServiceState.txt` et le format binaire `.bin` des Firefox récents).
- **Origine des téléchargements (Zone.Identifier)** : flux NTFS relevés dans les images E01
  (Users, hors AppData) et en auto-détection (Téléchargements, Bureau, Documents).
- **URLs saisies au clavier** : vue des visites tapées dans la barre d'adresse, toutes sources.
- **Cache Chromium lu par son index** (blockfile et Simple cache) : URL, date de réponse,
  statut, type, serveur, fichier de contenu.
- **Applications web (IndexedDB)** Chromium et Firefox : e-mails, numéros / comptes, URL et
  textes par origine ; extraits des images E01 et en auto-détection.
- **Safari iOS `BrowserState.db`** : onglets ouverts, avec la navigation privée.
- **Dérivés de Firefox** : LibreWolf, Waterfox, Floorp, Zen et Mullvad Browser reconnus,
  extraits des images E01 et auto-détectés.
- Colonne Résultats : neuf vues correspondantes, avec compteurs et export.

### Non couvert (à traiter avec un outil dédié)
- Clichés instantanés de volume (VSS), mots de passe Chromium (DPAPI hors ligne), Prefetch,
  SRUM, registre, JumpLists, LNK, pagefile / hiberfil, portefeuilles Brave / Opera ;
  `TransportSecurity` Chromium (hôtes hachés, non lisibles). Les anciennes trames WAL sont déjà
  exploitées par la récupération des enregistrements supprimés.

## [2.15.0]

### Ajouté
- **Analyse approfondie** (option d'une source E01 ou dossier) : parcours de tout le volume
  (hors Windows, Program Files, fichiers d'échange) pour retrouver un **Tor Browser dissimulé**
  (dossier déplacé ou renommé : arborescence, exécutables, `prefs.js` Tor, `state`, `torrc`),
  extrait et chargé ; vue « Emplacements Tor » avec indication « dissimulé ».
- **Liens .onion dans les documents** : texte des docx/xlsx/pptx/odt/epub (zip), PDF (flux
  compressés), TXT/HTML, UTF-16 ; adresses en clair, obfusquées (`[.]`, `(dot)`, espaces,
  morceaux), inversées ou en base64 ; contrôle de la somme de contrôle v3. Reprises dans la vue
  Dark web.
- **Sources nommées (scellés)** : Fichier › Ajouter une source — nom, type, plusieurs images
  E01 ou dossiers à la fois.
- **Fichier de cas `.nfcase`** : enregistre sources, informations du dossier, marquages et
  empreintes SHA-256 ; à la réouverture, tout est rechargé et les sources introuvables ou
  modifiées sont signalées.
- **Onglets encore ouverts** : sous-partie de « Derniers onglets ouverts » ; chaque onglet porte
  un état Ouvert / Fermé / Session précédente (Chromium : commandes de fermeture SNSS, fichiers
  `Tabs_`, sessions plus anciennes ; Firefox : `_closedTabs`, `_closedWindows`, `previous.jsonlz4`).
- Chargement de plusieurs images E01 en une fois.

### Modifié
- **Interface en menus** : Fichier (Fichiers, Dossier, Image(s) E01, Cache, Auto-détection,
  Ajouter une source, Ouvrir / Enregistrer le cas, Vider, Quitter), Analyse, Cas, Export.
- **Géolocalisations** : une seule vue regroupe adresses saisies, recherches cartographiques et
  coordonnées GPS (carte intégrée), sans doublons ; la vue « Points géolocalisés » disparaît.
- Recherche des adresses .onion nettement plus rapide sur les gros fichiers.

### Corrigé (repris de la PR #1, implémentation parallèle fusionnée)
- .onion : pas de faux positif sur le base64 aléatoire ni la prose découpée ; caractères
  non ASCII (K de Kelvin) exclus ; adresse sans suffixe exigée en jeton isolé d'une seule casse.
- Analyse approfondie : zones système (Windows, Program Files) parcourues « noms seulement »
  pour retrouver un Tor caché ; corbeille NTFS (`$Recycle.Bin`) visitée ; boucles de dossiers
  FAT et volumes anormaux (plafond de 20 millions d'entrées) maîtrisés.
- Documents : budget total de texte extrait par fichier (128 Mo).
- Cas : bases de même libellé contrôlées séparément ; une source chargée par les boutons
  simples est rejouée à l'identique (plus de fausses « bases absentes ») ; marquages illisibles
  signalés.
- Un seul chargement à la fois sous la fenêtre de progression.

## [2.14.0]

### Ajouté
- **Mi Browser (Xiaomi)** : base `browser2.db` (paquets `com.mi.globalbrowser`,
  `com.android.browser`, `com.miui.browser`, `com.xiaomi.browser`), reconnue par son contenu.
  Visites (première et dernière date, nombre, saisie manuelle), marque-pages (dont supprimés),
  **journal des suppressions d'historique**, sites les plus visités (dont retirés).
  Schéma relevé dans l'APK 14.68.1 ; ancienne table MIUI `history` également lue.
  Extraction depuis les images Android (ext4).

## [2.13.1]

### Corrigé
- Détection automatique : les sessions (Chromium `Sessions/`, Firefox/Tor
  `sessionstore-backups/`) sont désormais chargées ; la vue « Derniers onglets ouverts »
  n'était pas alimentée.

## [2.13.0]

### Ajouté
- **Tor Browser** : reconnu par son chemin et par `prefs.js` (dossier renommé) ; extraction
  depuis les images E01 (Bureau, Téléchargements, Documents, OneDrive, AppData/Local,
  racine, Program Files) et les supports FAT ; détection automatique sur le poste.
- **Activité Tor (state)** : dernier usage de Tor, nœuds de garde, version ; **Configuration
  Tor (torrc)** ; version de Tor Browser lue dans `tbb_version.json` ; chronologie.
- **Résultats › Derniers onglets ouverts** : onglets des sessions de tous les navigateurs,
  avec titre et date, du plus récent au plus ancien.
- Sessions Chromium (SNSS) : titre et date de chaque onglet ; sessions extraites des images E01.
- Fenêtre de progression pendant le chargement d'une image E01 (la fenêtre ne se fige plus).

## [2.12.0]

### Ajouté
- **Résultats › Top des domaines** : domaines classés par nombre de visites cumulées sur
  tous les navigateurs, détail par navigateur, première et dernière visite.
- **Résultats › Dark web (.onion)** : adresses `.onion` (v2/v3) et `.i2p` trouvées dans
  toutes les données, navigateur utilisé (Tor Browser reconnu par le chemin du profil),
  occurrences, dates de première et dernière utilisation.
- **Résultats › Réseaux sociaux / messageries** et **Stockage cloud**, avec leur nombre.
- **Résultats › Appareils synchronisés** : appareils du compte de synchronisation Chromium
  (`Sync Data/LevelDB` ; `SyncData.sqlite3` des anciens Chrome) : nom, type, fabricant,
  modèle, version, dernière mise à jour.
- **Résultats › Appareils Cast découverts** : appareils de diffusion mémorisés par
  l'extension Chrome Media Router (Local Storage LevelDB, `.localstorage` des anciens
  Chrome, `chrome.storage`) : nom, modèle, adresse IP, réseau.
- Lecteur **LevelDB** intégré (journaux `.log`, tables `.ldb`/`.sst` compressées Snappy),
  sans dépendance externe.
- **Rapport HTML et PDF** : une case à cocher par catégorie de la colonne Résultats.
  Nouvelles sections : top des domaines (100 premiers), réseaux sociaux, stockage cloud,
  dark web, appareils synchronisés, appareils Cast, médias consultés, **mots de passe**
  (Firefox déchiffrés, métadonnées Chromium) et recherches par mots-clés.
- **Clic droit › Copier la ligne / les lignes** : en-têtes et valeurs séparées par des
  tabulations vers le presse-papiers, sur une ligne ou une sélection Ctrl+clic.
- **Images E01** : lecture des volumes FAT12/16/32 et exFAT (clés USB, cartes SD,
  navigateurs portables). Les dossiers LevelDB et SQLite ci-dessus sont extraits des
  volumes NTFS, ext4 (Android) et FAT/exFAT.
- Nombre d'occurrences entre parenthèses sur toutes les entrées de Résultats (dont Médias
  consultés).

### Limites
- Appareils Cast : le Media Router récent (natif, sans extension) ne conserve pas les
  appareils sur disque ; l'artefact concerne surtout les Chrome jusqu'à 2019 environ.
  Analyse à valider sur un profil contenant des appareils Cast.
- Galerie média et pages HTML du cache : non reprises dans le rapport.

## [2.11.0]

### Ajouté
- **Colonnes déplaçables** : glisser-déposer d'un en-tête pour déplacer la colonne ; l'ordre
  est mémorisé pour chaque type de vue (localStorage) jusqu'à un nouveau déplacement.
- **Filtres par colonne** : une case de filtre sous chaque en-tête, cumulable ; remise à zéro
  au changement de vue.
- **Vignettes des médias consultés** : « Charger les vignettes » associe les images et vidéos
  d'un dossier de cache à leur URL d'historique et les affiche en grille compacte au-dessus de
  la table. Sans vignette disponible, le type (Image ou Vidéo) est indiqué.
- **Export SQLite unique** (menu Export › Base SQLite) : une seule base contenant tous les
  artefacts chargés. Tables `artefacts`, `categories` et `lignes` (contenu brut, JSON),
  reliées par clés étrangères ; tables de synthèse `chronologie`, `telechargements`,
  `domaines`, `medias_consultes` ; table `bibliotheque` avec 10 requêtes prêtes à l'emploi ;
  table `meta` (outil, fuseau, date d'export).
- **Résultats › Médias consultés** : images et vidéos dont l'URL figure dans l'historique
  (classement par extension, sans requête ni fragment), avec date, navigateur et domaine.
- **Aide › SQLite** : schéma illustré des tables et de leurs liaisons.

### Modifié
- L'export SQLite se trouve désormais dans le menu **Export**, avec CSV, XLSX et rapport.

## [2.10.0]

### Ajouté
- **Résultats › Mots de passe** : section repliable regroupant Firefox (déchiffrement,
  inchangé) et un sous-élément par navigateur Chromium trouvé dans les artefacts.
- **Identifiants Chromium** : URL, identifiant, date de création et de dernière
  utilisation, et état du mot de passe. Les mots de passe ne sont **pas déchiffrés** :
  les entrées `v20` (Chrome 127 et plus récent, chiffrement « app-bound ») ne se
  déchiffrent pas hors ligne.
- Éléments d'identité repliés par défaut.

### Limites
- IE et Edge Legacy : mots de passe dans le registre et le coffre Windows, non pris en charge.
- Déchiffrement DPAPI des entrées `v10` : non implémenté, à valider sur un profil de test.

## [2.9.0]

### Ajouté
- **Lecture des volumes ext4 (Android)** dans une image E01 ou brute, en lecture
  seule (`ext4-view`). Le lecteur repère les volumes par signature et lit
  `data/data/<paquet>/` puis `data/user/0/<paquet>/` : Chrome, Edge, Samsung
  Internet, Opera et Firefox Android. Les profils sont extraits sous
  `android/<paquet>/`.
- **Détection par signature** des systèmes de fichiers : NTFS, ext4, APFS, F2FS.
- Message explicite lorsqu'un volume APFS (iOS, macOS) ou F2FS (Android récent)
  est détecté mais non lu, au lieu d'un échec silencieux.

### Limites
- APFS et F2FS ne sont pas lus. Beaucoup d'Android récents utilisent F2FS pour
  la partition de données : dans ce cas, extraire le système de fichiers
  (Cellebrite FFS, GrayKey…) puis l'ouvrir avec « Dossier ».
- Les chemins Opera et Samsung Internet Android sont à vérifier sur image réelle.

## [2.8.0]

### Ajouté
- **Éléments d'identité par catégories dépliantes** dans la colonne Résultats :
  moyens de paiement, téléphones, emails, adresses, identité civile, sécurité
  sociale, véhicules, et « Autres » pour les types non reconnus.
- Chaque catégorie se déplie sur ses types réels, triés par nombre décroissant,
  avec le compte entre parenthèses. Un clic sur une catégorie ou un type filtre la vue.

## [2.7.1]

### Ajouté
- **Compteurs entre parenthèses** sur chaque entrée de la colonne Résultats
  (identité, téléchargements, géolocalisations, VPN, récupérés, crypto, mots de
  passe Firefox, IOC, comptes synchronisés, extensions, points géolocalisés,
  Pattern of life). Calcul en un seul appel moteur (`results_counts`).

### Corrigé
- Les marquages faits par lot (menu contextuel sur plusieurs lignes) ne
  enregistraient pas leur origine : ils n'apparaissaient donc pas dans la vue
  Recherches / mots-clés.
- Les marquages existants sans origine sont rattachés à la recherche globale ou
  aux mots-clés d'après le titre de la vue où ils ont été posés.

## [2.7.0]

### Modifié
- La vue Résultats « Recherches / mots-clés » n'affiche plus que les éléments
  marqués issus de la recherche par mots-clés et de la recherche globale.
- Le libellé indique le nombre d'éléments tagués et le nombre trouvés
  (`(X tagués · Y trouvés)`).
- Chaque marquage enregistre son origine (`kw`, `search`).
- L'export direct de cette vue est désactivé, comme pour « Éléments marqués » :
  utiliser le rapport HTML ou PDF.

## [2.6.1]

### Corrigé
- Suppression de l'avertissement `field tag is never read` dans le module
  `firefox_login` (champ inutilisé dans la structure `Tlv`).

## [2.6.0]

### Ajouté
- **Déchiffrement des identifiants Firefox** (`engine/src/firefox_login.rs`) :
  lecture de `key4.db` (table `metaData` et `nssPrivate`), prise en charge du
  mot de passe maître, des schémas 3DES-CBC et AES-256-CBC via PBES2/PBKDF2,
  puis déchiffrement des champs de `logins.json`. Lecture seule sur copie.
- Entrée « 🔓 Mots de passe Firefox » dans Résultats, avec invite pour le mot de
  passe maître et choix du dossier de profil.
- Tests unitaires : vecteur PBKDF2-HMAC-SHA256, allers-retours 3DES et AES-256,
  parsing DER (formes courte et longue), retrait du padding PKCS#7.

## [2.5.0]

### Ajouté
- **Catalogue des chemins de profils** dans le panneau d'aide : tableau bureau
  (Windows XP à 11 26H2, macOS, Linux) et tableau mobile (iOS 14 à 27,
  Android 12 à 16).
- Nommage élargi des navigateurs par signature de chemin : Samsung Internet,
  UC Browser, Arc, Yandex, Opera GX, paquets Android (`com.*`) et conteneurs iOS.
- Extraction E01 : Yandex, et profils Opera / Opera GX sous `Roaming`.

### Corrigé
- Ascenseur du tableau : lignes à hauteur fixe de 24 px, pour que la hauteur
  réelle corresponde à l'estimation du virtualiseur (fin de la dérive).
- Résultats mots-clés : chaque terme recherché est mémorisé, et une ligne
  « (aucun résultat) » s'affiche pour les termes sans correspondance.

## [2.4.3]

### Ajouté
- Frise de sélection : déplacement de la fenêtre au clic droit (curseur main),
  infobulles au survol (date, nombre, détail par série), et bascule en barres
  verticales quand la fenêtre passe sous 3 jours.
- Colonnes du tableau étirées pour remplir la largeur de la fenêtre, pour tous
  les onglets.

### Modifié
- Dates affichées au format `dd-mm-yyyy` au-dessus de la frise.

## [2.4.2]

### Ajouté
- Frise interactive disponible sur **toutes les vues datées** (historiques,
  visites, termes recherchés, téléchargements, résultats agrégés), pas seulement
  sur la Chronologie. La sélection filtre le tableau et se réinitialise au
  changement de vue.

## [2.4.1]

### Ajouté
- Frise interactive de la Chronologie : courbes multi-séries façon Google Trends,
  axe de dates qui s'adapte au zoom (années, mois, jours, heures), zoom à la
  molette et au double-clic.
- Carte Leaflet intégrée dans l'application pour les points géolocalisés, et
  liens OpenStreetMap cliquables (ouverture dans le navigateur système).
- Colonne de navigation gauche redimensionnable.
- Sous-catégories dépliantes par navigateur (historiques, favoris, etc.).

### Modifié
- Thème clair par défaut ; fuseau horaire par défaut « Local ».
- Pattern of life : heures au format 24 h, et prise en compte du réglage de
  fuseau (UTC / locale) de la barre d'outils.
- Récapitulatif des éléments marqués : chemin complet de la source, et date du
  fichier (plutôt que la date de marquage).

### Corrigé
- Noms de navigateurs illisibles (blanc sur blanc) en thème clair.
- Carte passant au-dessus des boîtes de dialogue.
- Tuiles OpenStreetMap refusées (403) : utilisation du domaine
  `tile.openstreetmap.org`.

## [2.3.x]

Intermédiaires 2.3.0 à 2.3.6 (détail reconstitué) :

### Ajouté
- **2.3.0** : chargement d'images E01 / brutes (partitions MBR/GPT, NTFS en lecture
  seule) et extraction des profils de navigateurs.
- **2.3.1 / 2.3.2** : Pattern of life (heatmap jour × heure) et points géolocalisés.
- **2.3.3** : colonne cachée `_chemin` pour retrouver le chemin complet d'une
  ligne issue d'une vue agrégée.
- **2.3.4** : liens OpenStreetMap « Carte (OSM) » dans les points géolocalisés.

### Corrigé
- **2.3.5** : tuiles OpenStreetMap (sous-domaines retirés).
- **2.3.6** : colonnes « Date fichier » et « Marqué le » dans le récapitulatif.

## [2.2.0]

### Ajouté
- **Surveillance IOC** : import d'une liste d'indicateurs (un par ligne),
  recherche dans les sources, vue « Correspondances IOC », section dans le rapport.
- **Comptes synchronisés** et **extensions installées** (profils Chromium et
  Firefox), avec sections dans le rapport.

## [2.1.1]

### Ajouté
- **Carving SQLite** : récupération des enregistrements supprimés (freelist,
  blocs libres, zone non allouée, anciennes versions du `-wal`).
- Vue **Recherches / mots-clés** persistante : les résultats des recherches par
  listes de mots-clés sont accumulés pour la session.
- Section du rapport pour les mots-clés marqués.

### Corrigé
- Les résultats de recherche par mots-clés affichent désormais la valeur trouvée
  et le terme recherché.

## [2.1]

### Ajouté
- **Module crypto-actifs** : adresses (BTC, ETH, LTC, Tron, Monero, XRP,
  Dogecoin, BCH), plateformes d'échange et phrases mnémoniques possibles.
- Mode d'emploi et README mis à jour pour cette version.

## Antérieur à 2.1

Export PDF du rapport avec empreinte SHA-256 par fichier produit ; rapport HTML
avec sections sélectionnables ; lecture en lecture seule sur copie.
