# État des milestones

Historique détaillé, sorti de CLAUDE.md le 2026-11-24 pour alléger le contexte. À tenir à jour à chaque fin de milestone.

- **M0** (spike viewer) : validé sous Windows (budget RAM Windows 550 Mo, macOS 300 Mo) ; DX12 forcé sous Windows. macOS et Linux à tester sur une version complète.
- **M1** (core) : terminé.
- **M2** (lecture) : terminé sous Windows (séquence multi-pistes, compositing, mixage, proxys, cache, HDR/10 bits/rotation/VFR, waveforms, loudness). Mesures macOS et Linux à faire sur une version complète.
- **M3** (montage) : validé sous Windows (panneaux dockables, timeline, Médias, Inspector, Historique, palette, raccourcis, DA Bobine, commandes de montage classiques).
- **M4** (export) : validé sous Windows (préréglages, écran d'export, encodeurs LGPL matériels et logiciels, normalisation de loudness, points I/O).
- **M5** (IA locale) : implémenté (transcription whisper.cpp, VAD Silero via whisper.cpp, suppression des silences en prévisualisation).
- **M6** (agent BYOK, palette IA, serveur MCP) : implémenté sous Windows, à valider à la main ; le critère « 8 demandes sur 10 » se mesure avec la clé de l'utilisateur (`live_requests`).
- **M7** (démo, distribution, mises à jour) : implémenté (updater signé, CI de release 3 OS, mode démo) ;
  à valider sur une vraie release (dépôt GitHub + secrets) et sur les 3 OS.
- **V0** (refonte UI, [knowledge/12](knowledge/12-milestones-v1.md)) : implémenté sous Windows (layouts de travail Montage + Export,
  colonne d'icônes, Inspector par intention, barre contextuelle, sidebar agent, Heroicons, tokens de mouvement) ;
  Mica et tests avec des novices à faire (barre de titre Windows faite le 2026-11-20) (`docs/milestones/V0.md`).
- **V1** (accueil, compositions, dérush) : implémenté sous Windows, à valider à la main (logo animé, écran d'accueil et récents, nouveau projet, réglages de composition avec `ConformStrategy`, onglets de compositions, layout Dérush avec moniteur source, favoris, recherche dans les transcripts).
- **V2** (agent au premier plan) : implémenté sous Windows, à valider à la main (`Ctrl+<` à trois gestes, bouton agent, sidebar dépliée / rail / détachée, conversation suivie par projet, puces de contexte et mode sélection `Ctrl+Maj+C`, dictée whisper locale, curseur « Bobine », commandes cochables, fin du BYOK en release) ; les « 8 sur 10 » se mesurent avec la clé de l'utilisateur.
- **V3** (texte, formes, sous-titres) : partie 1 implémentée sous Windows (moteur Parley + Vello CPU tranché par le spike, clips texte et formes, polices OFL embarquées, système et importées, SVG, GIF animés, stickers emoji, panneau Texte, onglets Texte et Forme, poignées et édition directe dans le viewer, zones sûres, animations d'entrée et de sortie en keyframes)  ; partie 2 implémentée (piste `Caption`, pages et mots, 8 styles JSON à trois niveaux, génération proposée depuis le transcript, panneau Sous-titres, onglet de l'Inspector, exports SRT/VTT/ASS relus par FFmpeg, import SRT/VTT, outils IA via l'agent, filtre de grossièretés) ; à valider à la main (`docs/milestones/V3.md`).
- **V4** (fondus, transitions, vitesse) : implémenté sous Windows (fondus en poignées et courbes, micro-fondus anti-clic de 3 ms, ligne de volume, 7 transitions sur les coupes + panneau Transitions, vitesse 10 à 1 000 % sans changer la hauteur via `atempo`, rampes, lecture inverse, arrêt sur image, recadrage arrondi, incrustation avec bordure et ombre) ; critères automatiques testés, gestes à valider à la main (`docs/milestones/V4.md`).
- **V5** (keyframes et easing) : implémenté sous macOS, à valider à la main (`Easing::Spring` + `format_version` 2, 6 commandes de keyframes, 8 vignettes + intensité + « Plus… », lignes de propriétés sous les clips, glisser / Alt+étirer / rectangle, popover d'easing, éditeur de courbe et bibliothèque de l'utilisateur, onglet Animation, layout Keyframes avec trajectoires) ; `docs/milestones/V5.md`.
- **V6** (effets, couleur, audio) : implémenté sous macOS, à valider à la main (12 effets GPU à 3 préréglages + shake CPU, correction, 10 filtres, LUT `.cube`, clé chroma, transition Flou, scopes, avant / après, égaliseur, réduction de bruit nnnoiseless, table de mixage avec volume et balance par piste, vumètres, ducking en proposition, layouts Effets, Audio, Colorimétrie) ; `docs/milestones/V6.md`.
- **V7** (mouvement 2D, SANS vraie 3D : décision de l'utilisateur, la 3D est dans `IDEAS.md`) : implémenté sous macOS, à valider à la main (échelle X/Y, pivots et parentage, caméra 2D sur sa piste, 10 préréglages de caméra en keyframes, comportements rotation continue / flotter / dépassement, poignée d'ancrage dans le viewer) ; `docs/milestones/V7.md`.
- **Ordre changé le 2026-11-19 (décision de l'utilisateur)** : V9, V10, puis un gros audit UX/UI de tout le logiciel, et V8 (comptes, abonnement, crédits) EN DERNIER. Business model choisi le 2026-11-19 ([knowledge/13](knowledge/13-business.md)) et V8 lancé à la demande de l'utilisateur.
- **V9** (onboarding) : implémenté sous macOS (découverte en 3 étapes à bulles ancrées `data-tour`, lancée depuis le menu Aide sur le projet ouvert, menu Aide, états vides, astuces une seule fois) ; projet d'exemple RETIRÉ le 2026-11-23 (décision de l'utilisateur) ; test des 5 novices à faire (`docs/milestones/V9.md`).
- **V10** (early access) : partie technique implémentée (signature et notarisation conditionnelles en CI, canal bêta, retours testeurs) ; prévente, Fondateur, site et liste d'attente attendent l'utilisateur (`docs/milestones/V10.md`).
- **0.3** (branche `dev-0.3.0`, 2026-11-23) : droit `plugins` + catalogue, compositions imbriquées et calque de réglage (rendu aplati, `format_version` 4), moteur de Trackine (`crates/tracking`, testé sur synthèse seulement) et Trackine branché dans l'app (suivi 2D vers null + keyframes, coins et homographie, stabilisation, analyse de la caméra en essai, mode suivi du viewer, onglet Suivi, barre de confiance) ; effets « par pixel » fusionnés en une passe et rendu en arrière-plan (« Rendre la zone », bande
  au-dessus de la règle) ; texte animé (animateurs par lettre, mot, ligne ; contours et ombres multiples ; 11 titres
  animés ; texte sur un tracé) ; rien vu à l'écran ; `docs/milestones/0.3-avant-refresh.md`.
- Branches (2026-11-20, décision de l'utilisateur) : une branche par version. `v1` = 0.1.0 ; le travail en cours se commite sur `dev-0.2.0`.
- Périmètre des versions (2026-11-20, décision de l'utilisateur) : la **0.2** se clôt sur la création et la gestion de
  compte (V8) ; rien d'autre n'y entre. La **0.3** est réservée à l'amélioration continue et au système de plugins
  (marketplace, composants, thèmes, skills de Bob, plugins maison Scaline / Trackine / Figine : `knowledge/14` et
  `docs/0.3/suivi-et-motion.md`), plus compositions imbriquées et motion design (texte, vectoriel, vraie 3D). VST3 / CLAP /
  OpenFX repoussés après la 0.3 (2026-11-23). Lancement public = V1.0 (2026-11-23). Voir `knowledge/07-milestones.md`. Traduction du site et mise en ligne du site :
  0.3 aussi (2026-11-20).
- Ordre strict des milestones ([knowledge/07-milestones.md](knowledge/07-milestones.md)). Ne rien construire au-delà du milestone en cours.
- **Socle v1 (2026-11-24, décision de l'utilisateur)** : retour à une v1 minimale qui valide le concept (80 % des usages
  pour 20 % du travail), base solide et modulaire, Bob au cœur. Recherche, inventaire et user stories dans `docs/socle/`
  (en relecture). Retirés de la v1 : sous-titres, déclinaison automatique en vertical. Gardés : keyframes et easing,
  transitions de base réglables, texte animé avancé, Linux (Ubuntu LTS) en P0 ; keyframes et easing en P1 ; « fini » = vu sous macOS, Windows et Linux. La 0.3 devient le nettoyage qui masque le reste.
- **Refresh 0.3 (2026-11-24, décisions de l'utilisateur)** : pas de cible humaine (un usage : montage rapide, léger,
  presque une tâche de fond) ; couper par le texte en P1 ; ce qui sort de la v1 est SUPPRIMÉ (tag `avant-refresh`) ;
  entretiens utilisateurs reportés. Plan en 6 phases dans `docs/milestones/0.3.md`, 3 points à trancher avant de
  commencer (MCP, recadrage, moteur de layout). Ancien suivi : `docs/milestones/0.3-avant-refresh.md`.
- **Refresh 0.3, phase 1, lot 1 (2026-11-24)** : format 5 et cadre de migration (`persist::strip_removed_domains`, message à
  l'ouverture), puis suppression de Trackine, des plugins, du rendu en arrière-plan, des layouts spécialisés et du mode
  démo (-16 350 lignes depuis `avant-refresh`). Détail et suite dans `docs/milestones/0.3.md`, phase 1.
- **Refresh 0.3, phase 1, lot 2 (2026-11-24)** : suppression des sous-titres (-8 160 lignes) et des formes, images SVG,
  GIF animés et stickers emoji (-1 690 lignes) ; la transcription, la recherche dans les transcripts et le texte restent
  (le panneau d'id `transcript` est désormais un lecteur de transcript). Détail dans `docs/milestones/0.3.md`, phase 1.
- **Refresh 0.3, phase 1, lot 3 (2026-11-24)** : suppression des compositions imbriquées et du calque de réglage
  (-2 480 lignes), puis des effets, de la couleur, des masques, des scopes et de l'avant / après (-14 470 lignes) ; le
  flou de la transition Flou, le recadrage (coins arrondis compris), le ducking et le nettoyage de la voix (réglage
  `clean_voice` du clip) restent. Détail dans `docs/milestones/0.3.md`, phase 1.
- **Refresh 0.3, phase 1, lot 4 et clôture (2026-11-24)** : suppression du mouvement 2D avancé (parentage, pivots, caméra,
  ancre ; -3 210 lignes), de la vitesse avancée (rampes, inverse, arrêt sur image ; -1 840), de la table de mixage et des
  vumètres (-690) et de la déclinaison verticale (un export vertical d'un projet horizontal est refusé). Phase 1 close :
  `just lint` et `just test` verts, test des clés de traduction orphelines, mesures après dans `bench/RESULTS.md` (Rust
  -38 %, binaire -14 %, compilation à froid -14 %), captures dans `docs/milestones/captures-0.3/`. Détail et restes dans
  `docs/milestones/0.3.md`, phase 1.
- **Refresh 0.3, phase 2, lot 2a fiabilité (2026-11-24)** : sauvegarde continue écrite par Rust sous 2 s, fermeture sûre
  (confirmation seulement si un export ou une analyse tourne), journal de plantage par crochet de `panic`, publication du
  projet ordonnée entre UI et MCP, réouverture de la sortie audio ; restes à valider à la main dans `docs/milestones/0.3.md`.
- **0.3.0 publiée (2026-11-24, canal stable)** : refresh (phase 1) + fiabilité (lot 2a) + ancre et volume de piste remis + correctifs 0.2.2/0.2.3 ; tag `v0.3.0` sur `b25adce` (déplacé une fois : l'étape « Notes de la release » échouait sous Windows). Installeurs macOS, Windows, Linux dans `evanosm/bobine-releases`. Rien validé à la main ; reste de la phase 2 : lots 2b (geste < 16 ms) et 2c (bout en bout, images de référence, CI Linux).
- **0.3.1 publiée (2026-11-25, hotfix)** : la timeline disparaissait pendant la lecture (voile `composition-veil` opaque quand `body.playing` coupe les animations) ; voile transparent par défaut, testé.
- **File d'export en arrière-plan (2026-11-25, non publiée)** : l'export groupé disparaît, remplacé par une file figée tâche par tâche (`export_queue.rs`), un indicateur dans la barre du haut et le montage libre pendant l'export ; US-9.2 devient « file d'export en arrière-plan » (P0). Bob n'a aucun outil d'export : rien à brancher. Détail dans `docs/milestones/0.3.md` section 4.
- **0.3.2 publiée (2026-11-25, hotfix)** : ouvrir l'export fermait Bobine sous Windows (plantage natif pendant le test de Kvazaar) ; chaque encodeur est testé dans un processus enfant (`encoder_probe.rs`).
- **Transition entre clips entiers (2026-11-25, hotfix, demande de l'utilisateur)** : sans matière autour de la coupe, la transition rogne les deux clips et resserre la suite au lieu d'être refusée (`make_room`) ; détail dans `docs/milestones/0.3.md` section 5.
- **Plugins, thèmes et skills dans la v1 (2026-11-25, décision de l'utilisateur, plan à valider)** : revient sur le refresh (plugins et Trackine supprimés) ; marketplace (Ctrl+K, menu Plugins), SDK, publication de plugins gratuits, Scaline (local) et Trackine par défaut ; plugins tiers en TypeScript isolé (Worker + iframe) ; chaque plugin, même maison, dans son dépôt et sa CI, mis à jour sans Bobine ; vente en v1.1. Plan en 5 lots : `docs/plugins/plan-v1.md`.
- **Viewer sur un autre écran (2026-11-25, décision de l'utilisateur, US-3.9, pour la 0.3.3)** : « Détacher le viewer » ouvre l'image dans sa propre fenêtre (plein écran, touches relayées), même device wgpu, retour sans arrêter la lecture ; vu sous macOS seulement. Détail dans `docs/milestones/0.3.md` section 6.
- **Ducking en temps réel (2026-11-25, décision de l'utilisateur, non publié)** : réglage de piste (`Track.ducking`) calculé en direct par le mixeur, lecture et export ; plus de keyframes, `ApplyDucking` retiré, format 6 ; détail dans `docs/milestones/0.3.md` section 7.
- **Latence du son après une modification (2026-11-25, non publié)** : la file de la carte est remixée au-delà de 50 ms à chaque changement du projet (décodeurs gardés), 533 → 76 ms mesurés ; détail dans `docs/milestones/0.3.md` section 8.
- **0.3.3 publiée (2026-11-25)** : viewer détachable (US-3.9), transitions entre clips entiers (overlap, plus de NotEnoughMaterial), file d'export en arrière-plan, Espace universel, clic molette pour glisser la timeline, lots 2b/2c/3/4 de bobine-d7 (geste léger, bout en bout, images de référence, prises ratées, notifications, ducking corrigé, titres animés).
- **0.3.4 publiée (2026-11-25)** : latence audio ~76 ms au lieu de ~533 ms (file vidée au changement de timeline, décodeurs déplacés au lieu de rouverts), ducking en temps réel réglable par piste (format_version 6), lot P1 des plugins (menu Plugins, thèmes et skills depuis un fichier, skills donnés à Bob) ; tag `v0.3.4` sur `fc18124`.
- **Perception de Bob dans la v1 (2026-11-26, décision de l'utilisateur, plan à valider)** : Bob comprend et monte quatre styles (motion design, edits TikTok, podcast filmé, YouTube gaming) à l'image près, sobre en tokens ; signaux locaux, indexation Haiku 5.5 une fois par média, lecture compacte par Bob. Conflits avec le refresh (sous-titres, 9:16, formes, compositions imbriquées, multicam) à trancher. Plan : `docs/ia/perception-v1.md`.
- **Plugins, lots P2 et P3 (2026-11-26, non publiés)** : plugins exécutés dans une iframe isolée (protocole `bobine-ext`, sonde de sécurité passée), panneaux et commandes, réglages générés ; marketplace en ligne sur genez.app (catalogue, installation signée, mises à jour, publication par les développeurs) ; SDK public `evanosm/bobine-plugin-sdk` (CLI create, check, pack, dev, login, publish ; pas sur npm). Hôte des programmes natifs (P4) fait le 2026-11-26 : `native.call` et `media.frames`, plugin d'exemple `genez.native-demo` vu dans la vraie app (`docs/plugins/plan-v1.md` §11). Lot P5 côté app fait le 2026-11-26 : `media.frames` `every_frame`, `media.encode.*` (ProRes 422 importé), commande `ReplaceClipMedia`, Trackine et Scaline installés par défaut depuis la marketplace (§11). Reste le plugin Scaline (dépôt à part).
