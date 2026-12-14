# Extractions téléphone (Cellebrite UFED, UFDR, GrayKey) — design

**Pourquoi** : analyser les navigateurs d'un téléphone à partir des extractions reçues des
services (100 Go et plus), sans tout décompresser.

**Approche retenue** : l'archive est lue comme un système de fichiers en lecture seule
(`VolumeFs`) ; une extraction « téléphone » unique connaît les emplacements Android et iOS.
Rejetées : décompresser tout (espace, temps) ; ne sortir que des noms connus (profils et
sous-dossiers perdus).

**Formats** (vérifiés sur des exemplaires réels, archives non compressées) :
- UFED Full File System `.zip` : racine du téléphone sous `Dump/`.
- GrayKey `-fs-full.zip` : racine sous `/` (`/private/var/mobile/...`).
- UFDR `.ufdr` : fichiers rangés par type (`files/Database/...`) ; correspondance chemin
  d'origine → entrée dans `report.xml` (plusieurs Go, lu en flux : `<file path=...>` puis
  l'item `Local Path`).

**Android** : Chrome, Edge, Samsung Internet, Opera, Firefox, Mi Browser, sous `data/data` et
tous les `data/user/<n>` (dont 95/150 : Dossier sécurisé Samsung). Branché aussi sur les images
ext4 existantes.

**iOS** : Safari (History.db, BrowserState.db, Bookmarks.db), Chrome/Firefox/Edge iOS dans
`Containers/Data/Application/*`.

**Hors champ** : trousseau et passwords.txt GrayKey, messageries mobiles.

**Tests** : archives zip synthétiques de chaque format ; vérification sur les trois exemplaires.
