# Lot Intégrité — conception

Statut : **à valider**. Rien n'est codé.

## Pourquoi

L'enquêteur doit pouvoir écrire dans un PV, et défendre à l'audience :

1. l'image analysée est identique à celle qui a été acquise ;
2. ce que l'outil n'a pas pu lire est connu et listé ;
3. les opérations faites pendant l'analyse sont tracées.

Demande de l'utilisateur : préparer le « lot Intégrité » proposé à l'issue de l'audit du
20/12/2026. Les choix de réalisation ci-dessous sont des propositions de Claude.

## Constats dans le code (2.34.0)

- `ewf` lit les empreintes stockées, les secteurs en erreur et les métadonnées d'acquisition ;
  NavForensics n'en utilise rien. `EwfReader::verify()` n'offre ni progression ni annulation.
- **Les notes d'artefact ne sont affichées nulle part** : `Artifact.notes` (page illisible,
  journal WAL ignoré, table incomplète) est transmis à l'interface par `overview`, mais ni
  l'interface, ni les rapports, ni l'export SQLite ne s'en servent.
- Les erreurs de chargement n'apparaissent que dans une boîte de message (12 premières), puis
  sont perdues. Les segments AD1 absents ne passent que dans le texte de progression.
- Plafonds muets : IOC (100 000), récupération SQLite (200 000 lignes, et base de plus de 1 Gio
  non traitée), IndexedDB (5 000), trous d'identifiants (5 000).
- `firefox_passwords` abandonne les erreurs dès qu'un profil a réussi ; `chromium_passwords` et
  `report_extras` font de même.
- `purge_extractions` supprime tous les `%TEMP%\navforensics_*`, y compris ceux d'une autre
  fenêtre ouverte.
- La carte charge des tuiles OpenStreetMap, et le rapport HTML charge en plus Leaflet depuis unpkg.

## Objectifs

### 1. Vérification des images

- Chaque image a un état : **Non vérifiée**, **Conforme**, **Différente**, **Sans empreinte de
  référence**, **Échec de lecture** (avec la cause).
- Elle se lance par Analyse › « Vérifier les images », ou par une case « Vérifier l'empreinte
  après le chargement » dans « Ajouter une source ». Case décochée par défaut : relire toute
  l'image peut être long, et le terrain manque de temps.
- Elle tourne en tâche de fond, une image à la fois, avec pourcentage et annulation propre (sans
  toucher au drapeau global `cancel`). L'application reste utilisable.
- Calcul :

| Source | Empreintes calculées | Comparées à |
|---|---|---|
| E01 / L01 | MD5, SHA-1, SHA-256 du contenu | MD5 et SHA-1 stockés dans l'image |
| Brute (.dd, .raw, .001) | MD5, SHA-1, SHA-256 du fichier | rien |
| VHD / VHDX, AD1, archive téléphone | MD5, SHA-1, SHA-256 de chaque fichier (chaîne ou segments) | rien |

- « Conforme » exige que **toutes** les empreintes stockées concordent. Sans empreinte stockée,
  l'état est « Sans empreinte de référence », jamais « Conforme ».
- Pour un E01, les métadonnées d'acquisition (numéro de cas et de pièce, examinateur, logiciel,
  dates) et les secteurs en erreur sont lus dès l'ouverture, sans attendre la vérification.
- L'état, les empreintes et la date de vérification sont enregistrés dans le cas. À la
  réouverture, le résultat est présenté comme « vérifiée le … », pas comme une vérification du jour.

### 2. Limites rencontrées

- Une liste unique **« Limites rencontrées »** : Source | Élément | Limite. Elle réunit les notes
  d'artefact, les erreurs de chargement, les plafonds atteints, les segments absents, les secteurs
  en erreur et les profils non déchiffrés.
- Vue dans la colonne Résultats (groupe Technique), avec son nombre. Section **toujours présente**
  dans les rapports HTML et PDF, même en mode « éléments marqués uniquement » ; si elle est vide :
  « Aucune limite signalée par l'outil ». Table `limites` dans l'export SQLite.
