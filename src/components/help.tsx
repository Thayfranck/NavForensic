import { useState } from "react";
import { Modal } from "./Modal";
// --- Référentiel desktop (Windows Vista→11, macOS, Linux). Pour Windows XP,
//     remplacer %LOCALAPPDATA% par %USERPROFILE%\Local Settings\Application Data
//     et %APPDATA% par %USERPROFILE%\Application Data. ---
export const HELP_LOCATIONS: { b: string; win: string; other: string }[] = [
  {
    b: "Chrome",
    win: "%LOCALAPPDATA%\\Google\\Chrome\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/Google/Chrome/Default · Linux : ~/.config/google-chrome/Default",
  },
  {
    b: "Edge (Chromium)",
    win: "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/Microsoft Edge/Default · Linux : ~/.config/microsoft-edge/Default",
  },
  {
    b: "Brave",
    win: "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/BraveSoftware/Brave-Browser/Default · Linux : ~/.config/BraveSoftware/Brave-Browser/Default",
  },
  {
    b: "Opera",
    win: "%APPDATA%\\Opera Software\\Opera Stable",
    other: "macOS : ~/Library/Application Support/com.operasoftware.Opera · Linux : ~/.config/opera",
  },
  {
    b: "Opera GX",
    win: "%APPDATA%\\Opera Software\\Opera GX Stable",
    other: "macOS : ~/Library/Application Support/com.operasoftware.OperaGX",
  },
  {
    b: "Vivaldi",
    win: "%LOCALAPPDATA%\\Vivaldi\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/Vivaldi/Default · Linux : ~/.config/vivaldi/Default",
  },
  {
    b: "Yandex",
    win: "%LOCALAPPDATA%\\Yandex\\YandexBrowser\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/Yandex/YandexBrowser/Default",
  },
  {
    b: "Chromium",
    win: "%LOCALAPPDATA%\\Chromium\\User Data\\Default",
    other: "Linux : ~/.config/chromium/Default",
  },
  {
    b: "Arc",
    win: "%LOCALAPPDATA%\\Packages\\TheBrowserCompany.Arc_*\\LocalCache\\…\\User Data\\Default",
    other: "macOS : ~/Library/Application Support/Arc/User Data/Default",
  },
  {
    b: "Firefox",
    win: "%APPDATA%\\Mozilla\\Firefox\\Profiles\\<id>.default-release",
    other: "macOS : ~/Library/Application Support/Firefox/Profiles · Linux : ~/.mozilla/firefox",
  },
  {
    b: "Tor Browser",
    win: "<installation>\\Tor Browser\\Browser\\TorBrowser\\Data\\Browser\\profile.default (+ Data\\Tor\\state, torrc)",
    other: "Linux : tor-browser/Browser/TorBrowser/Data/… · macOS : ~/Library/Application Support/TorBrowser-Data",
  },
  {
    b: "Mi Browser",
    win: "— (Android uniquement)",
    other: "Android : /data/data/com.mi.globalbrowser/databases/browser2.db (ou com.android.browser, com.miui.browser)",
  },
  {
    b: "Safari",
    win: "— (macOS uniquement)",
    other: "macOS : ~/Library/Safari (History.db, Bookmarks.plist, Downloads.plist)",
  },
  {
    b: "Samsung Internet",
    win: "— (mobile uniquement — voir tableau Mobile)",
    other: "—",
  },
  {
    b: "UC Browser",
    win: "%APPDATA%\\UCBrowser (ancien, surtout mobile)",
    other: "—",
  },
  {
    b: "IE / Edge Legacy",
    win: "%LOCALAPPDATA%\\Microsoft\\Windows\\WebCache\\WebCacheV01.dat",
    other: "—",
  },
  {
    b: "P2P — eMule",
    win: "%LOCALAPPDATA%\\eMule\\config (known.met, StoredSearches.met, AC_SearchStrings.dat, preferences.ini…) ; Téléchargements\\eMule\\Temp (*.part.met) ; Program Files (x86)\\eMule",
    other: "aMule (Linux) : ~/.aMule (mêmes fichiers .met, amule.conf)",
  },
  {
    b: "P2P — Shareaza",
    win: "%APPDATA%\\Shareaza\\Data (Library1/2.dat, Searches.dat, Profile.xml) ; %LOCALAPPDATA%\\Shareaza\\Incomplete (*.sd) ; %APPDATA%\\Shareaza\\Collections",
    other: "—",
  },
  {
    b: "P2P — BitTorrent",
    win: "qBittorrent : %APPDATA%\\qBittorrent (qBittorrent.ini), %LOCALAPPDATA%\\qBittorrent (BT_backup\\*.fastresume / *.torrent, logs) · µTorrent / BitTorrent : %APPDATA%\\uTorrent ou \\BitTorrent (resume.dat, settings.dat, dht.dat)",
    other: "Linux : ~/.local/share/qBittorrent, ~/.config/transmission/resume · FrostWire / LimeWire : frostwire.props, limewire.props",
  },
  {
    b: "Activité Windows — utilisateur",
    win: "%APPDATA%\\Microsoft\\Windows\\Recent (*.lnk, dossiers AutomaticDestinations et CustomDestinations) ; %LOCALAPPDATA%\\ConnectedDevicesPlatform\\<compte>\\ActivitiesCache.db (Timeline, Windows 10)",
    other: "—",
  },
  {
    b: "Activité Windows — système",
    win: "C:\\Windows\\Prefetch (*.pf) ; C:\\Windows\\AppCompat\\Programs\\Amcache.hve ; C:\\Windows\\System32\\sru\\SRUDB.dat ; clichés VSS : volume NTFS (catalogue à 0x1E00, zone System Volume Information)",
    other: "—",
  },
];

