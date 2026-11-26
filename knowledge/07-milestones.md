# 07. Milestones

Ordre strict. Chaque milestone se termine par une courte démo, une mise à jour de `bench/RESULTS.md` et un `docs/milestones/Mx.md` (voir la note pour l'agent de code dans le README).

| # | Milestone | Livrable | Condition de passage |
| --- | --- | --- | --- |
| M0 | Spike viewer et décodage | App Tauri qui ouvre un MP4 4K et le lit dans une surface wgpu, avec l'UI web autour, sur Mac et Windows, puis test sur le Linux prêté | Budgets de lecture et de lancement tenus sur Mac et Windows. Sinon, tester l'option B, puis C (voir 01) avant d'aller plus loin |
| M1 | Core | Crate `core` : modèle, commandes, transactions, undo, preview, sauvegarde, journal, `schema/commands.json`, types TS générés | Tests unitaires, `proptest` et test de déterminisme verts |
| M2 | Lecture | Multi-pistes, compositing, audio, synchro A/V, proxys, cache, cas difficiles (VFR, rotation, HDR) | Budgets de 01 et critères de 03, y compris sur le Linux prêté |
| M3 | Montage | Système de panneaux (registre, layout dockable et redimensionnable, layouts nommés), Timeline, panneau Médias, Inspector, Historique, marqueurs, raccourcis, FR/EN | Critères de 04 |
| M4 | Export | Préréglages et personnalisation complète | Critères de 05 |
| M5 | IA locale | Transcription, suppression des silences et hésitations avec preview | Critères de 06, briques 1 et 2 |
| M6 | Agent | Palette de commandes, agent BYOK et serveur MCP local (mêmes outils, même preview) | Critères de 06, brique 3 |
| M7 | Démo POC et testeurs | Vidéo de démo enregistrée, builds installables pour des testeurs, mises à jour automatiques | Scénario ci-dessous sans accroc, sur les 3 OS |

## Démo de fin de POC

Le POC est terminé quand ce scénario se déroule sans accroc, chronomètre et RAM affichés :

1. Lancer l'app.
2. Importer une interview 4K de 5 min et une musique.
3. Placer les deux sur la timeline.
4. « Supprimer les silences » : preview, ajustement d'un paramètre, application.
5. Palette : « mets la musique à −20 dB et ajoute un zoom lent de 100 à 110 % sur le dernier clip ».
6. Annuler puis refaire, pour montrer que l'IA produit des commandes normales.
7. Exporter avec le préréglage Shorts, puis ouvrir la section Avancé et changer le bitrate et les fps.
8. Lire le fichier exporté.
9. Basculer l'interface en anglais et refaire l'étape 5 en anglais.

## Distribution aux testeurs (M7)

- macOS : app signée et notarisée, ce qui demande un compte Apple Developer payant. Sans ça, Gatekeeper bloque l'ouverture chez les testeurs.
- Windows : sans certificat de signature, SmartScreen affiche un avertissement. Acceptable pour quelques testeurs prévenus, pas pour une vente.
- Linux : AppImage.
- Builds produits par une CI (GitHub Actions) sur les 3 OS, pas depuis la machine de dev.

## Mises à jour (M7)

Objectif : un testeur n'a jamais à retélécharger l'app à la main.

- **Mécanisme** : plugin officiel `tauri-plugin-updater`. La CI publie, à chaque release, les installeurs et un manifeste `latest.json` (version, notes, URL et signature par OS) sur GitHub Releases, qui sert d'endpoint au POC.
- **Signature** : chaque paquet de mise à jour est signé avec la clé de l'updater Tauri, différente des certificats de signature de code. La clé privée vit uniquement dans les secrets de la CI, la clé publique dans la config de l'app. Une mise à jour dont la signature est invalide est refusée.
- **Vérification au lancement** : en arrière-plan, quelques secondes après l'ouverture, sans jamais ralentir le démarrage (budget de lancement de `01` inchangé). Puis une fois toutes les 24 h si l'app reste ouverte. Sans réseau ou si l'endpoint ne répond pas : échec silencieux, une ligne dans les logs.
- **Alerte** : une notification discrète dans l'app (pas de dialog bloquant) avec la version, les notes de version et trois choix : « Installer et redémarrer », « Plus tard », « Ignorer cette version ». Les textes passent par i18n.
- **Jamais de perte de travail** : on ne redémarre jamais sans action de l'utilisateur. Avant le redémarrage, le projet est sauvegardé, et l'installation est refusée pendant un export en cours.
- **Téléchargement** en arrière-plan avec progression. L'installation se fait au redémarrage.
- **Réglages** : vérification automatique activable ou non (activée par défaut), bouton « Rechercher les mises à jour » dans le menu et la palette. Le choix « Ignorer cette version » est mémorisé.
- **Vie privée** : la requête ne contient que la version, l'OS et l'architecture, comme le fait l'URL de l'updater. Aucun identifiant ni télémétrie (voir `01`).
- **Canaux** : `stable` seulement au POC. Le champ de canal est prévu dans les réglages pour ajouter `beta` plus tard sans migration.
- **Limites par OS** : sur macOS, l'updater fonctionne sans compte Apple Developer, car il vérifie sa propre signature. Sans compte, la première installation reste bloquée par Gatekeeper (contournement manuel dans Réglages système), et l'app n'est signée qu'en ad hoc : macOS risque de redemander les autorisations (dossiers, trousseau) après chaque mise à jour. C'est acceptable pour des testeurs, pas pour la vente. Sur Windows, l'installeur NSIS se met à jour sans droits admin. Sur Linux, seule l'AppImage se met à jour, les paquets `.deb` passent par le gestionnaire du système.

Critères : une build N installée détecte la build N+1 publiée par la CI, l'alerte s'affiche, l'installation et le redémarrage rouvrent le projet en cours, sur les 3 OS. Une mise à jour à signature falsifiée est refusée (test automatisé). Lancer hors ligne ne produit ni erreur visible ni lenteur.

## Après le POC

**Refresh du 2026-11-24 (décision de l'utilisateur), prioritaire sur tout ce qui suit** : la 0.3 devient un refresh vers
une v1 minimale et solide (`docs/socle/user-stories.md`, plan dans `docs/milestones/0.3.md`). Ce qui sort de la v1
est supprimé du code (tag `avant-refresh`) : sous-titres, déclinaison verticale, effets et couleur, masques, mouvement
avancé, formes, imbrication, Trackine, plugins, rendu en arrière-plan. Le système de plugins, le motion design avancé
et la 3D listés ci-dessous reviennent après la v1, sous forme de modules, dans des versions moins fréquentes.

Versions publiées (décision du 2026-11-20) : la **0.2** se clôt sur la création et la gestion de compte (V8).
La **0.3** est réservée à l'amélioration continue (retours, corrections, audit UX/UI) et au système de plugins :
SDK, marketplace, composants et thèmes (points 8 et 9 ci-dessous, avancés), plus les skills de Bob, des plugins de
post-traitement maison et l'import de plugins existants (`14-plugins-et-marketplace.md`, 2026-11-23). La connexion avec
Google dans l'app passe en 0.4 (décision du 2026-11-24 ; en 0.2, connexion par e-mail seulement, Apple retiré sans date).
La traduction du site (français à la racine, anglais sous `/en`) et sa mise en ligne passent aussi en 0.3
(décision du 2026-11-20).

D'abord la V1 (milestones V0 à V10, `12-milestones-v1.md`), qui couvre le point 1 ci-dessous
(early access) et avance une partie de Motion 1 et 3D 1. Ensuite, dans cet ordre, sauf décision contraire :

1. Retours des testeurs, corrections, et lancement d'une prévente ou d'un early access.
2. Review et liens de partage, première brique de l'offre Studio (`09-studio-cloud.md`).
3. Motion 1 : texte, formes, compositions imbriquées, préréglages d'animation (`10`), puis composants et layout (`08`).
4. Motion 2 : éditeur de courbes, comportements, masques, effets, export alpha (`10`).
5. 3D 1 : import glTF, caméra et éclairage par défaut, mockups avec texture vidéo, calques 2,5D (`10`).
6. Versioning, projets dans le cloud, collaboration (`09`).
7. Motion 3 et 3D 2 : Lottie, réaction à l'audio, flou de mouvement, texte 3D extrudé (`10`).
8. Panneaux personnalisés, en deux étapes :
   - **Panneaux sans code** : l'utilisateur compose un panneau à partir de blocs (champs de propriétés, boutons qui lancent une commande ou une suite de commandes, marqueurs, notes). Le panneau est un fichier JSON partageable, rendu par le registre de panneaux de M3.
   - **Panneaux de plugins** : un plugin déclare ses panneaux dans un manifeste. Chaque panneau tourne dans une iframe isolée, parle à l'app par messages (requêtes publiques en lecture, `dispatch` en écriture, origine `Plugin`), avec des permissions déclarées et acceptées à l'installation.
9. SDK de plugins et marketplace (plugins, panneaux sans code, composants, préréglages d'animation et layouts partagés).

## Risques à surveiller

- **Viewer natif dans Tauri** (M0) : risque principal. Ne rien construire d'autre avant de l'avoir levé.
- **Zero-copy GPU** différent selon les OS : accepter la copie CPU pour le POC, optimiser ensuite.
- **Linux** : WebKitGTK et la variété des pilotes. Best effort, testé sur une machine prêtée.
- **Premier projet en Rust** : découper finement, tester tôt, faire relire chaque milestone. Si une partie bloque plus de quelques jours, la noter dans `docs/milestones` et simplifier plutôt que forcer.
- **Licences et brevets codecs** : sans impact sur le POC, bloquant avant toute vente (voir 01).
- **Périmètre** : toute fonctionnalité hors de ces briefs va dans `IDEAS.md`, pas dans le code.
