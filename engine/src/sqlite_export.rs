//! Export de tous les artefacts chargés dans une seule base SQLite.
//!
//! Schéma relationnel :
//! - `artefacts` (1) → `categories` (n) → `lignes` (n) : contenu brut de chaque source ;
//! - `chronologie`, `telechargements`, `domaines`, `medias_consultes` : vues unifiées
//!   tous navigateurs, liées aux sources par la colonne `navigateur` ;
//! - `limites` : ce que l'outil n'a pas pu lire, ou a lu en partie ;
//! - `bibliotheque` : requêtes prêtes à l'emploi ;
//! - `meta` : paramètres de l'export.

use crate::model::{Artifact, Cell, Row};
use rusqlite::{params, Connection, Transaction};
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::Path;

const SCHEMA: &str = "
CREATE TABLE meta (cle TEXT PRIMARY KEY, valeur TEXT);
CREATE TABLE artefacts (
    id INTEGER PRIMARY KEY, navigateur TEXT, preuve TEXT, chemin TEXT, sha256 TEXT, nature TEXT);
CREATE TABLE categories (
    id INTEGER PRIMARY KEY,
    artefact_id INTEGER NOT NULL REFERENCES artefacts(id),
    nom TEXT, colonnes TEXT, nb_lignes INTEGER);
CREATE TABLE lignes (
    id INTEGER PRIMARY KEY,
    categorie_id INTEGER NOT NULL REFERENCES categories(id),
    artefact_id INTEGER NOT NULL REFERENCES artefacts(id),
    valeurs TEXT);
CREATE INDEX idx_categories_artefact ON categories(artefact_id);
CREATE INDEX idx_lignes_categorie ON lignes(categorie_id);
CREATE INDEX idx_lignes_artefact ON lignes(artefact_id);
CREATE TABLE bibliotheque (
    id INTEGER PRIMARY KEY, categorie TEXT, titre TEXT, description TEXT, requete TEXT);