// --- Référentiel mobile. iOS 14→27 : conteneurs d'app (GUID aléatoire) sous
//     /private/var/mobile/Containers/Data/Application/<GUID>/ (extraction de
//     système de fichiers complète : Cellebrite FFS, GrayKey, checkm8…).
//     Android 12→16 : /data/data/<paquet>/ (extraction physique / FFS). ---
export const HELP_MOBILE: { b: string; ios: string; android: string }[] = [
  {
    b: "Safari",
    ios: "/private/var/mobile/Library/Safari/History.db · …/Bookmarks.db · SuspendState",
    android: "— (iOS uniquement)",
  },
  {
    b: "Chrome",
    ios: "com.google.chrome.ios → <GUID>/Library/Application Support/Google/Chrome/Default/History",
    android: "com.android.chrome → app_chrome/Default/History, Cookies, Login Data",
  },
  {
    b: "Edge",
    ios: "com.microsoft.msedge → <GUID>/Library/Application Support/.../Default/History",
    android: "com.microsoft.emmx → app_chrome/Default/History",
  },
  {
    b: "Firefox",
    ios: "org.mozilla.ios.Firefox → <GUID>/…/profile.profile/places.sqlite (ou browser.db)",
    android: "org.mozilla.firefox → files/<profil>/places.sqlite, cookies.sqlite",
  },
  {
    b: "Samsung Internet",
    ios: "— (Android uniquement)",
    android: "com.sec.android.app.sbrowser → app_sbrowser/Default/History",
  },
  {
    b: "Opera / Opera GX",
    ios: "com.opera.OperaTouch · com.opera.mini.ios → <GUID>/…/History",
    android: "com.opera.browser · com.opera.gx → app_opera/.../History",
  },
  {
    b: "Opera Mini",
    ios: "com.opera.mini.ios",
    android: "com.opera.mini.native → files/ (format propriétaire)",
  },
  {
    b: "UC Browser",
    ios: "com.ucweb.iosbrowser",
    android: "com.UCMobile.intl / com.ucmobile → …/UCDownloads, bases SQLite d'historique",
  },
  {
    b: "Brave",
    ios: "com.brave.ios.browser → <GUID>/…/Default/History",
    android: "com.brave.browser → app_chrome/Default/History",
  },
  {
    b: "Vivaldi",
    ios: "— (surtout Android)",
    android: "com.vivaldi.browser → app_vivaldi/Default/History",
  },
  {
    b: "Yandex",
    ios: "ru.yandex.mobile.search",
    android: "com.yandex.browser → app_yandex/Default/History",
  },
  {
    b: "Arc",
    ios: "company.thebrowser.arc → <GUID>/…/User Data/Default/History",
    android: "— (pas d'application Android)",
  },
];

// fichiers clés à fournir par navigateur
export const HELP_FILES =
  "Chromium (Chrome/Edge/Brave/Opera/Vivaldi/Yandex/Arc/Samsung/UC) : History, Cookies (ou Network\\Cookies), Web Data, Login Data, Bookmarks, Shortcuts, Top Sites, Favicons, Preferences. " +
  "Firefox (bureau & Fenix Android) : places.sqlite, cookies.sqlite, formhistory.sqlite, logins.json, favicons.sqlite, sessionstore.jsonlz4. " +
  "Safari (macOS & iOS) : History.db, Bookmarks.plist/db, Downloads.plist. IE/Edge Legacy : WebCacheV01.dat. " +
  "P2P : eMule / aMule (known.met, *.part.met, StoredSearches.met, AC_SearchStrings.dat, shareddir.dat, sharedfiles.dat, downloads.txt, server.met, clients.met, emfriends.met, preferences.ini/.dat, statistics.ini, *.emulecollection), Shareaza (Library1/2.dat, Searches.dat, Profile.xml, *.sd), BitTorrent (*.torrent, *.fastresume, Transmission *.resume, resume.dat, settings.dat, dht.dat, qBittorrent.ini, qbittorrent.log), FrostWire / LimeWire (*.props), exécutables et désinstalleurs (version, date d'installation), ruches NTUSER.DAT, SOFTWARE et SYSTEM (traces P2P du registre). " +
  "Activité Windows : dossiers Recent (*.lnk), AutomaticDestinations / CustomDestinations (Jump Lists) et Prefetch (*.pf, compressés ou non) chargés en bloc, ActivitiesCache.db (Timeline), Amcache.hve, SRUDB.dat (repéré, pas encore lu). " +
  "L'auto-détection repose sur le CONTENU (signatures + tables SQLite) : elle reconnaît ces bases quel que soit le chemin, y compris depuis une extraction de système de fichiers mobile montée en dossier.";

// guide d'utilisation affiché en tête du panneau d'aide
export function SqliteBox({ x, y, title, fields, dashed }: { x: number; y: number; title: string; fields: string[]; dashed?: boolean }) {
  const w = 200;
  const h = 28 + fields.length * 15 + 8;
  return (
    <g>
      <rect x={x} y={y} width={w} height={h} rx={6} fill="none" stroke="currentColor" strokeWidth={1.2} strokeDasharray={dashed ? "4 3" : undefined} />
      <text x={x + 10} y={y + 18} fontSize={13} fontWeight="bold" fill="currentColor">{title}</text>
      <line x1={x} x2={x + w} y1={y + 24} y2={y + 24} stroke="currentColor" strokeOpacity={0.4} />
      {fields.map((f, i) => (
        <text key={f} x={x + 10} y={y + 40 + i * 15} fontSize={11} fill="currentColor">{f}</text>
      ))}
    </g>
  );
}

