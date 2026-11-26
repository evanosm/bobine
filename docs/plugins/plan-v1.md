# Plugins, thèmes et skills dans la v1 : plan

Date : 2026-11-25. Statut : **lots P1, P2, P3a et hôte natif du P4 faits (2026-11-26)**, P3b en cours, Trackine et P5 à faire (état détaillé en fin de fichier). Demande de l'utilisateur du même jour, qui revient
sur le refresh du 2026-11-24 (plugins et Trackine supprimés, récupérables par le tag `avant-refresh`). Brief de
référence : [knowledge/14](../../knowledge/14-plugins-et-marketplace.md) ; les écarts avec lui sont listés en fin de
fichier.

## 1. Décisions (2026-11-25, réponses de l'utilisateur)

| Sujet | Décision |
| --- | --- |
| Périmètre v1 | Système de plugins, thèmes et skills ; installer, activer, désactiver ; marketplace (Ctrl+K et menu Plugins) ; SDK public ; publication de plugins **gratuits** par des développeurs ; **Scaline** et **Trackine** installés par défaut. Vente et commission en v1.1. |
| Code des plugins tiers | **TypeScript en bac à sable** : logique dans un Worker isolé, interface dans une iframe, API typée générée depuis la Command API, permissions déclarées. Effets GPU en WGSL validé. |
| Paiement des développeurs | Décidé plus tard. Le modèle (prix, licence par compte, commission) est prévu dans les données dès la v1, sans paiement branché. Paddle ne semble pas reverser à des tiers : à vérifier avant la v1.1. |
| Scaline | Calcul **sur la machine** d'abord (ONNX : CoreML sous macOS, DirectML sous Windows, CPU ou CUDA sous Linux). Cloud en crédits plus tard. |
| Mises à jour | **Chaque plugin, même maison, a sa propre CI et ses propres versions** : il se met à jour sans mettre à jour Bobine. Rien d'un plugin n'est compilé dans l'app. |
| Licences (2026-11-26) | Plugins maison (Trackine, Scaline…) : **open source (MIT) et gratuits**, dépôts publics. Développeurs tiers : licence et modèle économique **au choix** (gratuit ou payant, commission de Bobine en v1.1). |

## 2. Ce que voit l'utilisateur

- **Trouver** : Ctrl+K (la palette) cherche aussi dans la marketplace (« plugin : agrandir », « thème sombre ») ;
  menu **Plugins** dans la barre du haut (comme Figma) : « Parcourir », « Mes plugins », puis un sous-menu par plugin
  actif avec ses actions.
- **Installer** : une fiche par plugin (ce qu'il fait, captures, auteur, version, taille, **permissions en clair** :
  « lit le projet », « modifie le projet », « lit les images des clips », « parle à api.exemple.com »). Un bouton
  Installer, une confirmation qui répète les permissions. Désinstaller et désactiver en un clic.
- **Utiliser** : un plugin ajoute des actions (palette, menus, clic droit sur un clip), un panneau dans la
  bibliothèque ou l'Inspector, des réglages. Tout ce qu'il change passe par la Command API : une entrée d'historique
  à son nom, annulable en un geste, comme Bob.
- **Philosophie** (règle pour TOUT plugin, maison ou tiers, vérifiée à la revue) :
  - simple dans 80 % des cas : un bouton et un réglage visible, le reste dans « Plus de réglages » ;
  - transparent : ce qui va changer se montre avant (proposition sur la timeline, comme Bob), chaque calcul dit où il
    tourne (machine ou cloud), combien de temps et ce qu'il garde en cache ;
  - personnalisable : les réglages déclarés dans le manifeste donnent un panneau généré, des préréglages
    enregistrables, et tout est demandable à Bob.
- **Mises à jour** : chaque plugin indépendamment, vérifiées au lancement ; une mise à jour qui demande une
  nouvelle permission la redemande.

## 3. Trois sortes d'extensions, un seul manifeste

`bobine.json` à la racine du paquet :

```json
{
  "id": "genez.scaline",
  "kind": "plugin",
  "name": { "fr": "Scaline", "en": "Scaline" },
  "version": "1.2.0",
  "api": "1",
  "engines": { "bobine": ">=0.4.0" },
  "permissions": ["project:read", "project:write", "media:frames", "native:worker"],
  "contributes": {
    "commands": [{ "id": "upscale", "title": { "fr": "Agrandir en 4K" } }],
    "panels": [{ "id": "scaline", "title": { "fr": "Scaline" }, "where": "library" }],
    "menus": { "clip": ["upscale"] },
    "settings": [{ "id": "model", "type": "choice", "default": "fast", "choices": ["fast", "quality"] }]
  },
  "main": "dist/main.js",
  "ui": "dist/panel.html",
  "native": { "darwin-arm64": "bin/scaline-worker", "windows-x64": "bin/scaline-worker.exe", "linux-x64": "bin/scaline-worker" }
}
```

| Sorte | Contenu | Exécute du code |
| --- | --- | --- |
| **Thème** | Valeurs des tokens de `ui/src/styles/tokens.css` (couleurs, rayons, ombres, polices OFL), clair et sombre, vérifiées (contraste AA, liste fermée de tokens). | Non |
| **Skill** | Instructions, exemples et préréglages pour Bob (façon de monter, rythme, titres), en Markdown et JSON ; agit par les propositions de Bob (Appliquer / Annuler). | Non |
| **Plugin** | Logique TypeScript, interface optionnelle, programme natif optionnel (plugins maison et, plus tard, tiers relus). | Oui, isolé |

## 4. Architecture