-- Toutes les lignes avec leur navigateur, leur source et leur catégorie :
-- json_extract(valeurs, '$.Colonne') lit une colonne (nom entre guillemets doubles s'il contient des espaces) ; dates en ms UTC.
CREATE VIEW v_lignes AS
    SELECT l.id, a.navigateur, a.preuve, a.chemin, c.nom AS categorie, l.valeurs
    FROM lignes l JOIN categories c ON c.id = l.categorie_id JOIN artefacts a ON a.id = l.artefact_id;
";

/// Requêtes prêtes à l'emploi : (catégorie, titre, description, requête).
pub const BIBLIOTHEQUE: &[(&str, &str, &str, &str)] = &[
    ("Vue d'ensemble", "Volumes par source",
     "Nombre de lignes extraites par artefact (jointure artefacts / lignes).",
     "SELECT a.navigateur, a.preuve, a.chemin, COUNT(l.id) AS lignes FROM artefacts a LEFT JOIN lignes l ON l.artefact_id = a.id GROUP BY a.id ORDER BY lignes DESC;"),
    ("Vue d'ensemble", "Activité par navigateur",
     "Nombre d'événements chronologiques par navigateur.",
     "SELECT navigateur, COUNT(*) AS evenements FROM chronologie GROUP BY navigateur ORDER BY evenements DESC;"),
    ("Vue d'ensemble", "Activité par jour (UTC)",
     "Événements par jour, tous navigateurs confondus.",
     "SELECT date(date / 1000, 'unixepoch') AS jour, COUNT(*) AS evenements FROM chronologie WHERE date IS NOT NULL GROUP BY jour ORDER BY jour;"),
    ("Navigation", "Domaines les plus visités",
     "Domaines classés par nombre de visites.",
     "SELECT domaine, visites, premier, dernier FROM domaines ORDER BY visites DESC LIMIT 100;"),
    ("Navigation", "Chronologie détaillée",
     "Tous les événements, du plus récent au plus ancien.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, type, detail, source FROM chronologie ORDER BY date DESC;"),
    ("Médias", "Images et vidéos consultées",
     "Médias dont l'URL figure dans l'historique, du plus récent au plus ancien.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, type, domaine, url FROM medias_consultes ORDER BY date DESC;"),
    ("Médias", "Médias par domaine",
     "Nombre d'images et de vidéos consultées par domaine.",
     "SELECT domaine, type, COUNT(*) AS consultations FROM medias_consultes GROUP BY domaine, type ORDER BY consultations DESC;"),
    ("Téléchargements", "Téléchargements",
     "Fichiers téléchargés, avec date, URL et taille.",
     "SELECT datetime(date / 1000, 'unixepoch') AS date_utc, navigateur, fichier, url, taille_o FROM telechargements ORDER BY date DESC;"),
    ("Recherche", "Recherche d'un mot dans toutes les lignes",
     "Remplacer MOT par le terme recherché (LIKE insensible à la casse pour l'ASCII).",
     "SELECT a.navigateur, c.nom AS categorie, l.valeurs FROM lignes l JOIN categories c ON c.id = l.categorie_id JOIN artefacts a ON a.id = l.artefact_id WHERE l.valeurs LIKE '%MOT%' LIMIT 500;"),
    ("Intégrité", "Empreintes des sources",
     "Chemin et SHA-256 de chaque source chargée.",
     "SELECT navigateur, preuve, chemin, sha256 FROM artefacts ORDER BY navigateur;"),
    // --- Effacements -----------------------------------------------------------
    ("Effacements", "Effacements détectés (identifiants manquants)",
     "Blocs d'identifiants manquants dans les visites et téléchargements ; les dates encadrent la période effacée. Un trou en « Debut » peut venir de l'expiration automatique.",
     "SELECT navigateur, preuve, json_extract(valeurs,'$.Table') AS table_, json_extract(valeurs,'$.Position') AS position, json_extract(valeurs,'$.\"Premier id manquant\"') AS premier_id, json_extract(valeurs,'$.\"Dernier id manquant\"') AS dernier_id, json_extract(valeurs,'$.\"Lignes manquantes\"') AS lignes_manquantes, datetime(CAST(json_extract(valeurs,'$.\"Date avant\"') AS INTEGER)/1000,'unixepoch') AS date_avant_utc, datetime(CAST(json_extract(valeurs,'$.\"Date apres\"') AS INTEGER)/1000,'unixepoch') AS date_apres_utc FROM v_lignes WHERE categorie = 'Effacements detectes (identifiants manquants)' ORDER BY lignes_manquantes DESC;"),
    ("Effacements", "Volume effacé par navigateur et par table",
     "Total des lignes manquantes hors expiration de début de table.",
     "SELECT navigateur, json_extract(valeurs,'$.Table') AS table_, COUNT(*) AS trous, SUM(json_extract(valeurs,'$.\"Lignes manquantes\"')) AS lignes_manquantes FROM v_lignes WHERE categorie = 'Effacements detectes (identifiants manquants)' AND json_extract(valeurs,'$.Position') NOT LIKE 'Debut%' GROUP BY navigateur, table_ ORDER BY lignes_manquantes DESC;"),
    ("Effacements", "Sites engagés absents de l'historique",
     "Origines au score d'engagement (Preferences) dont aucune URL ne figure dans l'historique : visites probablement effacées.",
     "WITH h AS (SELECT DISTINCT lower(substr(r, 1, instr(r || '/', '/') - 1)) AS hote FROM (SELECT substr(u, instr(u, '://') + 3) AS r FROM (SELECT json_extract(valeurs,'$.URL') AS u FROM v_lignes WHERE categorie IN ('Visites','Historique (URLs)')) WHERE u LIKE '%://%')) SELECT e.navigateur, json_extract(e.valeurs,'$.Origine') AS origine, json_extract(e.valeurs,'$.Score') AS score, datetime(CAST(json_extract(e.valeurs,'$.\"Dernier engagement\"') AS INTEGER)/1000,'unixepoch') AS dernier_engagement_utc FROM v_lignes e WHERE e.categorie = 'Engagement par site (persiste apres effacement)' AND lower(replace(replace(replace(replace(json_extract(e.valeurs,'$.Origine'),'https://',''),'http://',''),':443',''),':80','')) NOT IN (SELECT hote FROM h) ORDER BY CAST(score AS REAL) DESC;"),
    ("Effacements", "Sites HTTPS mémorisés absents de l'historique",
     "Hôtes HSTS (SiteSecurityServiceState) sans aucune URL correspondante dans l'historique.",
     "WITH h AS (SELECT DISTINCT lower(substr(r, 1, instr(r || '/', '/') - 1)) AS hote FROM (SELECT substr(u, instr(u, '://') + 3) AS r FROM (SELECT json_extract(valeurs,'$.URL') AS u FROM v_lignes WHERE categorie IN ('Visites','Historique (URLs)')) WHERE u LIKE '%://%')) SELECT s.navigateur, json_extract(s.valeurs,'$.Hote') AS hote, json_extract(s.valeurs,'$.\"Score (visites)\"') AS score, date(CAST(json_extract(s.valeurs,'$.\"Dernier acces\"') AS INTEGER)/1000,'unixepoch') AS dernier_acces FROM v_lignes s WHERE s.categorie = 'Sites HTTPS memorises (HSTS)' AND lower(json_extract(s.valeurs,'$.Hote')) NOT IN (SELECT hote FROM h) ORDER BY dernier_acces DESC;"),
    // --- Saisies -----------------------------------------------------------------
    ("Saisies", "URLs saisies au clavier",
     "Visites dont l'adresse a été tapée dans la barre d'adresse (Chromium : Transition, Firefox : Type).",
     "SELECT datetime(CAST(json_extract(valeurs,'$.\"Date visite\"') AS INTEGER)/1000,'unixepoch') AS date_utc, navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.Titre') AS titre FROM v_lignes WHERE categorie = 'Visites' AND 'Saisie URL' IN (json_extract(valeurs,'$.Transition'), json_extract(valeurs,'$.Type')) ORDER BY date_utc DESC;"),
    ("Saisies", "Texte tapé dans la barre d'adresse",
     "Début de saisie et page finalement ouverte (Network Action Predictor, moz_inputhistory).",
     "SELECT navigateur, json_extract(valeurs,'$.\"Texte saisi\"') AS texte_saisi, json_extract(valeurs,'$.URL') AS url, categorie FROM v_lignes WHERE categorie LIKE 'Saisies barre d''adresse%' ORDER BY texte_saisi;"),
    // --- Traces persistantes ---------------------------------------------------------
    ("Traces persistantes", "Engagement par site",
     "Score d'engagement (Preferences Chromium), conservé après « Effacer l'historique ».",
     "SELECT navigateur, json_extract(valeurs,'$.Origine') AS origine, CAST(json_extract(valeurs,'$.Score') AS REAL) AS score, datetime(CAST(json_extract(valeurs,'$.\"Dernier engagement\"') AS INTEGER)/1000,'unixepoch') AS dernier_engagement_utc FROM v_lignes WHERE categorie = 'Engagement par site (persiste apres effacement)' ORDER BY score DESC;"),
    ("Traces persistantes", "Autorisations sensibles accordées",
     "Caméra, micro, géolocalisation, notifications… autorisées par site (permissions.sqlite).",
     "SELECT navigateur, json_extract(valeurs,'$.Origine') AS origine, json_extract(valeurs,'$.Autorisation') AS autorisation, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie = 'Autorisations par site' AND json_extract(valeurs,'$.Decision') = 'Autorisee' ORDER BY date_utc DESC;"),
    ("Traces persistantes", "Sites HTTPS mémorisés (HSTS) récents",
     "Hôtes HSTS du plus récemment accédé au plus ancien.",
     "SELECT navigateur, json_extract(valeurs,'$.Hote') AS hote, json_extract(valeurs,'$.\"Score (visites)\"') AS score, date(CAST(json_extract(valeurs,'$.\"Dernier acces\"') AS INTEGER)/1000,'unixepoch') AS dernier_acces FROM v_lignes WHERE categorie = 'Sites HTTPS memorises (HSTS)' ORDER BY dernier_acces DESC LIMIT 500;"),
    // --- Téléchargements -------------------------------------------------------------
    ("Téléchargements", "Origine des fichiers (Zone.Identifier)",
     "URL et page d'origine des fichiers téléchargés, relevées dans les flux NTFS.",
     "SELECT json_extract(valeurs,'$.Fichier') AS fichier, json_extract(valeurs,'$.Zone') AS zone, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.\"Page d''origine\"') AS page_origine, json_extract(valeurs,'$.Taille') AS taille_o, preuve FROM v_lignes WHERE categorie = 'Fichiers telecharges (Zone.Identifier)' ORDER BY fichier;"),
    ("Téléchargements", "Fichiers sans trace dans l'historique des téléchargements",
     "Fichiers à Zone.Identifier dont l'URL n'apparaît dans aucun historique de téléchargement : historique effacé, autre navigateur ou autre logiciel.",
     "SELECT json_extract(z.valeurs,'$.Fichier') AS fichier, json_extract(z.valeurs,'$.URL') AS url, json_extract(z.valeurs,'$.\"Page d''origine\"') AS page_origine FROM v_lignes z WHERE z.categorie = 'Fichiers telecharges (Zone.Identifier)' AND json_extract(z.valeurs,'$.URL') <> '' AND json_extract(z.valeurs,'$.URL') NOT IN (SELECT url FROM telechargements WHERE url IS NOT NULL) ORDER BY fichier;"),
    ("Envois de fichiers", "Dossiers ouverts pour un envoi, par site",
     "Dossier choisi dans le sélecteur de fichiers d'un envoi (Firefox content-prefs browser.upload.lastDir, Chromium Preferences) : indice fort d'upload vers ce site.",
     "SELECT navigateur, json_extract(valeurs,'$.Site') AS site, json_extract(valeurs,'$.Dossier') AS dossier, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie = 'Envois de fichiers (dossier choisi par site)' ORDER BY date_utc DESC;"),
    ("Envois de fichiers", "Pages d'envoi et liens de partage visités",
     "Pages d'envoi (YouTube Studio, TikTok, WeTransfer, VirusTotal, GitHub upload…) et liens de transfert dans l'historique.",
     "SELECT datetime(CAST(coalesce(json_extract(valeurs,'$.\"Date visite\"'), json_extract(valeurs,'$.\"Derniere visite\"')) AS INTEGER)/1000,'unixepoch') AS date_utc, navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.Titre') AS titre FROM v_lignes WHERE categorie IN ('Visites','Historique (URLs)') AND (json_extract(valeurs,'$.URL') LIKE '%studio.youtube.com%' OR json_extract(valeurs,'$.URL') LIKE '%youtube.com/upload%' OR json_extract(valeurs,'$.URL') LIKE '%tiktok.com/%upload%' OR json_extract(valeurs,'$.URL') LIKE '%wetransfer.com%' OR json_extract(valeurs,'$.URL') LIKE '%we.tl/%' OR json_extract(valeurs,'$.URL') LIKE '%swisstransfer.com%' OR json_extract(valeurs,'$.URL') LIKE '%virustotal.com/gui/home/upload%' OR json_extract(valeurs,'$.URL') LIKE '%github.com/%/upload/%' OR json_extract(valeurs,'$.URL') LIKE '%mega.nz/%' OR json_extract(valeurs,'$.URL') LIKE '%/upload%') ORDER BY date_utc DESC;"),
    // --- Logiciels P2P ----------------------------------------------------------------------
    ("P2P", "Logiciels P2P installés (version, date d'installation)",
     "Une ligne par source datant ou versionnant un logiciel (exécutable + désinstalleur, preferences.ini, journal, settings.dat).",
     "SELECT navigateur AS logiciel, json_extract(valeurs,'$.Version') AS version, datetime(CAST(json_extract(valeurs,'$.\"Date d''installation\"') AS INTEGER)/1000,'unixepoch') AS installation_utc, json_extract(valeurs,'$.Source') AS source, json_extract(valeurs,'$.Emplacement') AS emplacement, preuve FROM v_lignes WHERE categorie = 'Installation' ORDER BY logiciel, installation_utc;"),
    ("P2P", "Volume d'artefacts par logiciel P2P",
     "Nombre de lignes par logiciel et par artefact.",
     "SELECT navigateur AS logiciel, categorie AS artefact, COUNT(*) AS lignes FROM v_lignes WHERE navigateur IN ('eMule','aMule','Shareaza','qBittorrent','µTorrent','BitTorrent','Transmission','Deluge','Vuze','FrostWire','LimeWire','Fichiers .torrent') GROUP BY logiciel, artefact ORDER BY logiciel, lignes DESC;"),
    ("P2P", "Fichiers téléchargés ou partagés (eMule known.met)",
     "Fichiers connus d'eMule, conservés même après suppression du disque : nom, taille, hash ED2K, dates, lien ed2k.",
     "SELECT navigateur, json_extract(valeurs,'$.Nom') AS nom, json_extract(valeurs,'$.Taille') AS taille_o, json_extract(valeurs,'$.\"Hash ED2K\"') AS hash_ed2k, datetime(CAST(json_extract(valeurs,'$.\"Date du fichier\"') AS INTEGER)/1000,'unixepoch') AS date_fichier_utc, datetime(CAST(json_extract(valeurs,'$.\"Dernier partage\"') AS INTEGER)/1000,'unixepoch') AS dernier_partage_utc, json_extract(valeurs,'$.\"Octets envoyes\"') AS octets_envoyes, json_extract(valeurs,'$.\"Lien ed2k\"') AS lien FROM v_lignes WHERE categorie = 'Fichiers connus (telecharges / partages)' ORDER BY date_fichier_utc DESC;"),
    ("P2P", "Téléchargements en cours ou incomplets",
     "eMule (.part.met, downloads.txt) et Shareaza (.sd) : nom, taille, hash ED2K, fichier temporaire, sources.",
     "SELECT navigateur, categorie, json_extract(valeurs,'$.Nom') AS nom, json_extract(valeurs,'$.Taille') AS taille_o, json_extract(valeurs,'$.\"Hash ED2K\"') AS hash_ed2k, coalesce(json_extract(valeurs,'$.\"Fichier .part\"'), json_extract(valeurs,'$.Fichier')) AS fichier, json_extract(valeurs,'$.Sources') AS sources, preuve FROM v_lignes WHERE categorie IN ('Fichiers en cours de telechargement (.part.met)', 'Liste des telechargements (downloads.txt)', 'Telechargement incomplet (.sd)') ORDER BY nom;"),
    ("P2P", "Recherches saisies dans les logiciels P2P",
     "Termes tapés (eMule AC_SearchStrings.dat, StoredSearches.met ; Shareaza Searches.dat).",
     "SELECT navigateur, categorie, coalesce(json_extract(valeurs,'$.Terme'), json_extract(valeurs,'$.Recherche')) AS terme, json_extract(valeurs,'$.Resultats') AS resultats FROM v_lignes WHERE categorie IN ('Recherches saisies', 'Recherches conservees', 'Recherches') AND navigateur IN ('eMule','aMule','Shareaza') ORDER BY navigateur, terme;"),
    ("P2P", "Résultats de recherche P2P contenant un mot",
     "Remplacer MOT ; noms de fichiers proposés par le réseau (eMule StoredSearches.met, Shareaza Searches.dat).",
     "SELECT navigateur, json_extract(valeurs,'$.Recherche') AS recherche, json_extract(valeurs,'$.Nom') AS nom, json_extract(valeurs,'$.Taille') AS taille_o, coalesce(json_extract(valeurs,'$.\"Hash ED2K\"'), json_extract(valeurs,'$.ED2K')) AS hash_ed2k, coalesce(json_extract(valeurs,'$.Client'), json_extract(valeurs,'$.Adresse')) AS pair FROM v_lignes WHERE categorie = 'Resultats de recherche' AND json_extract(valeurs,'$.Nom') LIKE '%MOT%' ORDER BY recherche, nom;"),
    ("P2P", "Bibliothèque partagée Shareaza (et fichiers retirés)",
     "Fichiers partagés par Shareaza (Library1/2.dat) avec hashes, et fichiers fantômes retirés de la bibliothèque.",
     "SELECT categorie, json_extract(valeurs,'$.Dossier') AS dossier, json_extract(valeurs,'$.Nom') AS nom, json_extract(valeurs,'$.Taille') AS taille_o, datetime(CAST(json_extract(valeurs,'$.\"Date du fichier\"') AS INTEGER)/1000,'unixepoch') AS date_utc, json_extract(valeurs,'$.Partage') AS partage, json_extract(valeurs,'$.SHA1') AS sha1, json_extract(valeurs,'$.ED2K') AS ed2k, json_extract(valeurs,'$.\"Telechargements (hits)\"') AS hits, json_extract(valeurs,'$.Envois') AS envois, preuve FROM v_lignes WHERE categorie IN ('Bibliotheque partagee', 'Fichiers fantomes (retires de la bibliotheque)') ORDER BY categorie, dossier, nom;"),
    ("P2P", "Torrents (fichiers .torrent et données de reprise)",
     "Contenu, info-hash, dossier de destination, dates d'ajout et de fin, volumes échangés, pairs.",
     "SELECT navigateur, categorie, json_extract(valeurs,'$.Nom') AS nom, json_extract(valeurs,'$.\"Info-hash\"') AS info_hash, json_extract(valeurs,'$.Taille') AS taille_o, json_extract(valeurs,'$.Dossier') AS dossier, datetime(CAST(coalesce(json_extract(valeurs,'$.\"Ajoute le\"'), json_extract(valeurs,'$.\"Cree le\"')) AS INTEGER)/1000,'unixepoch') AS date_utc, json_extract(valeurs,'$.\"Octets recus\"') AS octets_recus, json_extract(valeurs,'$.\"Octets envoyes\"') AS octets_envoyes, json_extract(valeurs,'$.Pairs') AS pairs, preuve FROM v_lignes WHERE categorie IN ('Fichiers .torrent', 'Torrents (donnees de reprise)') ORDER BY info_hash, categorie;"),
    ("P2P", "Recherche d'un hash dans les artefacts P2P",
     "Remplacer HASH (ED2K, SHA1, MD5 ou info-hash, sans distinction de casse) : où le fichier apparaît-il ?",
     "SELECT navigateur, categorie, preuve, valeurs FROM v_lignes WHERE navigateur IN ('eMule','aMule','Shareaza','qBittorrent','µTorrent','BitTorrent','Transmission','Deluge','Vuze','FrostWire','LimeWire','Fichiers .torrent') AND lower(valeurs) LIKE lower('%HASH%');"),
    ("P2P", "Identité sur les réseaux P2P et pairs connus",
     "Pseudo, hash utilisateur eMule, GUID Shareaza, serveurs, pairs ayant échangé des données, nœuds DHT.",
     "SELECT navigateur, categorie, coalesce(json_extract(valeurs,'$.Parametre'), json_extract(valeurs,'$.Nom'), json_extract(valeurs,'$.\"Hash client\"'), json_extract(valeurs,'$.Noeud')) AS element, coalesce(json_extract(valeurs,'$.Valeur'), json_extract(valeurs,'$.IP')) AS valeur, preuve FROM v_lignes WHERE (categorie IN ('Profil', 'Serveurs eD2K', 'Pairs connus (clients.met)', 'Amis', 'Noeuds DHT')) OR (categorie = 'Configuration' AND (json_extract(valeurs,'$.Parametre') LIKE '%Nick' OR json_extract(valeurs,'$.Parametre') LIKE 'Hash utilisateur%' OR json_extract(valeurs,'$.Parametre') LIKE '%IncomingDir' OR json_extract(valeurs,'$.Parametre') LIKE '%SavePath%')) ORDER BY navigateur, categorie;"),
    ("P2P", "Exécutions et traces P2P du registre Windows",
     "UserAssist (nombre et dernière exécution), BAM, démarrage automatique, associations magnet / ed2k / .torrent, pare-feu, .torrent ouverts (RecentDocs).",
     "SELECT navigateur, categorie, coalesce(json_extract(valeurs,'$.Programme'), json_extract(valeurs,'$.Nom'), json_extract(valeurs,'$.\"Protocole / extension\"'), json_extract(valeurs,'$.Regle'), json_extract(valeurs,'$.Fichier')) AS element, json_extract(valeurs,'$.Executions') AS executions, datetime(CAST(coalesce(json_extract(valeurs,'$.\"Derniere execution\"'), json_extract(valeurs,'$.\"Date de la cle\"')) AS INTEGER)/1000,'unixepoch') AS date_utc, coalesce(json_extract(valeurs,'$.Commande'), json_extract(valeurs,'$.Action')) AS detail, preuve FROM v_lignes WHERE categorie IN ('Executions (registre UserAssist)', 'Derniere execution (registre BAM)', 'Demarrage automatique (registre)', 'Associations (registre)', 'Pare-feu Windows (registre)', 'Fichiers .torrent ouverts (RecentDocs)') ORDER BY date_utc DESC;"),
    // --- Cache ---------------------------------------------------------------------------
    ("Cache", "Éléments du cache (index) sur une période",
     "Remplacer les deux dates (UTC) ; URL, statut, type et fichier de contenu.",
     "SELECT datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc, navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.Statut') AS statut, json_extract(valeurs,'$.Type') AS type, json_extract(valeurs,'$.Fichier') AS fichier FROM v_lignes WHERE categorie = 'Cache (index : URL, date, type)' AND date_utc BETWEEN '2026-01-01 00:00:00' AND '2026-12-31 23:59:59' ORDER BY date_utc;"),
    ("Cache", "Types de contenus en cache par domaine",
     "Nombre d'éléments en cache par domaine et type MIME.",
     "SELECT substr(json_extract(valeurs,'$.URL'), instr(json_extract(valeurs,'$.URL'),'://')+3, instr(substr(json_extract(valeurs,'$.URL'), instr(json_extract(valeurs,'$.URL'),'://')+3)||'/','/')-1) AS domaine, json_extract(valeurs,'$.Type') AS type, COUNT(*) AS elements FROM v_lignes WHERE categorie = 'Cache (index : URL, date, type)' GROUP BY domaine, type ORDER BY elements DESC LIMIT 200;"),
    // --- Applications web (IndexedDB) ------------------------------------------------------
    ("Applications web", "Contacts, comptes et e-mails (IndexedDB)",
     "Numéros, comptes WhatsApp (…@c.us) et adresses relevés dans les bases IndexedDB, par site.",
     "SELECT json_extract(valeurs,'$.Origine') AS origine, json_extract(valeurs,'$.Type') AS type, json_extract(valeurs,'$.Valeur') AS valeur, json_extract(valeurs,'$.Occurrences') AS occurrences, navigateur FROM v_lignes WHERE categorie = 'Applications web (IndexedDB)' AND json_extract(valeurs,'$.Type') IN ('Email','Telephone / compte') ORDER BY origine, type;"),
    ("Applications web", "Textes des applications web (IndexedDB)",
     "Phrases relevées dans les bases IndexedDB (messages, brouillons, titres…), par site.",
     "SELECT json_extract(valeurs,'$.Origine') AS origine, json_extract(valeurs,'$.Valeur') AS texte, json_extract(valeurs,'$.Occurrences') AS occurrences FROM v_lignes WHERE categorie = 'Applications web (IndexedDB)' AND json_extract(valeurs,'$.Type') = 'Texte' ORDER BY origine;"),
    // --- Réseaux sociaux / messageries ---------------------------------------------------------
    ("Réseaux sociaux", "Comptes connectés (cookies de session)",
     "Cookies d'identifiant ou de session des réseaux sociaux : c_user (Facebook), ds_user_id (Instagram), twid (X)… La valeur est chiffrée sous Chromium.",
     "SELECT navigateur, json_extract(valeurs,'$.Hote') AS hote, json_extract(valeurs,'$.Nom') AS cookie, coalesce(json_extract(valeurs,'$.Valeur'), json_extract(valeurs,'$.\"Valeur / chiffrement\"')) AS valeur, datetime(CAST(json_extract(valeurs,'$.\"Dernier acces\"') AS INTEGER)/1000,'unixepoch') AS dernier_acces_utc FROM v_lignes WHERE categorie = 'Cookies' AND json_extract(valeurs,'$.Nom') IN ('c_user','xs','ds_user_id','sessionid','twid','auth_token','uid_tt','li_at','reddit_session','wa_ul','stel_ssid','sc-a-session') ORDER BY hote, cookie;"),
    ("Réseaux sociaux", "Contacts WhatsApp (liens wa.me / send?phone=)",
     "Numéros de téléphone ouverts via un lien WhatsApp, dans toutes les URL.",
     "SELECT DISTINCT navigateur, categorie, json_extract(valeurs,'$.URL') AS url FROM v_lignes WHERE json_extract(valeurs,'$.URL') LIKE '%wa.me/%' OR json_extract(valeurs,'$.URL') LIKE '%whatsapp.com/send%phone=%' ORDER BY url;"),
    ("Réseaux sociaux", "Invitations de groupes et serveurs",
     "Liens d'invitation WhatsApp, Discord et Telegram dans toutes les URL.",
     "SELECT DISTINCT navigateur, categorie, json_extract(valeurs,'$.URL') AS url FROM v_lignes WHERE json_extract(valeurs,'$.URL') LIKE '%chat.whatsapp.com/%' OR json_extract(valeurs,'$.URL') LIKE '%discord.gg/%' OR json_extract(valeurs,'$.URL') LIKE '%discord.com/invite/%' OR json_extract(valeurs,'$.URL') LIKE '%t.me/+%' OR json_extract(valeurs,'$.URL') LIKE '%t.me/joinchat%' ORDER BY url;"),
    ("Réseaux sociaux", "Profils Facebook consultés (profile.php?id=)",
     "Identifiants numériques des profils Facebook ouverts, avec le titre de la page (nom affiché).",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.Titre') AS titre, datetime(CAST(json_extract(valeurs,'$.\"Date visite\"') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE json_extract(valeurs,'$.URL') LIKE '%facebook.com/profile.php?id=%' ORDER BY date_utc DESC;"),
    ("Réseaux sociaux", "Activité par réseau social et par jour",
     "Visites par jour sur WhatsApp, Snapchat, Discord, Facebook, Instagram, Telegram, X, TikTok.",
     "SELECT date(CAST(json_extract(valeurs,'$.\"Date visite\"') AS INTEGER)/1000,'unixepoch') AS jour, CASE WHEN json_extract(valeurs,'$.URL') LIKE '%whatsapp.%' OR json_extract(valeurs,'$.URL') LIKE '%wa.me%' THEN 'WhatsApp' WHEN json_extract(valeurs,'$.URL') LIKE '%snapchat.%' THEN 'Snapchat' WHEN json_extract(valeurs,'$.URL') LIKE '%discord%' THEN 'Discord' WHEN json_extract(valeurs,'$.URL') LIKE '%facebook.%' OR json_extract(valeurs,'$.URL') LIKE '%messenger.com%' THEN 'Facebook' WHEN json_extract(valeurs,'$.URL') LIKE '%instagram.%' THEN 'Instagram' WHEN json_extract(valeurs,'$.URL') LIKE '%telegram.%' OR json_extract(valeurs,'$.URL') LIKE '%t.me/%' THEN 'Telegram' WHEN json_extract(valeurs,'$.URL') LIKE '%://x.com%' OR json_extract(valeurs,'$.URL') LIKE '%twitter.com%' THEN 'X' WHEN json_extract(valeurs,'$.URL') LIKE '%tiktok.%' THEN 'TikTok' END AS service, COUNT(*) AS visites FROM v_lignes WHERE categorie = 'Visites' AND service IS NOT NULL GROUP BY jour, service ORDER BY jour DESC, visites DESC;"),
    // --- Onglets, dark web, comptes ------------------------------------------------------------
    ("Onglets", "Onglets encore ouverts",
     "Onglets de la dernière session de chaque profil, non fermés.",
     "SELECT navigateur, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.Titre') AS titre, json_extract(valeurs,'$.\"Navigation privee\"') AS navigation_privee, preuve FROM v_lignes WHERE categorie = 'Onglets ouverts (session)' AND json_extract(valeurs,'$.Etat') = 'Ouvert' ORDER BY date_utc DESC;"),
    ("Dark web", "Adresses .onion dans toutes les lignes",
     "Toute ligne mentionnant une adresse .onion, quelle que soit la catégorie.",
     "SELECT navigateur, categorie, preuve, valeurs FROM v_lignes WHERE valeurs LIKE '%.onion%' LIMIT 1000;"),
    ("Comptes", "Identifiants enregistrés",
     "Sites pour lesquels un identifiant est mémorisé (sans mot de passe).",
     "SELECT navigateur, coalesce(json_extract(valeurs,'$.\"URL origine\"'), json_extract(valeurs,'$.Hote')) AS site, json_extract(valeurs,'$.\"Nom utilisateur\"') AS utilisateur, json_extract(valeurs,'$.Utilisations') AS utilisations FROM v_lignes WHERE categorie LIKE 'Identifiants%' ORDER BY site;"),
    // --- Traces et profils complémentaires (2.30) ----------------------------------------------
    ("Navigation", "Chemins de navigation (recherche vers page)",
     "Suites de pages reconstituées (recherche → site → page) à partir des visites.",
     "SELECT navigateur, json_extract(valeurs,'$.Depart') AS depart, json_extract(valeurs,'$.Arrivee') AS arrivee, json_extract(valeurs,'$.Etapes') AS etapes, json_extract(valeurs,'$.Chemin') AS chemin, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie = 'Chemins de navigation' ORDER BY etapes DESC;"),
    ("Traces après effacement", "Liens visités absents de l'historique (Visited Links)",
     "URL dont l'empreinte figure dans Visited Links mais qui ne sont plus dans l'historique : visite effacée.",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.\"Trouvee dans\"') AS trouvee_dans FROM v_lignes WHERE categorie = 'Liens visites (Visited Links)' AND json_extract(valeurs,'$.\"Dans l''historique\"') = 'Non' ORDER BY url;"),
    ("Traces après effacement", "Interactions par site (DIPS)",
     "Première et dernière interaction de l'utilisateur par site (Chromium DIPS) ; conservées après effacement de l'historique.",
     "SELECT navigateur, json_extract(valeurs,'$.Site') AS site, datetime(CAST(json_extract(valeurs,'$.\"Premiere interaction\"') AS INTEGER)/1000,'unixepoch') AS premiere_utc, datetime(CAST(json_extract(valeurs,'$.\"Derniere interaction\"') AS INTEGER)/1000,'unixepoch') AS derniere_utc FROM v_lignes WHERE categorie = 'Interactions par site (DIPS)' ORDER BY derniere_utc DESC;"),
    ("Médias", "Médias lus (Media History)",
     "Titres lus par Chromium : artiste, album et temps regardé.",
     "SELECT navigateur, json_extract(valeurs,'$.Titre') AS titre, json_extract(valeurs,'$.Artiste') AS artiste, json_extract(valeurs,'$.Album') AS album, json_extract(valeurs,'$.\"Temps regarde (s)\"') AS temps_regarde_s, json_extract(valeurs,'$.URL') AS url, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie IN ('Medias lus (sessions)','Medias lus (temps de visionnage)') ORDER BY date_utc DESC;"),
    ("HTTPS", "Sites HTTPS mémorisés (HSTS)",
     "Hôtes mémorisés en HSTS (empreintes retrouvées via l'historique et les cookies du profil).",
     "SELECT navigateur, json_extract(valeurs,'$.Hote') AS hote, json_extract(valeurs,'$.Type') AS type, datetime(CAST(json_extract(valeurs,'$.\"Dernier acces\"') AS INTEGER)/1000,'unixepoch') AS dernier_acces_utc FROM v_lignes WHERE categorie = 'Sites HTTPS memorises (HSTS)' ORDER BY dernier_acces_utc DESC;"),
    ("Réseau", "Serveurs contactés (HTTP/2, QUIC)",
     "Serveurs avec lesquels le navigateur a négocié HTTP/2 ou QUIC, et site de premier niveau.",
     "SELECT navigateur, json_extract(valeurs,'$.Serveur') AS serveur, json_extract(valeurs,'$.\"Protocoles alternatifs\"') AS protocoles, json_extract(valeurs,'$.\"Contexte (site de premier niveau)\"') AS contexte FROM v_lignes WHERE categorie = 'Serveurs contactes (Network Persistent State)' ORDER BY serveur;"),
    ("Notifications", "Notifications (Windows et sites)",
     "Notifications affichées par Windows (wpndatabase) et conservées par Chromium (Platform Notifications).",
     "SELECT navigateur, categorie, json_extract(valeurs,'$.Application') AS application, json_extract(valeurs,'$.Origine') AS origine, json_extract(valeurs,'$.Texte') AS texte, datetime(CAST(json_extract(valeurs,'$.Date') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie IN ('Notifications Windows','Notifications des sites (Chromium)') ORDER BY date_utc DESC;"),
    ("Cache", "Cache disque Firefox (cache2)",
     "Éléments du cache disque Firefox : URL, dernière récupération, statut HTTP, type.",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, datetime(CAST(json_extract(valeurs,'$.\"Derniere recuperation\"') AS INTEGER)/1000,'unixepoch') AS derniere_recup_utc, json_extract(valeurs,'$.\"Statut HTTP\"') AS statut, json_extract(valeurs,'$.Type') AS type FROM v_lignes WHERE categorie = 'Cache Firefox (cache2)' ORDER BY derniere_recup_utc DESC;"),
    ("Navigation", "URLs saisies au clavier (registre TypedURLs)",
     "Adresses tapées dans Internet Explorer / Edge Legacy (NTUSER.DAT).",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, datetime(CAST(json_extract(valeurs,'$.\"Date saisie\"') AS INTEGER)/1000,'unixepoch') AS date_saisie_utc FROM v_lignes WHERE categorie = 'URLs saisies (registre TypedURLs)' ORDER BY date_saisie_utc DESC;"),
    ("Synchronisation", "Visites synchronisées (autre appareil)",
     "Visites reçues par la synchronisation du compte (faites sur un autre appareil).",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.\"Appareil d''origine (GUID)\"') AS appareil, datetime(CAST(json_extract(valeurs,'$.\"Date visite\"') AS INTEGER)/1000,'unixepoch') AS date_utc FROM v_lignes WHERE categorie = 'Visites' AND json_extract(valeurs,'$.Origine') LIKE 'Synchronisee%' ORDER BY date_utc DESC;"),
    ("Temps passé", "Temps passé par page (Firefox)",
     "Temps de lecture au premier plan et de frappe par page (moz_places_metadata).",
     "SELECT navigateur, json_extract(valeurs,'$.URL') AS url, json_extract(valeurs,'$.\"Temps de lecture (s)\"') AS lecture_s, json_extract(valeurs,'$.\"Temps de frappe (s)\"') AS frappe_s, datetime(CAST(json_extract(valeurs,'$.Debut') AS INTEGER)/1000,'unixepoch') AS debut_utc FROM v_lignes WHERE categorie = 'Temps passe par page' ORDER BY lecture_s DESC;"),
    ("Onglets", "Onglets d'autres appareils (iCloud)",
     "Onglets ouverts sur les autres appareils du compte iCloud (Safari CloudTabs).",
     "SELECT navigateur, json_extract(valeurs,'$.Appareil') AS appareil, json_extract(valeurs,'$.Titre') AS titre, json_extract(valeurs,'$.URL') AS url FROM v_lignes WHERE categorie = 'Onglets d''autres appareils (iCloud)' ORDER BY appareil;"),
    ("P2P", "Partage et diffusion (fichiers envoyés)",
     "Fichiers proposés ou envoyés à d'autres, du plus envoyé au moins (table partage_diffusion).",
     "SELECT indice, logiciel, fichier, empreinte, octets_envoyes, demandes_recues, envois, datetime(derniere_activite/1000,'unixepoch') AS derniere_activite_utc, source FROM partage_diffusion ORDER BY octets_envoyes DESC;"),
    ("P2P", "Du navigateur au logiciel P2P",
     "Lien magnet/ed2k ou .torrent vu dans un navigateur puis retrouvé dans un logiciel P2P (table navigateur_vers_p2p).",
     "SELECT lien, nom, navigateur, datetime(vu_dans_le_navigateur/1000,'unixepoch') AS vu_utc, url_ou_fichier, logiciel_p2p, trouve_dans, empreinte FROM navigateur_vers_p2p ORDER BY vu_utc DESC;"),
    ("Résultats cochés", "Tables des résultats exportés",
     "Tables res_… créées pour les résultats cochés à l'export (à interroger par SELECT * FROM <table>).",
     "SELECT name AS table_resultat FROM sqlite_master WHERE type = 'table' AND name LIKE 'res\\_%' ESCAPE '\\' ORDER BY name;"),
];

#[derive(Debug, Clone, Serialize)]
pub struct SqliteStats {
    pub artefacts: usize,
    pub categories: usize,
    pub lignes: usize,
    pub bibliotheque: usize,
}

/// Nom de colonne SQL : minuscules sans accents, séparateurs remplacés par `_`.
pub fn snake_col(s: &str) -> String {
    let mut out = String::new();
    let mut pending_sep = false;
    for ch in s.to_lowercase().chars().map(deaccent) {
        if ch.is_ascii_alphanumeric() {
            if pending_sep && !out.is_empty() {
                out.push('_');
            }
            out.push(ch);
            pending_sep = false;
        } else {
            pending_sep = true;
        }
    }
    if out.is_empty() { "colonne".into() } else { out }
}

fn deaccent(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        other => other,
    }
}

/// Crée une table à partir de colonnes et de lignes. Une colonne est INTEGER si sa
/// première valeur non vide est une date ou un entier, TEXT sinon.
fn write_rows(tx: &Transaction, table: &str, columns: &[&str], rows: &[Row]) -> Result<(), String> {
    let names: Vec<String> = columns.iter().map(|c| snake_col(c)).collect();
    let types: Vec<&str> = columns
        .iter()
        .map(|c| {
            let first = rows.iter().filter_map(|r| r.get(c)).find(|v| !matches!(v, Cell::Null));
            match first {
                Some(Cell::Time(_)) | Some(Cell::Int(_)) => "INTEGER",
                _ => "TEXT",
            }
        })
        .collect();
    let defs: Vec<String> = names.iter().zip(&types).map(|(n, t)| format!("\"{n}\" {t}")).collect();
    tx.execute_batch(&format!("CREATE TABLE \"{table}\" ({});", defs.join(", ")))
        .map_err(|e| e.to_string())?;
    let placeholders = (1..=names.len()).map(|i| format!("?{i}")).collect::<Vec<_>>().join(", ");
    let quoted: Vec<String> = names.iter().map(|n| format!("\"{n}\"")).collect();
    let sql = format!("INSERT INTO \"{table}\" ({}) VALUES ({placeholders})", quoted.join(", "));
    let mut ins = tx.prepare(&sql).map_err(|e| e.to_string())?;
    for r in rows {
        let vals: Vec<rusqlite::types::Value> = columns
            .iter()
            .map(|c| match r.get(c) {
                None | Some(Cell::Null) => rusqlite::types::Value::Null,
                Some(cell) => match cell {
                    Cell::Time(_) | Cell::Int(_) => match cell.time_ms().or(cell.int_val()) {
                        Some(i) => rusqlite::types::Value::Integer(i),
                        None => rusqlite::types::Value::Text(cell.as_search()),
                    },
                    _ => rusqlite::types::Value::Text(cell.as_search()),
                },
            })
            .collect();
        ins.execute(rusqlite::params_from_iter(vals)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn row_json(r: &Row, columns: &[String]) -> String {
    let mut map = serde_json::Map::new();
    for c in columns {
        let v = match r.get(c) {
            None | Some(Cell::Null) => serde_json::Value::Null,
            Some(cell) => serde_json::Value::String(cell.as_search()),
        };
        map.insert(c.clone(), v);
    }
    serde_json::Value::Object(map).to_string()
}

/// Écrit `dest` (remplacé s'il existe). Retourne les compteurs produits.
pub fn export_sqlite(
    arts: &[Artifact],
    dest: &Path,
    tz: &str,
    noisy: &BTreeSet<String>,
    results: &[crate::report::Section],
    limits: &[Row],
) -> Result<SqliteStats, String> {
    let _ = noisy; // l'inclusion des colonnes bruitées suit le réglage de la chronologie
    if dest.exists() {
        std::fs::remove_file(dest).map_err(|e| e.to_string())?;
    }
    let mut conn = Connection::open(dest).map_err(|e| e.to_string())?;
    conn.execute_batch(SCHEMA).map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(|e| e.to_string())?;
    let (mut n_cat, mut n_lig) = (0usize, 0usize);
    for art in arts {
        tx.execute(
            "INSERT INTO artefacts (navigateur, preuve, chemin, sha256, nature) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![art.browser, art.evidence, art.path, art.sha256, art.kind],
        )
        .map_err(|e| e.to_string())?;
        let aid = tx.last_insert_rowid();
        for cat in &art.categories {
            tx.execute(
                "INSERT INTO categories (artefact_id, nom, colonnes, nb_lignes) VALUES (?1, ?2, ?3, ?4)",
                params![aid, cat.name, cat.columns.join(", "), cat.rows.len() as i64],
            )
            .map_err(|e| e.to_string())?;
            let cid = tx.last_insert_rowid();
            n_cat += 1;
            for r in &cat.rows {
                tx.execute(
                    "INSERT INTO lignes (categorie_id, artefact_id, valeurs) VALUES (?1, ?2, ?3)",
                    params![cid, aid, row_json(r, &cat.columns)],
                )
                .map_err(|e| e.to_string())?;
                n_lig += 1;
            }
        }
    }
    // Vues unifiées tous navigateurs.
    let tl = crate::build_timeline(arts, noisy);
    write_rows(&tx, "chronologie", crate::TIMELINE_COLUMNS, &tl)?;
    let dl = crate::build_downloads(arts);
    write_rows(&tx, "telechargements", crate::DOWNLOADS_COLUMNS, &dl)?;
    let dom = crate::build_domain_summary(arts, noisy);
    write_rows(&tx, "domaines", crate::DOMAIN_COLUMNS, &dom)?;
    let med = crate::build_viewed_media(arts);
    write_rows(&tx, "medias_consultes", crate::MEDIA_VIEW_COLUMNS, &med)?;
    // Vues P2P calculées (sans catégorie d'artefact propre).
    let diff = crate::p2p::build_diffusion(arts);
    write_rows(&tx, "partage_diffusion", crate::p2p::DIFFUSION_COLUMNS, &diff)?;
    let chain = crate::p2p::build_browser_p2p(arts);
    write_rows(&tx, "navigateur_vers_p2p", crate::p2p::CHAIN_COLUMNS, &chain)?;
    write_rows(&tx, "limites", crate::LIMITS_COLUMNS, limits)?;
    // Résultats cochés à l'export : une table « res_<id> » chacun.
    for sec in results {
        let cols: Vec<&str> = sec.columns.iter().map(String::as_str).collect();
        write_rows(&tx, &format!("res_{}", snake_col(&sec.id)), &cols, &sec.rows)?;
    }
    // Bibliothèque de requêtes.
    for (cat, titre, desc, req) in BIBLIOTHEQUE {
        tx.execute(
            "INSERT INTO bibliotheque (categorie, titre, description, requete) VALUES (?1, ?2, ?3, ?4)",
            params![cat, titre, desc, req],
        )
        .map_err(|e| e.to_string())?;
    }
    let meta = [
        ("outil", format!("NavForensics {}", env!("CARGO_PKG_VERSION"))),
        ("fuseau", tz.to_string()),
        ("date_export_utc", chrono::Utc::now().to_rfc3339()),
        ("nb_artefacts", arts.len().to_string()),
        ("nb_lignes", n_lig.to_string()),
    ];
    for (k, v) in meta {
        tx.execute("INSERT INTO meta (cle, valeur) VALUES (?1, ?2)", params![k, v])
            .map_err(|e| e.to_string())?;
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(SqliteStats {
        artefacts: arts.len(),
        categories: n_cat,
        lignes: n_lig,
        bibliotheque: BIBLIOTHEQUE.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Category;

    fn sample() -> Vec<Artifact> {
        let mut h = Row::new();
        h.set("URL", Cell::text("https://www.exemple.fr/img/photo.jpg"));
        h.set("Titre", Cell::text("Photo"));
        h.set("Date", Cell::Time(1_700_000_000_000));
        Vec::from([Artifact {
            evidence: "E1".into(),
            path: "C:/copie/History".into(),
            sha256: "ab".into(),
            browser: "Chrome".into(),
            kind: "history".into(),
            categories: vec![Category::new("Historique", &["Date", "URL", "Titre"], vec![h])],
            notes: vec![],
        }])
    }

    #[test]
    fn export_relations_et_bibliotheque() {
        let dir = std::env::temp_dir().join(format!("nf_sqlite_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("export.sqlite");
        let st = export_sqlite(&sample(), &p, "Europe/Paris", &BTreeSet::new(), &[], &[]).unwrap();
        assert_eq!((st.artefacts, st.categories, st.lignes), (1, 1, 1));
        let c = Connection::open(&p).unwrap();
        let jointure: i64 = c
            .query_row(
                "SELECT COUNT(*) FROM lignes l JOIN categories c ON c.id = l.categorie_id JOIN artefacts a ON a.id = c.artefact_id",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(jointure, 1);
        let med: i64 = c.query_row("SELECT COUNT(*) FROM medias_consultes", [], |r| r.get(0)).unwrap();
        assert_eq!(med, 1);
        for (_, _, _, req) in BIBLIOTHEQUE {
            c.prepare(req).unwrap_or_else(|e| panic!("requête invalide {req} : {e}"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn noms_de_colonnes() {
        assert_eq!(snake_col("Dernière utilisation"), "derniere_utilisation");
        assert_eq!(snake_col("Taille (o)"), "taille_o");
    }

    #[test]
    fn toutes_les_requetes_de_la_bibliotheque_s_executent() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("b.sqlite");
        export_sqlite(&sample(), &p, "UTC", &BTreeSet::new(), &[], &[]).unwrap();
        let c = Connection::open(&p).unwrap();
        for (cat, titre, _, req) in BIBLIOTHEQUE {
            let mut st = c.prepare(req).unwrap_or_else(|e| panic!("{cat} / {titre} : {e}"));
            let n = st.column_count();
            let mut rows = st.query([]).unwrap();
            while let Some(r) = rows.next().unwrap_or_else(|e| panic!("{cat} / {titre} : {e}")) {
                let _ = (0..n).map(|i| r.get_ref(i).unwrap()).count();
            }
        }
    }
}