export function SqliteHelp() {
  return (
    <div>
      <p style={{ fontSize: 12 }}>
        L'export SQLite produit une seule base contenant tous les artefacts chargés. Les flèches indiquent les clés étrangères ;
        les tables de synthèse se relient aux sources par la colonne <code>navigateur</code>.
      </p>
      <svg viewBox="0 0 760 560" width="100%" style={{ color: "inherit", maxWidth: 760 }}>
        <defs>
          <marker id="sqlarr" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto-start-reverse">
            <path d="M0,0 L10,5 L0,10 z" fill="currentColor" />
          </marker>
        </defs>
        <rect x={10} y={200} width={740} height={340} rx={10} fill="none" stroke="currentColor" strokeOpacity={0.35} strokeDasharray="6 4" />
        <text x={24} y={218} fontSize={11} fill="currentColor" fillOpacity={0.7}>Tables de synthèse, tous navigateurs (liées par la colonne navigateur)</text>
        <SqliteBox x={20} y={30} title="artefacts" fields={["id (PK)", "navigateur", "preuve", "chemin", "sha256", "nature"]} />
        <SqliteBox x={280} y={30} title="categories" fields={["id (PK)", "artefact_id (FK)", "nom", "colonnes", "nb_lignes"]} />
        <SqliteBox x={540} y={30} title="lignes" fields={["id (PK)", "categorie_id (FK)", "artefact_id (FK)", "valeurs (JSON)"]} />
        <line x1={220} y1={90} x2={278} y2={90} stroke="currentColor" strokeWidth={1.2} markerEnd="url(#sqlarr)" />
        <line x1={480} y1={90} x2={538} y2={90} stroke="currentColor" strokeWidth={1.2} markerEnd="url(#sqlarr)" />
        <text x={236} y={82} fontSize={10} fill="currentColor">1 → n</text>
        <text x={496} y={82} fontSize={10} fill="currentColor">1 → n</text>
        <line x1={120} y1={156} x2={120} y2={200} stroke="currentColor" strokeDasharray="4 3" markerEnd="url(#sqlarr)" />
        <SqliteBox x={20} y={230} title="chronologie" fields={["date (ms)", "navigateur", "type", "detail", "source"]} />
        <SqliteBox x={280} y={230} title="telechargements" fields={["navigateur", "date (ms)", "fichier", "url", "taille_o"]} />
        <SqliteBox x={540} y={230} title="domaines" fields={["domaine", "visites", "premier", "dernier"]} />
        <SqliteBox x={20} y={400} title="medias_consultes" fields={["date (ms)", "navigateur", "type", "domaine", "url"]} />
        <SqliteBox x={280} y={400} title="bibliotheque" fields={["id (PK)", "categorie", "titre", "description", "requete"]} />
        <text x={540} y={420} fontSize={11} fill="currentColor">Requêtes prêtes à l'emploi :</text>
        <text x={540} y={436} fontSize={11} fill="currentColor">lisent les tables de synthèse</text>
        <text x={540} y={452} fontSize={11} fill="currentColor">et lignes / artefacts / categories.</text>
      </svg>
      <div className="field">
        <div className="k">Lecture</div>
        <div className="v">
          <div>• <code>lignes.valeurs</code> contient chaque ligne d'origine au format JSON, pour interroger sans perte.</div>
          <div>• Les dates sont stockées en millisecondes Unix : <code>datetime(date / 1000, 'unixepoch')</code>.</div>
          <div>• Les 10 requêtes de la table <code>bibliotheque</code> s'exécutent telles quelles dans DB Browser for SQLite.</div>
        </div>
      </div>
    </div>
  );
}

export const HELP_KEYS: [string, string][] = [
  ["Ctrl+F", "Aller au filtre de la vue"],
  ["Ctrl+O / Ctrl+S", "Ouvrir / enregistrer le cas"],
  ["↑ ↓, Pg↑ Pg↓, Début Fin", "Se déplacer dans le tableau"],
  ["Maj+↑ ↓, Maj+clic", "Étendre la sélection"],
  ["Ctrl+clic, Ctrl+A", "Ajouter une ligne / tout sélectionner"],
  ["Ctrl+C", "Copier les lignes sélectionnées (en-têtes + tabulations)"],
  ["Entrée", "Ouvrir le détail de la ligne courante"],
  ["← →", "Ligne précédente / suivante dans le détail"],
  ["M", "Marquer la sélection"],
  ["Échap", "Fermer la fenêtre, le menu, ou vider la sélection"],
];