```
Bobine (app)                              Plugin (paquet à part, sa propre CI)
├─ Registre des extensions (Rust)         ├─ bobine.json (manifeste signé)
│   installe, vérifie la signature,       ├─ dist/main.js ──► Worker isolé (UI de Bobine)
│   active, met à jour, permissions       │     API : @bobine/plugin-sdk (postMessage)
├─ Hôte TypeScript (UI)                   ├─ dist/panel.html ──► iframe sans accès à Tauri
│   Worker + iframe par plugin,           └─ bin/<worker natif> ──► processus à part
│   pont d'API contrôlé par permission          protocole hôte versionné (stdio + mémoire partagée)
├─ Hôte natif (Rust)                             reçoit des images, renvoie images ou géométrie
│   lance le worker, lui sert les images,
│   reçoit les résultats, tue s'il bloque
└─ Command API (dispatch, Origin::Plugin)
```

- **Isolation** :
  - le Worker n'a ni Tauri, ni DOM, ni réseau : il ne parle qu'au pont, qui vérifie chaque appel contre les
    permissions ;
  - l'iframe d'interface est en `sandbox` sans `allow-same-origin` et ne parle qu'à son Worker ;
  - le worker natif est un processus à part : un plantage ne ferme pas Bobine (même principe que le test des
    encodeurs en 0.3.2). Il ne lit aucun fichier du projet lui-même : l'app décode et lui envoie les images, il
    n'embarque donc pas FFmpeg ;
  - en v1, les workers natifs sont réservés aux plugins maison signés par Genez.
- **Command API** : le pont expose `query` (lecture du projet, comme les requêtes de Bob), `propose` (proposition à
  valider sur la timeline) et `dispatch` (permission `project:write`, toujours annulable). `Origin::Plugin { id }`
  revient dans le modèle (retiré au refresh) : l'historique affiche le nom du plugin.
- **Calcul long** : tâche de fond de l'app (annulation, progression, notification de fin), cache par empreinte du
  média et réglages, jamais en lecture temps réel.
- **Signature** : chaque paquet publié est signé par la marketplace (Ed25519, même mécanisme que le jeton de droits,
  `crates/account`) ; l'app refuse un paquet non signé, sauf en « mode développeur » (dossier local, bandeau visible).