- Tout plafond atteint produit une limite avec sa valeur. Les plafonds eux-mêmes ne changent pas.
- La vue des IOC et celle des mots de passe affichent un bandeau quand leur résultat est partiel.
- « Aucune donnée exploitable trouvée » reste une information, pas une limite : exclue de la liste.

### 3. Journal d'opérations

- Entrées : date UTC, version de l'application, opération, paramètres utiles, résultat.
- Opérations : ajout de source, vérification, recherche globale et par mots-clés, chargement d'une
  liste IOC (avec SHA-256 du fichier), déchiffrement, navigateur forcé, exports (chemin, SHA-256),
  ouverture et enregistrement du cas, « Tout effacer ».
- **Jamais de mot de passe** : ni celui saisi, ni ceux déchiffrés (seulement leur nombre).
- Chaque entrée contient le SHA-256 de la précédente. Le rapport imprime l'empreinte de la
  dernière entrée et le nombre d'entrées.
- Stockage : `<cas>.journal.jsonl`, à côté du `.nfcase`, en ajout seul. Avant le premier
  enregistrement du cas, le journal est en mémoire. Le `.nfcase` garde le nombre d'entrées et la
  dernière empreinte : à l'ouverture, un journal absent, raccourci ou modifié est signalé.
- Si l'écriture échoue (disque plein, clé retirée), l'opération continue, une alerte s'affiche et
  une limite est ajoutée.
- Vue « Journal » dans le menu Cas, et annexe du rapport (case cochée par défaut).

### 4. Corrections

- **Deux fenêtres** : chaque instance range ses extractions dans son dossier
  `navforensics_session_*`, avec un fichier verrouillé tant qu'elle tourne (`File::try_lock`,
  bibliothèque standard). La purge ne supprime que ses propres dossiers et ceux dont le verrou est
  libre. Les sous-dossiers gardent leurs noms `navforensics_e01_*` et `navforensics_src_*`, dont
  `user_of` (`engine/src/lib.rs`) dépend.
- **Carte** : aucun accès réseau sans accord. Dans l'application, les repères s'affichent sans fond,
  avec un bouton « Charger le fond de carte (envoie la zone affichée à OpenStreetMap) », valable
  pour la session. Dans le rapport HTML, la carte est décochée par défaut et son libellé indique
  qu'elle se charge en ligne. Le tableau des coordonnées reste toujours présent.
- **README** : principes forensiques mis à jour. Sa version et sa mention de SRUM étaient exactes
  (base repérée, mais pages de 4 Kio non décodées) : l'audit se trompait sur ces deux points.

## Ce que l'enquêteur verra

Valeurs d'illustration.

```
Rapport › Sources & empreintes
  Image            PC-Bureau.E01                    Scellé 3
  Intégrité        CONFORME — vérifiée le 20/12/2026 14:32 UTC
  MD5              stocké = calculé   9e10…
  SHA-1            stocké = calculé   2fd4…
  SHA-256          calculé            e3b0…
  Acquisition      logiciel, date, examinateur (lus dans l'image)
  Secteurs illisibles à l'acquisition : 8 (à partir du secteur 1 204 224)

Rapport › Limites rencontrées (2)
  Scellé 3 | alice / Firefox | Mot de passe maître requis : identifiants non déchiffrés
  Scellé 3 | Liste IOC       | Arrêt à 100 000 correspondances : résultat partiel
```

## Approches

**Vérification**
- A. Bloquante au chargement : simple et systématique, mais retarde chaque ouverture. Écartée.
- **B. Tâche de fond à la demande (proposée)** : souple ; en contrepartie, une image peut rester
  « Non vérifiée », ce que le rapport écrit clairement.
- C. Appeler `ewf::verify()` : moins de code, mais ni progression, ni annulation, ni SHA-256.
  Écartée. La boucle passe par `Image::read_at`, déjà présent dans `e01.rs`.

**Journal**
- A. Dans le `.nfcase` : un seul fichier, mais les opérations faites après le dernier
  enregistrement sont perdues. Écartée.
- **B. Fichier joint au cas, en ajout seul (proposée)** : résiste à un arrêt brutal ; deux fichiers
  à conserver ensemble.