export const HELP_GUIDE: { t: string; items: string[] }[] = [
  {
    t: "1. Charger les artefacts (menu Fichier)",
    items: [
      "Les commandes sont regroupées en menus : Fichier (chargement, cas, Quitter), Analyse (mots-clés, IOC, sources), Cas (informations du dossier, marquages), Affichage (thème, cookies / autofill, résultats vides) et Export. Le fuseau (UTC ou heure locale) reste visible dans la barre d'outils.",
      "Écran d'accueil (aucune source chargée) : quatre boutons — Image, Dossier, Ouvrir un cas, Ce poste — et la liste des derniers cas ouverts ou enregistrés.",
      "Glisser-déposer dans la fenêtre : une image (E01, brute, VHD / VHDX, AD1), un dossier, des bases ou un cas .nfcase sont chargés directement.",
      "La barre de titre de la fenêtre indique le cas et le nom des images chargées.",
      "Un chargement long peut être interrompu par « Annuler » dans la fenêtre de progression : rien de ce chargement n'est conservé.",
      "Auto-détection : profils des navigateurs installés sur ce poste (fermez-les d'abord).",
      "Dossier : scan récursif d'un dossier de profils extraits (X-Ways, Cellebrite…). Les jonctions et liens symboliques ne sont pas suivis : sur une image montée, « Application Data » ou « All Users » ne mènent pas au disque du poste d'analyse.",
      "Fichiers : une ou plusieurs bases précises.",
      "Image(s) E01, brutes, VHD / VHDX ou AD1 (FTK Imager, image logique : segments .ad2… dans le même dossier ; AD1 chiffré non lu) : une ou plusieurs images à la fois (disques de différenciation et instantanés .avhdx : laisser les disques parents dans le même dossier) ; lecture des volumes NTFS (Windows), ext4 (Android) et FAT/exFAT (clés USB, cartes SD). APFS (iOS, macOS) et F2FS (Android récent) ne sont pas lus. Une fenêtre indique la progression. Les fichiers extraits gardent leur date de modification d'origine (FAT : heure de l'appareil, sans fuseau) ; ils sont supprimés du dossier temporaire au démarrage, à « Tout effacer » et à l'ouverture d'un cas.",
      "Clichés instantanés (VSS) des volumes NTFS d'une image E01, brute ou VHD : chaque cliché est relu comme un volume à part (navigateurs, P2P, activité Windows). Les sources issues d'un cliché portent « VSS1_date » dans leur chemin : on y retrouve des historiques, bases et ruches tels qu'ils étaient avant une suppression ou un nettoyage.",
      "Ajouter une source (scellé) : nom du scellé, type (images, dossiers, fichiers, cache), plusieurs éléments. Option « Analyse approfondie » : parcourt tout le volume (hors Windows / Program Files) pour retrouver un Tor Browser déplacé ou renommé et les liens .onion (en clair, obfusqués, inversés, base64) dans les documents (docx, xlsx, odt, pdf, txt…). Résultats dans le navigateur « Analyse approfondie ».",
      "Cas (.nfcase) : Fichier › Enregistrer le cas conserve les sources, les informations du dossier, les marquages et les empreintes SHA-256 ; Ouvrir un cas recharge tout et signale les sources introuvables ou dont l'empreinte a changé.",
    ],
  },
  {
    t: "2. Naviguer",
    items: [
      "Colonne gauche : un bloc par navigateur, avec ses sous-onglets (historique, favoris, cookies, téléchargements…). Chaque entrée affiche son nombre entre parenthèses.",
      "Colonne Résultats : éléments d'identité (par catégories dépliantes : paiement, téléphones, emails, adresses, identité civile, sécurité sociale, véhicules), téléchargements, géolocalisations (adresses saisies, recherches cartographiques et coordonnées GPS sur carte, sans doublons), derniers onglets ouverts (état Ouvert / Fermé / Session précédente) avec la sous-partie « Onglets encore ouverts », VPN, éléments récupérés, crypto-actifs, top des domaines, dark web (.onion), réseaux sociaux, stockage cloud, synchronisation, appareils synchronisés, appareils Cast (Media Router), extensions, IOC, mots de passe Firefox, recherches / mots-clés, éléments marqués.",
      "Colonne Résultats : les entrées sont rangées en groupes repliables — Vue d'ensemble, Activité, Identité et comptes, Fichiers et envois, Anonymisation et risques, Technique, Recherches et marquages. Les entrées vides sont masquées (case « vides » ou menu Affichage pour les montrer, grisées). Le champ « chercher une vue… » filtre la liste (sans tenir compte des accents).",
      "Les blocs qui ont des sous-lignes (onglets, URLs saisies, engagement, réseaux sociaux, identité, mots de passe) sont fermés par défaut ; cliquez sur le chevron ▸ pour les déplier. Les blocs navigateurs sont aussi fermés par défaut : un clic sur le nom du navigateur les déplie. L'état déplié, le thème, le fuseau et la largeur de la colonne sont mémorisés d'une session à l'autre.",
      "Les colonnes d'affichage s'adaptent automatiquement au contenu. Double-clic sur la poignée à droite d'un en-tête : la colonne s'ajuste à la largeur de son texte le plus long.",
      "Tailles affichées en octets, Ko, Mo ou Go (base 1024) ; la valeur exacte en octets apparaît au survol et dans le détail. Le tri reste numérique et les exports conservent les octets.",
    ],
  },
  {
    t: "2 bis. Traces qui survivent à l'effacement (Résultats)",
    items: [
      "URLs saisies au clavier : visites dont l'adresse a été tapée (transition « Saisie URL », Chromium et Firefox). Sous-partie « Saisies barre d'adresse » : début de saisie et page choisie (Network Action Predictor, moz_inputhistory).",
      "URL décodées : liens magnet (info-hash, nom) et ed2k (nom, taille, hash) ouverts dans le navigateur, vidéos YouTube avec la position de lecture (t=), Google Maps (itinéraires étape par étape, lieux, recherches, coordonnées @lat,long).",
      "Effacements détectés : identifiants manquants dans les tables de visites et de téléchargements (et compteur sqlite_sequence) ; les dates des lignes voisines bornent la période effacée. Un trou en début de table peut venir de l'expiration automatique (90 jours sous Chromium) : à recouper. La même vue donne la date du dernier « Effacer les données de navigation » (Chromium, aussi placée dans la chronologie, type « Effacement »), les cases cochées et la période choisie dans la fenêtre d'effacement, l'effacement à la fermeture (cookies, historique), la navigation privée permanente et l'historique désactivé (Chromium Preferences, Firefox prefs.js). prefs.js ne contient que les réglages modifiés : un réglage absent garde sa valeur par défaut.",
      "Visites synchronisées : visites reçues d'un autre appareil par la synchronisation du compte (Chromium : table visit_source, GUID de l'appareil d'origine sous Chrome récent). Elles n'ont pas été faites sur ce poste ; la colonne « Origine » des visites indique Locale, Synchronisée, Extension ou Importée.",
      "Chemins de navigation : la colonne « Venant de » des visites donne l'URL de la page précédente ; la vue reconstitue la suite des pages qui mène à chaque page finale (recherche → site → page, 15 étapes au plus).",
      "Interactions par site (Chromium DIPS) : première et dernière interaction de l'utilisateur avec chaque site ; ce fichier n'est pas vidé avec l'historique. Médias lus (Media History) : titre, artiste, album, durée, position et temps regardé.",
      "URLs saisies (registre) : adresses tapées dans Internet Explorer ou Edge Legacy (NTUSER.DAT, TypedURLs ; date de saisie TypedURLsTime sous Windows 8 et plus, sinon date de la clé pour la plus récente).",
      "Onglets d'autres appareils (Safari CloudTabs.db) et onglets fermés récemment (RecentlyClosedTabs.plist). Cookies Safari lus dans Cookies.binarycookies.",
      "Serveurs contactés (Chromium Network Persistent State) : serveurs HTTP/2 ou QUIC et site depuis lequel ils ont été chargés. Sites HTTPS mémorisés (TransportSecurity) : Chromium n'enregistre qu'une empreinte de l'hôte ; elle est retrouvée à partir des sites de l'historique et des cookies du même profil, sinon l'empreinte est affichée.",
      "Partage et diffusion (P2P) : fichiers proposés ou envoyés à d'autres utilisateurs, du plus envoyé au moins. « Envoi constaté » : octets ou envois comptés ; « Demandes reçues » : fichier demandé sans envoi compté ; « Partage actif » : fichier coché comme partagé (Shareaza).",
      "Liens visités (Chromium Visited Links) : le fichier ne contient que des empreintes (MD5 salé). Les adresses du même profil (favicons, cookies, raccourcis, sites les plus visités, saisies, historique) sont testées une à une ; « Dans l'historique » = Non signale une page visitée dont la visite a disparu de l'historique. Le bilan donne le nombre d'empreintes non identifiées.",
      "Notifications : base Windows wpndatabase.db (texte affiché, application, navigateur émetteur, date d'arrivée, aussi dans la chronologie) et notifications conservées par Chromium (Platform Notifications : origine, textes, date estimée ; lecture générique, à vérifier).",
      "Cache Firefox (cache2) : chaque élément du cache disque — URL, dernière récupération, nombre de récupérations, statut HTTP, type, serveur, taille. Charger le fichier cache2/index (le dossier entries doit être à côté).",
      "Du navigateur au logiciel P2P : lien magnet ou ed2k, ou fichier .torrent, vu dans un navigateur puis retrouvé dans un logiciel P2P (même info-hash, même hash ED2K, même nom de .torrent). Montre l'enchaînement recherche → téléchargement.",
      "Listes d'empreintes : la liste de surveillance accepte un JSON Project VIC / VICS (empreintes MD5, SHA1, SHA256, ED2K, BTH et leur catégorie) ou une empreinte par ligne. La correspondance est exacte (empreinte entière), même sur des millions d'entrées.",
      "Export Timesketch / Plaso (menu Export) : tous les évènements datés de la chronologie, cookies et formulaires compris, en CSV UTC (message, datetime, timestamp, timestamp_desc).",
      "Temps passé par page (Firefox 90 et plus, moz_places_metadata) : début et fin de consultation, temps de lecture au premier plan, temps de frappe, touches pressées, défilement, recherche à l'origine et page précédente. Distingue une page lue d'une page seulement ouverte.",
      "Engagement par site et lecture de médias (Preferences Chromium), autorisations par site (permissions.sqlite) et sites HTTPS mémorisés (SiteSecurityServiceState) : conservés le plus souvent après « Effacer l'historique ».",
      "Origine des téléchargements : flux NTFS Zone.Identifier (zone, URL du fichier, page d'origine) des fichiers de Users (hors AppData) d'une image E01, ou de Téléchargements / Bureau / Documents en auto-détection.",
      "Cache (index) : cache HTTP Chromium lu par son index (blockfile ou Simple cache) — URL, date de réponse, statut, type, serveur, fichier de contenu.",
      "Applications web (IndexedDB) : e-mails, numéros / comptes (WhatsApp …@c.us), URL et textes extraits des bases IndexedDB de chaque site (Chromium et Firefox).",
      "Envois de fichiers (uploads) : ce que l'utilisateur a pu envoyer sur Internet. Fort : dossier ouvert dans le sélecteur de fichiers d'un envoi, par site et daté (Firefox content-prefs.sqlite, Chromium Preferences). Moyen : pages d'envoi ou d'édition de son contenu (YouTube Studio, TikTok Studio, WeTransfer, VirusTotal, GitHub upload, rédaction Gmail / Outlook). Indice : liens de partage (WeTransfer, MEGA, Drive, Dropbox… créés ou reçus), espaces de fichiers personnels, pages « upload ». Le contenu envoyé lui-même n'est pas conservé par le navigateur.",
      "Réseaux sociaux / messageries : une sous-ligne par application (WhatsApp, Snapchat, Discord, Facebook / Messenger, Instagram, Telegram, X, TikTok, LinkedIn, Reddit) regroupe le compte connecté (cookie c_user, ds_user_id, twid… : identifiant utilisateur), les identifiants enregistrés, les contacts (numéros wa.me, comptes …@c.us, e-mails relevés dans IndexedDB), les profils consultés (avec le nom tiré du titre de la page), les conversations, groupes, serveurs et invitations, les fichiers reçus ou téléchargés et les pages visitées ; occurrences, première et dernière date, navigateurs.",
      "Firefox et dérivés : LibreWolf, Waterfox, Floorp, Zen et Mullvad Browser sont reconnus (chemin) ; Safari iOS : onglets ouverts de BrowserState.db, avec la navigation privée.",
    ],
  },
  {
    t: "2 quinquies. Activité Windows (bloc « Activité Windows » du volet de gauche)",
    items: [
      "Détection automatique dans les images E01 / VHD / AD1, les dossiers et « Ce poste ». Recent, Prefetch et les dossiers de Jump Lists forment chacun une seule source.",
      "Windows Timeline (ActivitiesCache.db, Windows 10 1803+) : applications, fichiers et pages ouverts, durée au premier plan, textes copiés dans le presse-papiers synchronisé ; la table ActivityOperation garde des activités déjà retirées de la table principale.",
      "Fichiers ouverts (Recent\\*.lnk) : chemin de la cible, ses dates, le volume (type, numéro de série, nom), la machine NetBIOS et l'adresse MAC d'origine, l'empreinte SHA-256 de chaque raccourci.",
      "Jump Lists (AutomaticDestinations, CustomDestinations) : éléments récents par application, avec dernier accès, nombre d'accès et épinglage (DestList).",
      "Prefetch (Windows\\Prefetch\\*.pf, compressés ou non) : programme, nombre d'exécutions, dernière exécution et les 7 précédentes, documents de l'utilisateur chargés au lancement. Lecture des Prefetch compressés (Windows 8.1+) par l'API Windows.",
      "Amcache.hve : exécutables vus par le système (chemin, SHA-1, éditeur, version) même supprimés depuis, et applications installées. SRUM (SRUDB.dat) : la base est repérée et signalée, mais son format (ESE à pages de 4 Kio) n'est pas encore lu ; ses octets réseau par application ne sont donc pas affichés.",
      "Windows Timeline : seules les activités système subsistent sous Windows 11 (Timeline utilisateur retirée par Microsoft) ; la Timeline est exploitable sur Windows 10.",
      "En live, Prefetch, Amcache et SRUM sont verrouillés ou réservés aux administrateurs : ils sont ignorés sans erreur ; les lire depuis une image.",
    ],
  },
  {
    t: "2 quater. Logiciels P2P (bloc « P2P » du volet de gauche)",
    items: [
      "Détection automatique dans les images E01 / VHD / AD1 et les dossiers : eMule, aMule, Shareaza, qBittorrent, µTorrent, BitTorrent, Transmission, Vuze, Deluge, FrostWire, LimeWire, et fichiers .torrent isolés (Téléchargements, Bureau…). Le bloc « P2P » n'apparaît que si un logiciel est trouvé.",
      "Chaque logiciel affiche sa version et sa date d'installation : ressource de version de l'exécutable principal, date de modification du désinstalleur (Uninstall.exe, unins000.exe, uninst.exe, écrit à l'installation) ; à défaut AppVersion et statsDateTimeLastReset (eMule, première utilisation), journal qBittorrent, born_on (µTorrent). Les sources sont détaillées dans le sous-onglet « Installation ».",
      "Sous-onglets par artefact. eMule : fichiers connus (known.met, conservés après suppression du disque), téléchargements en cours (.part.met, downloads.txt), recherches saisies (AC_SearchStrings.dat) et résultats (StoredSearches.met), dossiers partagés, serveurs, pairs ayant échangé des données (clients.met), amis, hash utilisateur, configuration et statistiques.",
      "Shareaza (conversion du ShareazaParser Python) : bibliothèque partagée avec SHA1 / Tiger / MD5 / ED2K / BTH, fichiers récents, fichiers « fantômes » retirés de la bibliothèque, recherches et résultats (adresse du pair, logiciel, pseudo), profil (pseudo, GUID Gnutella / BitTorrent), téléchargements incomplets (.sd) et collections.",
      "BitTorrent : fichiers .torrent (contenu, info-hash calculé, tracker, lien magnet), données de reprise (dossier, dates d'ajout et de fin, octets reçus / envoyés, adresses des pairs), nœuds DHT et IP externe (dht.dat), paramètres et journal.",
      "« Synthèse P2P » : tous les éléments sur une vue (logiciel, version, installation, artefact, élément, date), exportable en CSV / XLSX et cochable dans les rapports HTML / PDF / XLSX. La base SQLite reprend tout et sa bibliothèque propose des requêtes P2P (logiciels installés, known.met, téléchargements, recherches, bibliothèque Shareaza, torrents, recherche d'un hash, identité réseau).",
      "Registre Windows (ruches NTUSER.DAT, SOFTWARE et SYSTEM extraites de l'image, ou registre de la machine avec « Ce poste ») : désinstallation (DisplayVersion, date = dernière écriture de la clé), exécutions UserAssist (nombre, dernière exécution), dernière exécution BAM, démarrage automatique (Run), associations magnet / ed2k / .torrent, règles du pare-feu, .torrent ouverts (RecentDocs) et toutes les valeurs des clés des éditeurs (Software\\Shareaza, BitTorrent, qBittorrent…).",
      "« Ce poste » cherche aussi les logiciels P2P : fichiers de Users et Program Files (copiés avec leur date) et registre lu en lecture seule (HKCU, HKLM\\SOFTWARE, HKLM\\SYSTEM).",
      "Limites : journaux de transactions des ruches (.LOG1 / .LOG2) non rejoués ; UsrClass.dat non lu (associations propres à l'utilisateur : lues seulement sur « Ce poste ») ; fichiers chiffrés d'Ares non pris en charge ; dates du journal qBittorrent en heure locale du poste.",
    ],
  },
  {
    t: "2 ter. Clavier",
    items: HELP_KEYS.map(([k, v]) => `${k} : ${v}.`).concat([
      "Les fenêtres ne se ferment plus par un clic à côté : bouton ou Échap. Si une saisie est en cours (source, annotation), une confirmation est demandée.",
      "Résultats de recherche par mots-clés : le mot trouvé est surligné en jaune et souligné dans chaque colonne et dans le détail de la ligne.",
      "Résultats de recherche (globale ou par mots-clés) : clic droit › « Aller à l'emplacement » ouvre la catégorie d'origine dans la colonne de gauche et sélectionne la ligne complète. Les filtres actifs sont effacés.",
      "Détail d'une ligne : boutons ◀ ▶ pour passer à la précédente ou la suivante, 📋 pour copier une valeur, liens cliquables.",
    ]),
  },
  {
    t: "3. Chronologie",
    items: [
      "Frise sous chaque vue datée : sélectionnez une période pour filtrer le tableau.",
      "Clic droit maintenu et déplacement : déplacement dans la frise.",
      "Survol : infobulle avec la date et le nombre d'éléments.",
      "Au zoom sur 3 jours ou moins, la frise passe en barres verticales.",
      "Dates affichées au format jj-mm-aaaa.",
    ],
  },
  {
    t: "4. Marquer et rechercher",
    items: [
      "Marquer : attribuez un marqueur, une couleur et une note à une ligne. Les éléments marqués sont regroupés dans Résultats › Éléments marqués.",
      "Clic droit sur une ligne (ou une sélection Ctrl+clic) : « Copier la ligne / les lignes » place en-têtes et valeurs (séparées par tabulations) dans le presse-papiers, collables dans Excel ou un rapport.",
      "Recherche globale : cherche un terme dans tous les artefacts chargés.",
      "Résultats › Recherches / mots-clés : n'affiche que les éléments marqués issus des recherches, avec le nombre de tagués et de trouvés.",
    ],
  },
  {
    t: "5. Carte et fuseaux",
    items: [
      "Géolocalisations : repères sur une carte sans fond, aucun accès réseau. « Charger le fond de carte » envoie la zone affichée à OpenStreetMap ; l'accord vaut pour la session. Les liens OpenStreetMap s'ouvrent dans le navigateur.",
      "Heatmap : répartition horaire selon le fuseau choisi (24 h).",
    ],
  },
  {
    t: "6. Rapport et exports",
    items: [
      "Rapport HTML ou PDF horodaté, avec les éléments marqués et les recherches par mots-clés.",
      "Export › Rapport HTML / PDF, classeur XLSX, base SQLite : une seule fenêtre de choix pour tous ces formats. Chaque section et chaque résultat (onglets, URLs saisies, effacements, traces persistantes, origine des téléchargements, cache, IndexedDB, et chaque réseau social / messagerie) a sa case ; « Tout cocher / tout décocher » en tête. Le rapport HTML / PDF reprend au plus 5 000 lignes par résultat supplémentaire ; le classeur XLSX (une feuille par résultat) et la base SQLite (une table res_… par résultat) contiennent tout.",
      "Limites rencontrées (groupe Technique) : ce que l'outil n'a pas pu lire, ou a lu en partie. Cette liste figure dans chaque rapport HTML et PDF et dans la base SQLite. À consulter avant de conclure à une absence de trace.",
      "Carte des géolocalisations du rapport HTML : décochée par défaut, car elle se charge en ligne à l'ouverture du rapport.",
      "Chaque export porte son empreinte SHA-256. Les vues « Éléments marqués » et « Recherches / mots-clés » s'exportent via le rapport.",
    ],
  },
  {
    t: "7. Fonctions particulières",
    items: [
      "Mots de passe Firefox : déchiffrement de key4.db et logins.json, sur copie uniquement. Mot de passe maître optionnel. Un champ affiché « <erreur : …> » indique un échec.",
      "Mots de passe Chromium : identifiants (URL, identifiant, mot de passe) par navigateur. Quand la base est sur ce poste, le mot de passe est déchiffré avec le compte Windows courant (clé du Local State protégée par DPAPI, puis AES-256-GCM) et la colonne « Statut » indique « Déchiffré ». Sinon la colonne montre « Chiffré » (image ou autre compte Windows : DPAPI refuse la clé) ou « App-bound (v20) — non déchiffrable » pour Chrome / Edge 127+, dont la clé est liée au service d'élévation du navigateur et n'est pas récupérable depuis une image. Le rapport indique le nombre d'identifiants déchiffrés et le nombre protégés par app-bound.",
      "Carving SQLite : récupération de lignes supprimées dans les bases chargées.",
      "IOC : chargement d'une liste d'indicateurs à croiser avec les artefacts.",
    ],
  },
  {
    t: "8. Principes",
    items: [
      "Lecture seule : les sources ne sont jamais modifiées. Les fichiers -wal et -shm sont copiés avec leur base.",
      "Empreintes SHA-256 pour les sources et les exports. Horodatages convertis depuis le référentiel de chaque navigateur.",
    ],
  },
  {
    t: "8. Base SQLite et médias consultés",
    items: [
      "Menu ⬇ Export › Base SQLite (tous navigateurs) : une seule base contenant tous les artefacts chargés. Les tables artefacts, categories et lignes sont reliées par clés étrangères ; l'onglet Aide › SQLite montre le schéma.",
      "La table bibliotheque contient 10 requêtes prêtes à l'emploi, exécutables dans DB Browser for SQLite.",
      "Résultats › Médias consultés : images et vidéos dont l'URL figure dans l'historique, classées par date.",
      "« Charger les vignettes » associe les médias d'un dossier de cache à leur URL d'historique et affiche une vignette quand elle existe. Sans vignette, le type (Image ou Vidéo) est indiqué.",
    ],
  },
  {
    t: "9. Organiser les tableaux",
    items: [
      "Déplacer une colonne : maintenez le bouton gauche sur son en-tête et glissez-la à la position voulue ; un trait bleu indique l'emplacement de dépôt.",
      "L'ordre des colonnes est mémorisé pour chaque type de vue et reste en place jusqu'à un nouveau déplacement.",
      "Filtrer par colonne : tapez dans la case « filtrer… » sous l'en-tête. Les filtres se cumulent et sont remis à zéro au changement de vue.",
      "Le filtre texte et la plage de dates, eux, restent appliqués d'une vue à l'autre : un bandeau « Filtres actifs » les rappelle au-dessus du tableau, avec un bouton « Tout effacer ». La plage de dates suit le fuseau choisi (UTC ou heure locale).",
      "Un clic sur l'en-tête trie toujours la colonne ; le déplacement n'ouvre pas le tri.",
      "Les en-têtes et la ligne de filtres restent affichés en haut pendant le défilement : inutile de remonter le tableau pour trier, filtrer ou redimensionner.",
      "Élargir ou rétrécir une colonne : le trait clair au bord droit de chaque en-tête est la poignée ; il se surligne au survol, glissez-le. Les bords de colonnes sont prolongés dans les lignes.",
    ],
  },
];


