# Couverture de l'analyse approfondie — design court

**Pourquoi** : pouvoir écrire dans un PV ce qui n'a pas été examiné, et pourquoi.

**Quoi** : l'artefact « Analyse approfondie » (`engine/src/deepscan.rs`) gagne deux onglets, repris tels quels par le rapport :
- « Couverture de l'analyse » : Motif | Fichiers | Détail — lus en entier, ignorés > 32 Mio,
  zone système (noms et config Tor seulement), extension exclue (nom seul), parcours interrompu
  (annulation ou 20 millions d'entrées).
- « Fichiers non examinés (taille) » : Chemin | Taille, fichiers > 32 Mio.

**Approches** : compteurs dans `DeepScan` alimentés par le visiteur existant (retenue) ; ou
second parcours dédié (rejeté : double lecture du volume).

**Hors champ** : plafond de 20 000 entrées cache2 par profil (extraction navigateurs, autre chemin).

**Test** : petit dossier local avec un fichier de chaque cas, comptes vérifiés.