- C. Dans `%LOCALAPPDATA%` : rien à gérer, mais des données d'enquête restent sur le poste, ce que
  l'outil évite aujourd'hui. Écartée.

**Deux fenêtres**
- A. Interdire la seconde (`tauri-plugin-single-instance`) : une dépendance de plus, et impossible
  de comparer deux cas. Écartée.
- **B. Un dossier verrouillé par instance (proposée).**

## Contraintes

- Lecture seule sur les sources. Aucune nouvelle dépendance : `md-5`, `sha1` et `sha2` sont là.
- Les `.nfcase` existants s'ouvrent toujours : nouveaux champs avec `#[serde(default)]`, `format`
  reste à 1.
- Le moteur reste indépendant de Tauri et testable par `cargo test -p navforensics-engine`.

## Ce que ce lot ne prouve pas

- Une image « Conforme » est identique à ce que l'outil d'acquisition a enregistré. Cela ne prouve
  pas que l'acquisition elle-même était correcte.
- Le chaînage révèle une retouche partielle du journal. Une personne capable de tout réécrire peut
  recalculer la chaîne : c'est l'empreinte finale, imprimée dans un rapport versé au dossier, qui
  fait référence. Le journal n'est ni signé ni horodaté par un tiers.

## Hors champ

- Signature électronique et horodatage qualifié.
- Saisie d'une empreinte attendue pour les images brutes ; contrôle fichier par fichier des AD1.
- Fond de carte hors ligne.
- Signature du MSI, intégration continue, images de référence : lot Validation.
- Les marquages ne sont pas journalisés : ils portent déjà leur date.

## Organisation

- `engine/src/verify.rs` : calcul et comparaison, avec fonctions de progression et d'annulation.
- `engine/src/journal.rs` : entrée, chaînage, ajout, relecture contrôlée.
- `engine/src/case.rs` : états de vérification et repère du journal.
- Plafonds : note ajoutée à l'artefact pour `carve.rs`, `indexeddb.rs`, `gaps.rs` ; `ioc.rs`
  renvoie aussi un indicateur de troncature.
- `report.rs`, `pdf.rs`, `sqlite_export.rs` : intégrité, limites, journal.
- `src-tauri/src/main.rs` : commandes, dossier de session ; `ViewData` gagne une note facultative.
- `App.tsx` : nouvelles vues dans `src/components/`, pour ne pas l'alourdir davantage.

## Livraison

| Version | Contenu |
|---|---|
| 2.35.0 | Corrections (deux fenêtres, carte, README) et « Limites rencontrées » |
| 2.36.0 | Vérification des images |
| 2.37.0 | Journal d'opérations |

Les limites passent en premier : la vérification et le journal s'en servent pour signaler leurs échecs.

## Tests

- **Vérification** : E01 synthétique conforme, un octet altéré, sans empreinte stockée, MD5 juste
  mais SHA-1 faux, annulation. Contrôle manuel sur un vrai E01, comparé à FTK Imager ou X-Ways.
- **Limites** : chaque plafond juste en dessous et atteint ; un profil Firefox déchiffré et un
  protégé, les deux étant visibles ; section présente en HTML, PDF et « marqués uniquement ».
- **Journal** : entrée modifiée, supprimée, fin tronquée, écriture impossible ; aucun mot de passe
  dans le fichier.
- **Deux fenêtres** : dossier verrouillé conservé, dossier abandonné supprimé.
- **Carte** : aucune requête réseau avant l'accord ; rapport par défaut sans chargement
  automatique depuis unpkg ou OpenStreetMap.
- **Cas** : un `.nfcase` de la 2.34.0 s'ouvre sans erreur.

## Laissé au réalisateur

- Taille des lectures et répartition entre fils d'exécution, à régler après mesure sur un vrai E01.
- Forme exacte des bandeaux, dans le style des `note` existants.

## À confirmer par l'utilisateur

1. Vérification **à la demande**, case décochée par défaut.
2. Carte **hors ligne par défaut**. `PRODUCT.md` laisse ce point « non décidé » ; l'accord
   y serait reporté.
3. Journal dans un **fichier séparé** à côté du cas.