/** Fenêtre d'aide : guide d'utilisation, schéma SQLite, emplacements des profils. */
export function HelpModal({ version, onClose }: { version: string; onClose: () => void }) {
  const [helpTab, setHelpTab] = useState<"guide" | "sqlite">("guide");
  return (
    <Modal wide onClose={onClose} label="Aide">
      <h3>NavForensics — Aide</h3>
      <div className="field">
        <div className="k">Logiciel</div>
        <div className="v">NavForensics v{version || "?"}</div>
      </div>
      <div className="field">
        <div className="k">Auteur</div>
        <div className="v">SCHMITT Franck</div>
      </div>
      <hr />
      <div className="tagbtns">
        <button className="btn" onClick={() => setHelpTab("guide")}>
          {helpTab === "guide" ? "✓ " : ""}Guide d'utilisation
        </button>
        <button className="btn" onClick={() => setHelpTab("sqlite")}>
          {helpTab === "sqlite" ? "✓ " : ""}SQLite
        </button>
      </div>
      {helpTab === "sqlite" ? (
        <SqliteHelp />
      ) : (
        HELP_GUIDE.map((g) => (
          <div className="field" key={g.t}>
            <div className="k">{g.t}</div>
            <div className="v">
              {g.items.map((it, i) => (
                <div key={i}>• {it}</div>
              ))}
            </div>
          </div>
        ))
      )}
      <hr />
      <div className="field">
        <div className="k">Principe forensique</div>
        <div className="v">
          Lecture seule sur une copie (fichiers -wal/-shm inclus), empreinte SHA-256,
          horodatages convertis depuis chaque référentiel navigateur (une date antérieure
          à 1990 est un champ vide ou nul et n'est pas affichée). Déchiffrement des
          identifiants Firefox disponible (key4.db + logins.json, sur copie).
        </div>
      </div>
      <hr />
      <div className="k">Chargement des artefacts</div>
      <div className="v">
        • <b>Auto-détection</b> : charge les profils des navigateurs installés sur <b>cette machine</b> (poste d'analyse) — fermez les navigateurs pour éviter les verrous.<br />
        • <b>Dossier</b> : analyse récursivement un dossier contenant des profils/artefacts extraits (X-Ways…).<br />
        • <b>Fichiers</b> : charge une ou plusieurs bases précises.
      </div>
      <hr />
      <div className="k">Emplacements des profils — Bureau (Windows / macOS / Linux)</div>
      <div className="v" style={{ marginBottom: 6 }}>
        Windows XP : remplacer <span className="mono">%LOCALAPPDATA%</span> par <span className="mono">%USERPROFILE%\Local Settings\Application Data</span> et <span className="mono">%APPDATA%</span> par <span className="mono">%USERPROFILE%\Application Data</span>. Chemins identiques de Windows Vista à 11 (26H2).
      </div>
      <table className="helptab">
        <thead>
          <tr><th>Navigateur</th><th>Windows</th><th>macOS / Linux</th></tr>
        </thead>
        <tbody>
          {HELP_LOCATIONS.map((h) => (
            <tr key={h.b}>
              <td>{h.b}</td>
              <td className="mono">{h.win}</td>
              <td>{h.other}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="k" style={{ marginTop: 10 }}>Emplacements des profils — Mobile (iOS 14→27 / Android 12→16)</div>
      <div className="v" style={{ marginBottom: 6 }}>
        Nécessite une extraction de système de fichiers complète (Cellebrite FFS, GrayKey, checkm8 pour iOS ; extraction physique / FFS pour Android), puis « Dossier » pour scanner l'arborescence montée. iOS : conteneur d'app sous <span className="mono">/private/var/mobile/Containers/Data/Application/&lt;GUID&gt;/</span>. Android : <span className="mono">/data/data/&lt;paquet&gt;/</span>.
      </div>
      <table className="helptab">
        <thead>
          <tr><th>Navigateur</th><th>iOS (bundle → base)</th><th>Android (paquet → base)</th></tr>
        </thead>
        <tbody>
          {HELP_MOBILE.map((h) => (
            <tr key={h.b}>
              <td>{h.b}</td>
              <td className="mono">{h.ios}</td>
              <td className="mono">{h.android}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="field">
        <div className="k">Fichiers clés</div>
        <div className="v">{HELP_FILES}</div>
      </div>
      <button className="btn" onClick={() => onClose()}>Fermer</button>
    </Modal>
  );
}