- **Versions** : `api` (version de l'API de plugin, semver) et `engines.bobine` ; un plugin trop récent pour l'app
  reste installé mais désactivé, avec « Mettre Bobine à jour ».

## 5. SDK et publication (développeurs)

- **`@bobine/plugin-sdk`** (npm) : types générés depuis `schema/commands.json` et les requêtes (comme
  `ui/src/bindings.ts`), fonctions `bobine.query`, `bobine.propose`, `bobine.dispatch`, `bobine.ui.*` (panneau,
  notification, palette), `bobine.settings`, `bobine.media.frames` (si permis), événements (sélection, tête de
  lecture, projet changé). Composants d'interface aux couleurs de la DA (le thème de l'app passe dans l'iframe).
- **`create-bobine-plugin`** : modèle de projet (plugin, thème ou skill), avec un modèle de CI GitHub Actions qui
  teste, empaquette et publie.
- **`bobine-plugin` (CLI)** : `dev` (Bobine charge le dossier en mode développeur, rechargement à chaud), `check`
  (manifeste, permissions, règles de la philosophie vérifiables : réglage par défaut, textes fr et en, pas de chaîne
  en dur), `pack`, `publish` (vers la marketplace, avec le jeton du compte développeur).
- **Documentation** : site `genez.app/bobine/dev` (guide, référence générée, exemples), dépôt d'exemples public.
- **Revue** : tout plugin publié passe une revue automatique (`check`, analyse statique, taille) ; les plugins avec
  worker natif passent en plus une revue humaine (après la v1 pour les tiers).

## 6. Marketplace (genez-suite-web : API et Supabase)

- Tables : `plugins` (id, auteur, sorte, état), `plugin_versions` (version, manifeste, empreinte, signature,
  taille par plateforme, notes), `plugin_installs` (compte, plugin, version : seulement pour les comptes connectés,
  avec accord), `developers` (compte développeur, nom public). Prix et commission prévus dans les colonnes, inactifs
  en v1.
- Fichiers des paquets : stockage de Supabase ou releases GitHub d'un dépôt public par plugin maison (comme
  `bobine-releases`). Pas de nouveau service (mémoire « pas d'outil en plus »).
- API : catalogue (recherche, sorte, tri), fiche, téléchargement signé, publication (compte développeur), mises à
  jour (liste des versions installées → dernières compatibles).
- Catalogue lisible **sans compte** ; installer des plugins gratuits sans compte aussi (règle US-2.1 : le montage ne
  demande pas de compte). Publier demande un compte développeur.

## 7. Plugins maison de la v1

Chacun dans **son propre dépôt** (`evanosm/bobine-scaline`, `evanosm/bobine-trackine`), avec sa CI : tests, workers
natifs pour macOS (arm64 et x64), Windows x64, Linux x64, signature, publication sur la marketplace au tag
`v<version>`. Installés par défaut au premier lancement (téléchargés, pas dans l'installeur de Bobine), désactivables.

**Scaline** (agrandissement, images intermédiaires) :
- Agrandir un clip en 4K (Real-ESRGAN / SRVGGNet compact pour la vitesse) ; ralenti fluide ou passage à 60 im./s
  (RIFE). Licences des poids à vérifier avant d'embarquer (brief 14).
- Worker natif en Rust avec `ort` (CoreML, DirectML, CUDA, CPU) ; modèles téléchargés au premier usage, taille
  annoncée.
- L'app décode, envoie les images au worker, encode le résultat en intermédiaire (ProRes sous macOS, autre codec
  LGPL ailleurs) ; le clip pointe ensuite vers ce rendu (annulable), l'original reste dans le projet.
- Réglage visible : « Rapide / Qualité » ; durée estimée avant de lancer ; tâche de fond notifiée.

**Trackine** (suivi et stabilisation 2D) :
- Moteur repris du tag `avant-refresh` (`crates/tracking`, ~5 000 lignes, pur : images en gris → géométrie), dans
  le worker natif.
- v1 : suivre un point ou une zone et y accrocher un texte ou une image (keyframes de position, échelle, rotation
  posés par la Command API, visibles et modifiables) ; stabiliser un plan (keyframes de transformation du clip).
- Hors v1 : coins (`corners.rs`), caméra 3D, parentage : supprimés au refresh, ils ne reviennent pas avec Trackine.

## 8. Lots

| Lot | Contenu | Dépend de |
| --- | --- | --- |
| P1 | Manifeste, registre Rust (installer depuis un dossier ou un zip, signature, activer, désinstaller), **thèmes** et **skills**, `Origin::Plugin`, menu Plugins et « Mes plugins ». | — |
| P2 | Hôte TypeScript (Worker + iframe + pont à permissions), contributions (commandes, panneaux, menus, réglages), mode développeur, `@bobine/plugin-sdk` v1 et CLI `dev` / `check` / `pack`. | P1 |
| P3 | Marketplace : tables et API dans genez-suite-web, catalogue dans Ctrl+K et « Parcourir », fiches, installation, mises à jour indépendantes, publication de plugins gratuits, documentation du SDK. | P1, P2 |
| P4 | Hôte natif (protocole versionné, images, résultats, arrêt si blocage), puis **Trackine** dans son dépôt et sa CI. | P2 |
| P5 | **Scaline** dans son dépôt et sa CI (ONNX, modèles à la demande, rendu intermédiaire). | P4 |
| v1.1 | Plugins payants : paiement des développeurs (Stripe Connect ou Paddle avec reversement, à décider), commission, remboursements ; revue humaine des workers natifs de tiers ; Scaline dans le cloud en crédits. | P3 |

Chaque lot : tests, `just lint` et `just test` verts, doc à jour (ce fichier, `ETAT.md`, README des crates), vu à
l'écran sous macOS au moins.

## 9. Écarts avec le brief 14

- Code des plugins tiers en **TypeScript** (Worker + iframe) au lieu de WebAssembly (Extism) : décision du
  2026-11-25. WebAssembly reste possible plus tard pour le calcul.
- Plugins maison **hors de l'app**, dans leurs propres dépôts et CI (décision du 2026-11-25), au lieu d'être
  compilés dans Bobine.
- Figine et l'import VST3, CLAP, OpenFX, ISF ne sont pas dans la v1.

## 10. Questions ouvertes

1. Paiement des développeurs et taux de commission (v1.1).
2. Codec intermédiaire de Scaline sous Windows et Linux (pas de ProRes dans FFmpeg LGPL sous Windows ? à vérifier ;
   sinon FFV1 ou un MJPEG de haute qualité).
3. Nom et marque des plugins tiers : le nommage en « -ine » (marque Genez) est réservé aux plugins maison ?
4. Où vit le SDK (dépôt public `bobine-plugin-sdk` ?) et sous quelle licence (MIT conseillée pour les types et la
   CLI).

## 11. État

**Lot P1 fait (2026-11-25)**, vu à l'écran sous macOS (captures des trois thèmes et du dialogue) :
- Crate `crates/extensions` : manifeste validé (liste fermée de permissions, chemins sûrs, contributions), paquet depuis un
  dossier ou un zip `.bobine-ext` (plafonds, empreinte SHA-256, signature Ed25519 `bobine.sig`), registre sur disque
  (`<données>/extensions`, écriture atomique, un thème actif, 5 skills au plus, mises à jour qui gardent l'état activé,
  permissions nouvelles détectées), thèmes (`--color-*`, `--gray-hue`, `--gray-chroma`, `--radius-*`, valeurs sans
  injection CSS), skills (Markdown, 16 Ko). Une extension trop récente (`engines.bobine`, `api`) reste installée mais
  n'est pas chargée.
- App (`crates/app/src/extensions.rs`) : lister, examiner, installer, activer, désinstaller, thème actif, événement
  `ExtensionsChanged`. Politique : un PLUGIN ne s'installe que signé par la marketplace ou en mode développeur ; un thème
  ou un skill s'installe aussi non signé (signalé « non vérifié »). `MARKETPLACE_KEYS` est vide tant que la marketplace ne
  signe rien (P3).
- UI : menu Plugins (avant Fenêtre, comme Figma) et actions de la palette (Mes extensions, Installer depuis un fichier,
  Charger un dossier en développement) ; dialogue « Mes extensions » (interrupteur, désinstaller, permissions en clair) ;
  confirmation d'installation (auteur, taille, permissions, mise à jour et accès ajoutés) ; thème appliqué sur `<html>` et
  retiré si le contraste texte / fond passe sous 4,5:1.
- Bob : les skills actifs sont ajoutés à son prompt après ses règles (`skills_section`), jamais à leur place.
- Thèmes maison dans `extensions/themes/` : Rose, Sauge, Minuit, en clair et en sombre, générés par `generate.py`
  (contrastes AA vérifiés), validés par un test du crate ; `just pack-extensions` fabrique les `.bobine-ext`.
- Pas encore : `Origin::Plugin` (arrive avec le code des plugins, P2) ; double-clic sur un `.bobine-ext` (association de
  fichier) ; skills maison ; captures Windows et Linux.

**Lot P2, première partie faite (2026-11-25)** : un plugin exécute du code, isolé, vu dans la vraie app sous macOS.
- Bac à sable : la logique tourne dans une iframe cachée `sandbox="allow-scripts"` (origine opaque), servie par le
  protocole `bobine-ext` (`crates/app/src/extension_protocol.rs`) avec une CSP par plugin. Écart avec le plan : pas de
  Worker (comportement incertain dans WKWebView pour une origine opaque) ; comme chez Figma, la logique partage le thread
  de l'interface, le calcul lourd ira aux workers natifs (P4). Sonde de sécurité passée : réseau, IPC de Tauri, DOM de
  l'app, stockage et fichiers d'un autre plugin bloqués ; ses propres fichiers lisibles.
- Protocole 1 (`ui/src/extensions/protocol.ts`, testé) : `project.get`, `selection.get` (lecture), `project.dispatch`,
  `project.propose` (écriture, annulable, libellé « <plugin> : … »), `ui.notify`, `settings.get` ; événements `command`
  et `project`. Permission vérifiée à chaque appel, 40 appels par seconde au plus, import de fichiers interdit.
- `Origin::Plugin` dans le cœur (icône pièce de puzzle dans l'historique ; jamais écrit dans un fichier projet).
- Commandes déclarées → actions `plugin.<id>.<commande>` : palette et menu Plugins.
- Plugin d'exemple `extensions/plugins/genez.repere` (pose un repère à la tête de lecture, couleur réglable) : essai de
  bout en bout réussi (`transaction appliquée label="Repère : Poser un repère" origin=Plugin`).
- Réglages déclarés générés dans « Mes extensions » (698bd93), plugin prévenu à chaque changement (`settings`).

**Lot P2 fait (2026-11-26)** :
- Panneaux de plugin : chaque panneau déclaré d'un plugin activé qui a une page `ui` devient un onglet de la bibliothèque
  (`plugin:<id>:<panneau>`, icône pièce de puzzle), sa page dans une iframe visible, même isolation et même pont que la
  logique ; les couleurs du thème lui sont envoyées (`theme`, `theme.get`). Vu à l'écran (panneau « Repères » de
  l'exemple, liste mise à jour après la commande). Un panneau prévu pour l'Inspector s'affiche dans la bibliothèque
  pour l'instant ; un onglet de plugin n'est pas gardé d'une session à l'autre.
- Menus contextuels : commandes de `contributes.menus.timeline` dans le clic droit de la timeline, `clip` en plus quand
  on clique sur un clip (testé ; pas vu à l'écran, un clic droit ne se simule pas).
- Correctif : `.gitignore` ignorait tous les dossiers `dist/` (le code de l'exemple n'était pas commité) ; seulement
  `/dist/` désormais.
- Passent au lot P3, avec la publication (leur propre dépôt et CI) : le paquet `@bobine/plugin-sdk` (client typé du
  protocole, types générés depuis `schema/commands.json`) et la CLI (`create`, `dev`, `check`, `pack`, `publish`).

**Lot P3a fait (2026-11-26)** : la marketplace marche de bout en bout, sans compte.
- Serveur (genez-suite-web, commits 5ac5cad et d5cd282, déployé sur genez.app) : tables `extension_listings` et
  `extension_versions` (migration additive, RLS sans politique : seule l'API lit et écrit), bucket privé `extensions`
  (50 Mo par paquet), routes `GET /api/v1/extensions` (recherche, sorte), `GET /api/v1/extensions/:id`,
  `GET /api/v1/extensions/:id/versions/:version/package` (compte les téléchargements), `POST /api/v1/extensions/updates`.
  Script `scripts/publish-extension.mjs` (signe avec la clé privée locale, refuse de republier une version).
- Clé de signature Ed25519 générée le 2026-11-26 : privée dans `~/.genez/extensions-signing/` et en secret du Worker
  (`EXTENSIONS_SIGNING_KEY`), publique compilée dans Bobine (`extensions::MARKETPLACE_KEYS`).
- Publiées : `genez.rose`, `genez.sauge`, `genez.minuit`, `genez.repere`, toutes en 1.0.0.
- App : onglet « Parcourir » de « Mes extensions » (recherche, sorte, permissions en clair, Installer ou Mettre à jour),
  action « Parcourir les extensions… » (palette, menu Plugins), mises à jour proposées dans « Installées ». Un paquet de
  la marketplace est vérifié deux fois (après téléchargement, puis avant installation) : signature, id, version.
- Essai réel : `extension installée id=genez.rose version=1.0.0 kind=Theme source=Marketplace`, thème appliqué
  (capture). Écarts côté serveur : versions avec métadonnées de build (`1.0.0+x`) refusées par la marketplace ; 50 Mo
  au plus par paquet (256 Mo côté app).

**Lot P4, hôte natif fait (2026-11-26)**, vu dans la vraie app sous macOS (plugin d'exemple, journal et capture) :
- Protocole 1 (`crates/extensions/src/native.rs`, pur) : lignes JSON sur stdin / stdout, requête `{id, method, params}`,
  réponse `{id, result}` ou `{id, error: {code, message}}`, progression `{progress: {id, value}}` ; ligne plafonnée à 8 Mo
  (au-delà le worker est tué) ; ligne hors protocole ignorée et journalisée ; code d'erreur d'un worker nettoyé
  (`snake_case`, 40 caractères, message 500). Plateformes par `cfg` (`current_platform`).
- Processus (`crates/extensions/src/worker.rs`) : `<programme> --bobine-worker 1`, environnement VIDÉ sauf
  `BOBINE_WORK_DIR` (et `SystemRoot` sous Windows), dossier courant = dossier de travail, `+x` remis sous Unix (un zip le
  perd), stderr au journal (4 Ko par ligne, 50 lignes/s). Délai, arrêt demandé, plantage, ligne trop longue : worker tué,
  erreur `timeout`, `stopped`, `worker_crashed`. Test d'intégration `tests/native_worker.rs` (9 cas) : le binaire du test
  est lui-même le worker, sans réseau.
- App (`crates/app/src/native_worker.rs`) : commande `extension_native_call(id, method, params, timeout_s)` (params et
  réponse en texte JSON, 1 Mo, délai 60 s par défaut, 10 min au plus) et événement `ExtensionNativeProgress { extension,
  call, value }` (10 par seconde au plus). Conditions revérifiées à chaque appel : plugin activé et compatible, permission
  `native:worker` ACCORDÉE, programme pour la plateforme (`no_worker` sinon), paquet signé par la marketplace (signature
  relue sur le disque à chaque lancement du processus) ou source dev. Un worker par plugin, lancé au premier appel, un appel
  à la fois (`busy`), arrêté après 60 s sans appel, avant une mise à jour, une désactivation ou une désinstallation, et à
  la fermeture (`RunEvent::Exit`). Dossier de travail `<données>/extensions/.work/<id>/`, vidé au premier usage de la
  session et à l'arrêt. Un worker qui plante est relancé au prochain appel.
- Images (`crates/app/src/plugin_frames.rs`) : commande `extension_media_frames(id, request)` (permission `media:frames`
  accordée) ; `request = { media | clip, from, to (secondes : temps du média, ou depuis le début du clip), width, height,
  format: "gray" | "rgba", fps }`. Un décodeur `editor-media` (ouverture sûre, matériel avec repli), un seek, puis image
  par image (`into_cpu`, rotation appliquée) ; taille gardant les proportions dans la boîte demandée, 1920 au plus, jamais
  agrandie ; 8 im./s par défaut, 30 au plus ; lot refusé AVANT décodage au-delà de 512 Mo ou 20 000 images
  (`too_many_frames`). Écrit `frames-<n>.raw` et `frames-<n>.json` (count, width, height, format, fps, bytes_per_frame,
  timestamps) ; deux lots gardés. Une erreur rendue au plugin ne cite aucun chemin (`decode_failed`).
- Pont : méthodes `native.call` (`native_worker`) et `media.frames` (`media_frames`) dans `METHODS`, paramètres vérifiés
  (`checkNativeCall`, `checkFrames`), code d'erreur de l'app transmis au plugin ; un calcul en cours s'affiche dans la
  barre du haut comme la file d'export (nom du plugin, pourcentage).
- Exemple `extensions/plugins/genez.native-demo` : worker Rust à part (`ping`, `luma` = luminosité moyenne des images),
  compilé par `just native-demo` (`bin/` hors git) ; commande « Mesurer la luminosité du clip choisi » (clip sélectionné,
  sinon celui sous la tête de lecture). Essai réel : 24 images 320×180 écrites, `worker natif lancé`, `appel natif terminé
  method=luma ms=5`, notification « Démo native : luminosité moyenne 50 % sur 24 images » ; arrêt après 60 s vu au journal
  (`worker natif inactif depuis 60 s`, dossier vidé).
- Pas vu à l'écran : la barre de progression (appel de quelques ms sur 3 s de vidéo), l'arrêt à la fermeture de l'app (un
  Cmd+Q ne se simule pas ; le worker d'exemple s'arrête aussi quand stdin se ferme). Windows et Linux non essayés.
- Écarts avec le §12 : pas de mémoire partagée (fichiers bruts dans le dossier de travail, assez pour Trackine) ; un appel
  à la fois par plugin ; `media.encode` (sortie d'images de Scaline) pas encore fait.

**Sélecteur de thème (2026-11-26)**, demande de l'utilisateur (« un meilleur sélecteur de thème, dans les réglages et
Ctrl+K ») :
- Réglages > Général > Thème (`components/settings/ThemePicker.tsx`) : le mode (Sombre, Clair, Système) et la palette
  ensemble. Une vignette par palette (Bobine, puis chaque thème installé et compatible) peinte avec ses vraies couleurs dans
  le mode résolu (`extensions/themePalette.ts::swatchOf` : tokens de `tokens.css`, tokens du thème par-dessus, `var(--…)`
  résolues), groupe radio au clavier, appliqué tout de suite (tokens déjà lus) et confirmé « Appliqué ». Les thèmes de la
  marketplace pas encore installés suivent en vignettes « Installer » (dialogue d'installation existant) ; « Trouver des
  thèmes… » ouvre Parcourir filtré sur les thèmes (`openExtensions("browse", "theme")`).
- Ctrl+K (`extensions/themeActions.ts`) : « Thème : Bobine », « Thème : <nom> » par thème installé et compatible (coche
  sur l'actif), « Trouver des thèmes… », plus les modes (`file.theme*`, renommés « Mode sombre / clair / du système »).
  Pas dans le menu natif : thème et langue vivent dans Réglages (décision R-2, testée par `nativeMenu.test.ts`).
- Rust : `Registry::theme` et la commande `extension_theme(id)` lisent les tokens d'un thème sans l'activer ; l'activation
  était déjà exclusive (`enforce_exclusive`), désormais testée avec un skill à côté.
- Vu dans la vraie app sous macOS (captures, Rose et Sauge installés en `dev`, Minuit proposé à l'installation) : vignettes
  en sombre et en clair, palette Ctrl+K filtrée sur « thème » (nouvelle directive `VITE_CAPTURE_OPEN=palette:<recherche>`).
  Un changement de thème fait à la main pendant l'essai a bien laissé un seul thème activé. Pas vu : le dialogue
  d'installation ouvert depuis Réglages (au-dessus de la fenêtre Réglages), le clavier du groupe radio.

**Sélecteur de skills dans Bob (2026-11-26, demande de l'utilisateur)** : un skill installé et activé ne part plus chez
Bob d'office ; on le coche dans la conversation (bouton « Style : aucun » / nom du skill / « 2 styles » près du champ,
`SkillPicker.tsx`, menu à interrupteurs, 5 au plus, entrée « Trouver des skills… » vers Parcourir filtré sur les skills).
Le choix est gardé dans `AiSettings.skills` (`ai_settings.json`), envoyé à chaque demande (`AgentAsk.skills`) et refiltré
par `Registry::active_skills(version, chosen)` : installé, activé, compatible, 5 au plus, id inconnu ignoré. Défaut :
aucun skill (Bob monte à sa façon tant qu'on n'a pas choisi). Le message de l'utilisateur porte « Style : … » sous la
bulle. Un skill désinstallé ou désactivé sort du choix sans erreur (nettoyé au prochain enregistrement).

## 12. Conception du lot P4 (programmes natifs), à valider en le codant

Pour Scaline et Trackine, qui calculent lourd. Hôte codé le 2026-11-26 (état et écarts au §11, « Lot P4 ») ; Trackine fait, sortie d'images (`media.encode`) faite côté app (§11, « Lot P5 »).
- Lancement : l'app lance `<dossier du plugin>/<native[plateforme]>` avec `--bobine-worker 1`, environnement réduit, dossier
  de travail `<données>/extensions/.work/<id>/` (vidé à l'arrêt). Paresseux (au premier appel), gardé vivant, arrêté
  après 60 s sans appel, quand le plugin est désactivé ou à la fermeture ; tué s'il dépasse le délai d'un appel.
- Protocole : lignes JSON sur stdin / stdout. Requête `{"id":1,"method":"track","params":{…}}`, réponse
  `{"id":1,"result":…}` ou `{"id":1,"error":{"code","message"}}`, progression `{"progress":{"id":1,"value":0.4}}`
  (barre de la tâche de fond). stderr va au journal de l'app.
- Côté plugin (iframe) : `native.call(method, params)` (permission `native:worker`) et `media.frames({ clip, from, to,
  width, height, format: "gray" | "rgba" })` (permission `media:frames`) : l'app décode (le worker n'embarque pas FFmpeg),
  écrit les images brutes dans le dossier de travail et renvoie leur chemin relatif, à passer au worker.
- Sécurité : un programme natif a les droits de l'utilisateur (pas de bac à sable système en v1). Il n'est donc accepté
  que signé par la marketplace ET publié par un compte admin (la marketplace refuse `native` aux autres comptes).
- Sortie d'images (Scaline) : le worker écrit des images brutes dans le dossier de travail ; une méthode de l'app
  (`media.encode`, permissions `media:frames` + `project:write`) les encode en intermédiaire et importe le fichier,
  car un plugin ne peut pas envoyer `ImportMedia` lui-même.
- Trackine : moteur repris du tag `avant-refresh` (`git show avant-refresh:crates/tracking/…`), dans le worker natif de
  son propre dépôt ; il renvoie de la géométrie, le plugin pose les keyframes par `project.propose`.

**Lot P3b (2026-11-26), côté serveur fait, CLI en cours** :
- `POST /api/v1/extensions/publish` (genez-suite-web 642108c, bc5cf23) : session Bobine obligatoire ; archive relue avec les
  mêmes refus que `Package::from_zip`, `bobine.sig` envoyé ignoré et re-signé par le serveur ; premier dépôt d'un id =
  propriétaire ; refus `reserved_namespace` (`genez.*`, `bobine.*` hors admin), `native_not_allowed` (programme natif hors
  admin), `not_owner`, `version_exists`, `invalid_manifest`, 50 Mo, 20 publications par 24 h. « Admin » = rôle admin AVEC
  second facteur et session de moins de 12 h. Retrait du catalogue : `POST /api/v1/admin/extensions/:id/status`.
- Incident : le premier déploiement du lot a cassé les téléchargements de paquets pendant environ 4 minutes (réponse 204
  d'une fonction SQL lue comme du JSON) ; corrigé, test ajouté, redéployé.
- SDK public : https://github.com/evanosm/bobine-plugin-sdk (MIT, CI verte) : client typé du protocole 1, types des
  commandes générés depuis `schema/commands.json`, CLI `create`, `check`, `pack`, `dev` ; `login` et `publish` en cours.
  Nom retenu le 2026-11-26 : `@bobine/plugin-sdk` ; pas encore sur npm (organisation npm `bobine` à créer par l'utilisateur). Exemple `examples/hello` vu dans la vraie app
  (panneau, thème) ; sa proposition de repères n'a rien proposé sur la séquence d'essai de 3 s.

**Trackine 1.0.0 (2026-11-26)** : https://github.com/evanosm/bobine-trackine (public, MIT, CI et release vertes ; paquet
des 4 plateformes, 1,58 Mo, joint à la release v1.0.0). Moteur du tag `avant-refresh` dans un worker natif ; deux commandes :
« Stabiliser le plan » (correction de position, rotation, échelle, recadrage réglable) et « Accrocher le texte à ce qu'il
recouvre » (le texte posé sur le sujet le suit). Une seule proposition par commande (`ClearAnimation` puis `PasteKeyframes`) :
elle remplace l'animation de transformation existante du clip. Vu dans la vraie app sous macOS (propositions affichées ;
« Appliquer » non cliqué) ; Windows, Linux et macOS Intel compilés et testés en CI seulement. Pas encore publié sur la
marketplace (publication natif = compte admin) :
`gh release download v1.0.0 --repo evanosm/bobine-trackine --pattern '*.bobine-ext'`, décompresser, puis
`node scripts/publish-extension.mjs <dossier>` depuis genez-suite-web. Le SDK 0.1 ne type pas encore `media.frames` ni
`native.call` (adaptateur dans le plugin). Reste : Scaline (demande aussi `media.encode` dans l'app).

**Lot P5, côté app fait (2026-11-26)**, interface du §13 codée telle quelle (noms et formes inchangés) ; vérifié par tests
Rust et TS, pas encore vu dans la vraie app (Scaline n'existe pas encore) :
- `media.frames` `every_frame: true` (`plugin_frames.rs`) : chaque image décodée dont le pts est dans `[from, to)` STRICT
  (temps du média), `fps` ignoré ; budget (512 Mo, 20 000 images) estimé depuis `MediaInfo.fps` avant décodage, puis
  `too_many_frames` si le décodage le dépasse (VFR). Testé : trois lots d'une seconde = le lot de 3 s, image par image.
  L'en-tête `frames-<n>.json` gagne `every_frame` ; son `fps` y vaut la cadence nominale du média arrondie.
- `media.encode.*` (`plugin_encode.rs`) : réponses `{ session }`, `{ frames }`, `{ media }`, `null`. ProRes 422 « standard »
  `.mov` sans son par le `Muxer` de l'export (`prores_videotoolbox` sous macOS, nourri en P210, repli `prores_ks`), un thread
  par session ; écrit sous `<nom>.mov.part` dans `<Vidéos>/Bobine/Rendus/` (repli `<données>/Rendus`, `<EDITOR_CONFIG_DIR>/renders`
  en essai), renommé à `finish`, puis probe + empreinte et UNE transaction `ImportMedia` + `SetMediaInfo` d'origine plugin,
  libellé « <plugin> : importer le rendu « <nom> » » (clé `extensions.importRender`). Test de bout en bout : images RGBA →
  ProRes (couleur relue) → import → `ReplaceClipMedia`.
- `ReplaceClipMedia { clip, media, source_in }` (core, `just schema` fait) : annulable comme toute transaction (snapshots),
  permise à Bob (`validate_proposal`) et aux plugins ; décrite dans la liste des commandes d'une proposition.
- Plugins par défaut (`default_plugins.rs`) : 8 s après le lancement, `genez.trackine` puis `genez.scaline` installés depuis
  la marketplace (`marketplace::install_latest`, signature vérifiée, permissions du manifeste accordées) ; marqueur
  `<config>/default-plugins.json`.
- Écarts et précisions par rapport au §13 (le plugin peut s'y fier) :
  - `ReplaceClipMedia` refuse AUSSI un clip posé sur une piste son (`wrong_clip_kind`) ; codes : `media_not_found`,
    `media_not_ready`, `out_of_range` (média sans image, `source_in` négatif), `beyond_media_end` (trop court).
  - `begin` : `name` non vide obligatoire (200 caractères au plus côté pont, nettoyé en nom de fichier de 80) ; `fps` =
    `{ num, den }` entiers. Erreurs : `busy` (rendu déjà ouvert), `unknown_session`, `invalid_params`, `encode_failed`,
    `no_frames` (`finish` sans image : rendu supprimé), `write_failed`, `import_failed` (rendu supprimé), `not_allowed`.
  - `append` : `raw` est supprimé même en cas d'erreur ou s'il n'est pas un multiple de `width × height × 4`.
  - `media.encode.cancel` répond `null`. Un worker n'est pas arrêté pour inactivité tant qu'un rendu est ouvert.
  - Plugins par défaut : sans services de compte (`just dev` sans `.env.app`), la marketplace est injoignable, donc retenté
    à chaque lancement ; un plugin trouvé déjà installé est seulement marqué.

## 13. Lot P5 : Scaline, interface figée (2026-11-26)

Décisions prises en codant (l'utilisateur a dit « go scaline ») :
- Inférence en **shaders WGSL sur wgpu** dans le worker (Metal, DX12, Vulkan ; repli CPU de wgpu si aucun GPU), pas
  ONNX Runtime : quatre `ort` statiques dépassent le plafond de 50 Mo d'un paquet, et wgpu est déjà la pile de Bobine.
- Modèles **dans le paquet** (quelques Mo en f16, safetensors), pas de téléchargement au premier usage : ni réseau ni
  dossier persistant à donner au worker. Agrandissement : Real-ESRGAN `realesr-general-x4v3` (SRVGGNetCompact, BSD-3),
  plus `realesr-animevideov3` pour l'animation. Images intermédiaires : RIFE 4.x (MIT, poids sous la même licence).
  Zone grise des jeux d'entraînement (DF2K, Vimeo-90K) notée dans le README du plugin (`docs/0.3/scaline-licences.md`
  du tag `avant-refresh`).
- Intermédiaire **ProRes 422** (`prores_videotoolbox` sous macOS, sinon `prores_ks`, présent dans FFmpeg LGPL sur toutes
  les plateformes : la question 2 du §10 est close), `.mov` sans son, rangé dans `<Vidéos>/Bobine/Rendus/` (repli : dossier
  de données). Le son du clip ne change pas (le clip son lié garde l'original).

Ajouts au protocole 1 (app) :
- `media.frames` : `every_frame: true` (avec `media` seulement, pas `clip`) rend CHAQUE image décodée du média dans
  `[from, to)` (temps du média), `fps` ignoré ; budget estimé depuis `MediaInfo.fps` AVANT de décoder.
- `media.encode.begin({ width, height, fps: { num, den }, name })` → `{ session }` ; permissions `media:frames` ET
  `project:write`. Côtés pairs, ≤ 8192, aire ≤ 8192 × 4320, cadence ≤ 240 ; une session à la fois par plugin.
- `media.encode.append({ session, raw })` : `raw` relatif au dossier de travail, images RGBA bout à bout (taille multiple
  de `width × height × 4`), encodées dans l'ordre, fichier supprimé ensuite → `{ frames }` (total encodé).
- `media.encode.finish({ session })` → ferme, analyse et importe le fichier (UNE transaction `ImportMedia` +
  `SetMediaInfo`, origine plugin, libellé préfixé du nom du plugin) → `{ media }`.
- `media.encode.cancel({ session })` : supprime le fichier partiel. Désactiver, mettre à jour ou désinstaller le plugin
  annule sa session.
- Commande `ReplaceClipMedia { clip, media, source_in }` (core, `just schema`) : le clip lit un autre média, propriétés,
  keyframes, lien et transitions gardés ; refusée si le clip n'est pas un clip de média, si le nouveau média n'a pas
  d'image ou s'il est trop court pour `source_in` + la durée lue. Permise à Bob et aux plugins (elle n'importe rien).
- Plugins maison installés par défaut au premier lancement (Trackine, Scaline), téléchargés depuis la marketplace,
  désactivables ; un refus réseau ne bloque rien et se retente au lancement suivant.

Parcours de Scaline : clip → images du média par lots (`every_frame`) → worker (`upscale` ou `interpolate`) → images RGBA
dans le dossier de travail → `media.encode.append` → `finish` → proposition `ReplaceClipMedia` (Appliquer / Annuler),
avec `SetClipSpeed` 0,5 pour le ralenti fluide. L'original reste dans le projet.

**Scaline 1.0.0 (2026-11-26)** : https://github.com/evanosm/bobine-scaline (public, MIT, CI et release vertes), publié sur la
marketplace le 2026-11-26 (paquet de 19,5 Mo, `engines.bobine >=0.4.0` ; `dev-0.3.0` passé en 0.4.0 le même jour pour le
charger en dev). Inférence WGSL sur wgpu (Real-ESRGAN `realesr-general-x4v3` et `animevideov3`, RIFE 4.25 ; poids f16 dans le
paquet, sources dans la release `modeles-1` du dépôt). Écart à PyTorch : 4 niveaux sur 255 au plus en calcul f16. Vitesse sur
M1 Pro : 3,8 s par image 1080p vers 4K (photo), 1,8 s (animation), 0,21 s par image intermédiaire. Commandes « Agrandir en 4K »
et « Ralenti fluide (images intermédiaires) » (`ReplaceClipMedia`, plus `SetClipSpeed` au taux divisé par 2 ; le son lié ralentit
avec le clip). Vu dans la vraie app sous macOS : rendus ProRes importés et proposition affichée ; « Appliquer » non cliqué ;
Windows (WARP) et Linux (lavapipe) seulement en CI. Trackine 1.0.0 publié aussi : les deux sont installés par défaut.

**SDK 0.2.0 et Trackine 1.0.1 (2026-11-26)** : le SDK (`evanosm/bobine-plugin-sdk`, 91a83ba) type `native.call`,
`media.frames` (`every_frame`), `media.encode.*`, `ReplaceClipMedia`, tous les codes d'erreur et les plafonds de l'app ;
`METHODS` associe désormais une LISTE de permissions (changement incompatible avec la 0.1). Toujours pas sur npm
(organisation `bobine` à créer). Trackine 1.0.1 (`engines.bobine >=0.4.0`, plus d'adaptateur local : SDK pris en
`file:` en local et au commit fixé en CI) : release verte, pas encore publiée sur la marketplace, pas chargée dans l'app.
Scaline garde son adaptateur local.

## 14. Panneaux qui suivent le clip (2026-11-26, demande de l'utilisateur, non publié)

Panneau de Scaline : il agit sur le clip sélectionné (image, nom, préréglages, tous les réglages). L'hôte gagne trois
choses, ouvertes à tous les plugins :

- événement `selection` (`{ clips, playhead }`, comme `selection.get`), à chaque changement de sélection ou de tête de
  lecture, au plus une fois par 150 ms, seulement avec `project:read` ;
- `media.thumbnail` `{ media, time, height }` → `{ width, height, rgba_base64 }` (permission `media:frames`) : les
  vignettes de l'app (`get_thumbnail`, cache partagé, 16 à 256 px de haut), sans tâche de fond ni programme natif ;
- `plugin.post` (aucune permission) : message JSON (64 Ko au plus) aux AUTRES iframes du même plugin, reçu en événement
  `message`. Un panneau demande un rendu à la logique, qui le mène même si le panneau se ferme ;
- `native.stop` (permission `native:worker`, commande `extension_native_stop`) : `native_worker::stop` à la demande du
  plugin (bouton Annuler) ; l'appel en cours finit en `stopped`, le rendu `media.encode` ouvert est annulé ;
- événement `progress` (`{ value }`) : la progression du programme natif, celle de la barre des tâches de fond.

Et la police de l'interface, servie à `<id>/__bobine/font.woff2` sous l'origine du plugin (sa CSP n'autorise que ses
fichiers) : un panneau a la typographie de l'app. Absente d'un build du dépôt public (Satoshi), elle répond 404 et le
panneau retombe sur la police du système (drapeau `ui_font` posé par `crates/app/build.rs`).

SDK : `bobine.media.thumbnail`, `bobine.post`, `bobine.native.stop`, événements `selection`, `message` et `progress`. Scaline exigera `engines.bobine
>=0.4.2` à sa publication (resté à `>=0.4.0` pour l'essai dans l'app de développement en 0.4.1).

Colonne de la bibliothèque : les onglets de plugin viennent après un trait (`data-plugin-divider`) et montrent l'icône du manifeste (`PluginGlyph`, commun avec le clic droit), sinon la pièce de puzzle.
