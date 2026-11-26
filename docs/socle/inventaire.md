# Inventaire critique de Bobine (2026-11-24, branche dev-0.3.0)

Base factuelle pour décider d'une v1 minimale et solide. Lecture seule : aucun code modifié. Sources : `CLAUDE.md`, `docs/milestones/*.md`
(surtout `ETAT.md`, `0.3.md`), `docs/audit/2026-11-24*.md` et `docs/audit/2026-11-24/*.md`, `docs/audit-final.md`, READMEs des crates, comptages
`wc`/`rg`. Rien n'a été lancé ni mesuré ici. Les comptes de lignes incluent les fichiers de tests.

## 0. Chiffres clés

| Ensemble | Lignes | Tests |
|---|---|---|
| `crates/core` (modèle, Command API, undo) | 24 240 | 370 |
| `crates/app` (Tauri, lecture, export, tâches) | 23 503 | 183 |
| `crates/ai` (whisper, agent, MCP) | 6 942 | 89 |
| `crates/render` (wgpu) | 5 973 | 54 |
| `crates/media` (FFmpeg) | 5 829 | 78 |
| `crates/tracking` (Trackine) | 5 055 | 44 |
| `crates/graphics` (texte, formes) | 2 792 | 34 |
| `crates/account` / `audio` / `telemetry` / `mcp-bridge` | 1 427 / 1 098 / 330 / 132 | 43 / 16 / 8 / 0 |
| **Rust total** | **~77 300** | **~919 `#[test]`** |
| UI `components/` (32 dossiers) | 49 800 | 351 |
| UI `project/` (store, dispatch, montage) | 9 577 | 172 |
| UI `actions/`, `layout/`, `browser/`, `settings/`, `lib/`, `plugins/` | 2 879 / 2 372 / 1 160 / 665 / 726 / 423 | 27 / 32 / 14 / 9 / 23 / 7 |
| **UI total (hors `bindings.ts`)** | **~68 600** | **~654 cas dans 108 fichiers** |

- Commandes du modèle : ~100 variantes de `Command` (`crates/core/src/command.rs:53`), 159 commandes Tauri `#[tauri::command]` dans `crates/app/src`.
- Plus gros dossiers UI : `components/timeline` 7 016, `inspector` 6 340, `ai` 5 491, `viewer` 3 095, `browser` 2 314, `trackine` 2 216, `export` 1 860, `account` 1 559, `captions` 1 493, `keyframes` 1 485.
- 259 commits, 5 fichiers modifiés non commités (`CLAUDE.md`, `telemetry.rs`, `.claude/rules/`, `docs/agent/`, `ETAT.md`).
- Documentation : 222 Ko de jalons (`docs/milestones/`), 8 rapports d'audit UX du 24, un audit technique.
- TODO/FIXME : aucun dans le code (audit technique du 24). 2 `expect` hors tests. Zéro `any`.
- Rust ↔ TS : bindings générés (`ui/src/bindings.ts`, `schema/commands.json`), CI qui vérifie la fraîcheur.

Lecture : le POC est devenu un logiciel de ~146 000 lignes avec 100 commandes, et beaucoup plus de surface que de validation (voir 3).

## 1. Tableau des fonctions par domaine

Légende de l'état réel : **Auto** = tests automatiques seulement ; **Main** = validé à la main par le fondateur ; **Jamais vu** = implémenté, jamais regardé dans l'app lancée (le fondateur a vu des captures le 24 pour une partie de l'Inspector et d'Effets, voir `docs/audit/2026-11-24-panneaux.md`). Taille = lignes approximatives, UI + Rust.

| Domaine / fonction | Milestone | État réel | Problèmes connus (audit) | Taille | Dépendances |
|---|---|---|---|---|---|
| Import / médias : import, sonde, proxys, vignettes, waveforms, relink, panneau Médias, dossiers, accès rapides | M1 à M2, 0.3 | M2 validé sous Windows ; panneau Fichiers et dossiers : Jamais vu (macOS fait, Win/Linux non) | P1 : `patch_media_info` quadratique (200 snapshots) ; caches de proxys sans plafond ; `MediaPanel.tsx` 852 lignes ; effets React à dépendances ignorées | media 5 800 + app (`import.rs`, `media_tasks.rs`, `folder_import.rs`) + UI 1 228 + 2 314 (browser) | FFmpeg LGPL (`ffi.rs`), core |
| Lecture / viewer : compositing wgpu, mixage, horloge audio, HDR, 10 bits, zéro-copie VideoToolbox, aperçu adaptatif, ProMotion | M0 à M2, 0.3 | M0 à M2 validés sous Windows ; macOS mesuré chiffres prudents ; zéro-copie 0.3 : Auto sur pixels identiques, mesures à refaire au repos | Sortie audio jamais rouverte (casque Bluetooth fige la tête de lecture) ; tête de lecture interrogée par IPC à chaque image ; Linux jamais lancé | render 5 970 + app (`player.rs` 1 279, `video_pool.rs` 842, `mixer.rs` 1 097) + audio 1 100 + UI viewer 3 095 | wgpu, cpal, FFmpeg |
| Timeline / montage : multi-pistes, outils, snapping, undo/redo, historique, marqueurs, I/O, palette de commandes, layouts dockables | M3 (V0) | M3 validé sous Windows ; refonte V0 à valider ; lots UX du 24 : Jamais vu | `Suppr` laisse un trou (corrigé sur `ux-audit`, fusionnée dans `dev-0.3.0`, jamais vu à l'écran) ; JKL non navette (idem) ; canvas `draw.ts` 1 634 lignes sans accessibilité ; `draw.perf.test.ts` échoue sous charge | UI timeline 7 016 + `project/` 9 577 + core (`apply.rs` 2 266, `clip_commands.rs`) | core, `actions/`, `layout/` |
| Texte / formes / stickers / SVG / GIF | V3 partie 1 | Auto ; « à valider à la main » (ETAT) | Polices sans aperçu ni recherche ; liste + « Appliquer » au lieu d'une vignette ; mojibake historique | graphics 2 792 + app `graphics_layers.rs` 1 055 + core `graphics.rs` + UI text 485 + viewer overlay 1 030 | Parley, Vello CPU, polices OFL |
| Sous-titres : piste Caption, styles JSON, génération depuis transcript, SRT/VTT/ASS | V3 partie 2 | Auto ; à valider à la main | ~11 actions pour sous-titrer (cible : 1 bouton) ; styles sans aperçu réel ; sous-titres non incrustables en MP4 (reporté) | core `captions.rs` 1 033 + `subtitles.rs` + app `captions.rs` + UI captions 1 493 | transcription locale (ai) |
| Transitions / vitesse : fondus, 7 transitions, 10 à 1 000 %, rampes, inverse, arrêt sur image | V4 | « critères auto testés, gestes à valider à la main » | Pas de raccourci vitesse ; pas d'aperçu au survol ; lecture à rebours absente | core (`speed.rs`, `fades.rs`, `transitions.rs`) + UI transitions 190 + timeline | FFmpeg `atempo`, render |
| Keyframes / easing : 6 commandes, spring, éditeur de courbe, bibliothèque, trajectoires | V5 | Implémenté sous macOS, à valider à la main | Losange devant chaque champ (bruit) ; éditeur de courbe vide dans un layout à part ; pas d'éditeur valeur/temps complet | core `keyframes.rs`, `animation.rs` + UI keyframes 1 485 + inspector | core |
| Effets / couleur : 12 effets GPU, correction, 10 filtres, LUT `.cube`, chroma, scopes, avant/après, masques | V6 | Implémenté sous macOS ; captures du 24 : carte d'effet qui déborde de l'Inspector | Aucun aperçu des effets ; pas de correction auto ni roues de couleur ; effets son introuvables ; `render/effects.rs` 1 602 + `core/effects.rs` 1 504 | render + core + UI inspector 6 340 (partie), color 599, scopes 274, effects 284 | wgpu |
| Audio : mixeur, vumètres, égaliseur, bruit (nnnoiseless), ducking, loudness | M2, V6 | Implémenté sous macOS ; M2 loudness validé sous Windows | Effets son cachés dans l'Inspector ; ducking seulement en proposition ; pas de « Nettoyer la voix » | audio 1 100 + app `mixer.rs` + UI mixer 692 | cpal, nnnoiseless |
| Mouvement 2D : échelle X/Y, pivots, parentage, caméra 2D, préréglages, comportements | V7 | Implémenté sous macOS, à valider ; sans 3D (décision) ; non commité à l'époque, mêlé à la refonte UI | Ken Burns sous deux replis (caché) ; section Inspector « Masques » ouverte avant « Cadre » | core `motion.rs`, `motion_commands.rs` + UI motion 408 | core |
| Export : préréglages, encodeurs matériels/logiciels LGPL, loudness, I/O, SRT/VTT, rendu fond | M4 | M4 validé sous Windows par le fondateur ; export 10 bits macOS réparé le 24 (sortie nulle) | I/O ignorés par défaut ; export vertical recadre en silence ; `export.rs` 1 737 lignes ; `.part` orphelins ; acceptation YouTube/TikTok jamais vérifiée | app `export.rs`, `export_settings.rs` + media `encode.rs` 847 + UI export 1 860 | FFmpeg LGPL (pas de x264) |
| IA locale : transcription whisper.cpp, VAD, suppression des silences | M5 | Implémenté, testé ; « écoute des coupes et vraie interview » jamais faites | Transcription CPU sous Windows/Linux ; tests de modèles `#[ignore]` ; VAD via whisper.cpp | ai (partie) + app `ai_tasks.rs` + UI (transcript, recherche 251) | whisper-rs, modèles téléchargés |
| Agent Bob / MCP : propositions, requêtes lecture, puces de contexte, dictée, palette IA, serveur MCP local, passerelle `bobine-mcp` | M6, V2 | Implémenté ; critère « 8 sur 10 » jamais mesuré avec vraie clé (`live_requests.rs` 855 lignes) ; usage réel micro/second écran jamais vu | Deux barres Appliquer, trois raccourcis annoncés différemment ; pas d'avant/après dans le viewer ; `ProposalBar.tsx` code mort ; le MCP applique depuis un autre thread (ordre des publications) ; Bob réservé aux comptes (BYOK retiré) | ai 6 942 + app `agent.rs`, `mcp_server.rs`, `voice.rs` + mcp-bridge 132 + UI `components/ai` 5 491 | LLM via proxy Bobine (Supabase + Worker), keyring |
| Compte / abonnement / télémétrie : Google/Apple/e-mail PKCE, jeton de droits Ed25519 hors ligne, Paddle, quotas, PostHog avec consentement | V8 | Rust : Auto (43 + 8 tests) ; flux réels sandbox : à valider par le fondateur (« reste paiement sandbox et test Windows ») | Verrou Pro visible seulement au clic ; quota non expliqué ; `customData` Paddle forgeable sur compte sans client ; dépendance à des services externes (Supabase, Paddle, PostHog, Resend) | account 1 427 + telemetry 330 + app `account.rs`, `telemetry.rs`, `updates.rs` + UI account 1 559 + dépôt `genez-suite-web` | services externes |
| Onboarding : accueil, récents, nouveau projet, découverte 3 étapes, astuces, mode démo | V1, V9 | Implémenté sous macOS ; test des 5 novices jamais fait | `tourSeen` jamais lu (la découverte n'est jamais proposée, P0-1) ; projet d'exemple retiré le 2026-11-23 | UI home 884 + tour 710 + help 101 | état UI |
| Distribution : updater signé, CI de release 3 OS, notarisation conditionnelle | M7, V10 | CI de release : Jamais vu sur un vrai dépôt à l'époque (M7) ; installeur Windows construit localement | Linux livré sans jamais avoir été lancé ; pas de test de fumée de release ; pas de retour arrière d'une mauvaise mise à jour ; pas de `cargo audit` | `.github/workflows` + `crates/app/src/updates.rs` 224 (UI) | GitHub, secrets |
| 0.3 : plugins (droit `plugins`, catalogue, panneaux) | 0.3 | Jamais vu (« fait, rien vu à l'écran ») ; Figine et Scaline « Bientôt » | « Ouvrir » actif sur deux plugins « Bientôt » ; catalogue en page de boutique ; API de plugin, skills de Bob, shaders : « à faire » | UI plugins 423 + `components/plugins` 110 | droits compte |
| 0.3 : compositions imbriquées + calque de réglage | 0.3 | Auto ; rendu aplati ; `format_version` 4 ; Jamais vu | Imbrication non découvrable (menu natif seulement) ; calque de réglage caché | core `nesting.rs` + UI composition 566 | core, render |
| 0.3 : Trackine (suivi 2D/zone/homographie, stabilisation, caméra 3D en essai, mode suivi viewer) | 0.3 | Moteur testé sur **synthèse seulement** (3 tests SfM `#[ignore]`) ; app : Jamais vu | `crates/tracking` 5 055 lignes (`sfm.rs` 1 499) ; `app/src/tracking/mod.rs` 1 295 ; UI trackine 2 216 ; le geste naturel ne part ni du texte ni de la personne ; détection de visage reportée | tracking 5 055 + app tracking 1 295 + UI 2 216 ≈ 8 500 | décodage proxy |
| 0.3 : texte animé (lettre, mot, ligne, contours/ombres multiples, 11 titres, texte sur tracé) | 0.3 | Moteur testé ; rien vu dans l'app | Listes sans aperçu ; 7 actions pour un titre animé | core `text_animators.rs` 900 + graphics 1 200 (`text.rs`) | graphics |
| 0.3 : performance (rendu en arrière-plan, effets fusionnés, zéro-copie, ProRes proxys, caches) | 0.3 | Auto, pixels identiques à l'octet ; Jamais vu (bande, dialogue du cache) ; macOS seulement | `render_cache.rs` 1 988 lignes ; caches sans quota ; empreintes recalculées à chaque publication | app `render_cache.rs`, `frame_cache.rs`, `playback_quality.rs` + render | wgpu, VideoToolbox (macOS) |

## 2. Socle technique

### Solide

- **Command API + undo** : toute mutation passe par `Editor::dispatch(Transaction)` (`crates/core/src/editor.rs`, `apply.rs`). L'audit technique n'a trouvé aucune mutation hors dispatch ; undo/redo/`go_to` passent par `Editor`. 370 tests dans `core`, dont `tests/commands.rs` (1 249 lignes).
- **Modèle persistant** : `imbl::Vector`, clone d'un projet ou d'un snapshot presque gratuit (`crates/core/src/model.rs`) ; le lecteur garde un `Arc<Timeline>`.
- **Temps** : `Flicks` (i64) et `Rational`, jamais de flottant (`crates/core/src/time.rs`).
- **Persistance** : `persist::migrate` monotone, refuse un format plus récent, `format_version` à 4 ; `load_project` valide (invariants) ; `read_limited` pour tout chemin venu du projet.
- **Sécurité des entrées** : un projet ou média reçu est hostile ; `open_input` seul point d'entrée FFmpeg, `unsafe` confiné à `ffi.rs` (lint workspace `unsafe_code = "deny"`).
- **Bindings** : types Rust vers TS générés, schéma des commandes vérifié en CI. Une Command API unique sert l'UI, Bob et le MCP : c'est le vrai atout pour un produit centré sur Bob.
- **Hygiène** : zéro TODO, zéro `any`, clippy `-D warnings`, écritures atomiques presque partout, 919 tests Rust.

### Fragile ou couplé

1. **Données de l'utilisateur** (audit technique P0, relu ici) : aucun traitement de `CloseRequested` / `ExitRequested` (`crates/app/src/lib.rs:355-375` ne gère que `Resized`, `Moved`, `ScaleFactorChanged`, `Destroyed`) ; `panic = "abort"` en release sans `panic::set_hook` (aucun `set_hook`/`catch_unwind` dans `crates/app/src`). Une sauvegarde automatique existe désormais (`crates/app/src/recovery.rs`, dossier `recovery/autosave/`), le P0 « pas d'autosave » du matin est donc traité ; fermeture sans question et crash sans copie ne le sont pas.
2. **Coût d'un geste** : `DispatchResult { project }` renvoie le projet entier PUIS l'événement `ProjectChanged` le renvoie encore (`crates/app/src/project.rs:124-143`) ; côté UI, tout le store est remplacé (`ui/src/project/useProject.ts:21`) et chaque `useProject()` (42 appels) re-rend. Chaque dispatch relance `invariants::check` (`crates/core/src/apply.rs:44-62`) avec recherche linéaire des médias (`model.rs:640`). Rien ne mesure cela (pas de banc gros projet).
3. **Fichiers géants** : `core/apply.rs` 2 266, `app/render_cache.rs` 1 988, `app/export.rs` 1 737, `ui/.../timeline/draw.ts` 1 634, `render/effects.rs` 1 602, `core/effects.rs` 1 504, `tracking/sfm.rs` 1 499, `ui/actions/useAppActions.ts` 1 397 (toutes les actions dans un hook), `render/compositor.rs` 1 392, `app/tracking/mod.rs` 1 295, `app/player.rs` 1 279, `core/command.rs` 1 274, `ui/.../ViewerOverlay.tsx` 1 030.
4. **Couplage UI/moteur** : l'UI garde un miroir complet du projet (`ui/src/project/`, 9 577 lignes, 172 tests) et recalcule des choses que Rust calcule aussi ; les références croisées `motion` et `caption_scale` n'ont pas de valeur commune Rust/TS (audit technique, P1) alors que la règle de CLAUDE.md l'exige. Aperçus de glissement (`show_in_viewer`) : transaction complète + `Timeline::from_project` à chaque appel.
5. **Rendu double** : texte et formes rastérisés sur CPU (Vello) puis envoyés au compositing wgpu ; effets « par pixel » fusionnés avec rendu en arrière-plan ; zéro-copie VideoToolbox spécifique macOS avec repli CPU. Beaucoup de chemins parallèles (zéro-copie, CPU, proxys MJPEG/ProRes, cache de rendu) pour garantir « mêmes pixels » : source de régressions silencieuses sans tests d'images de référence.
6. **Concurrence** : `apply`/`undo` relâchent le verrou avant `publish` (`project.rs:137-140`, `431-433`) et le MCP applique depuis un autre thread (`mcp_server.rs:431`) : l'UI peut afficher l'avant-dernier état.
7. **Sortie audio** jamais rouverte après perte du périphérique (`player.rs:159`, `audio/src/output.rs:168`).
8. **Tests qui ne testent rien en CI** : ~35 tests sur vrais médias font `return` si `bench/media` manque (`real_media.rs` 21, `effects_render.rs` 4, `masks_render.rs` 3, `zero_copy.rs` 4, `ai_tasks.rs` 3), or la CI ne génère jamais ces médias.
9. **Composants dupliqués ou à deux chemins** : deux barres Appliquer et un `ProposalBar.tsx` mort (rapport 07) ; `AnimationPresets.tsx` commun texte/Inspector (à une liste + « Appliquer ») ; deux chemins pour ajouter un effet (bibliothèque et menu Inspector) ; deux menus (« … » TopBar et menu natif, `TopBar.tsx:187-294`) ; `EffectCard` qui déborde (`inspector/EffectsSection.tsx`).
10. **Dépendance à une chaîne externe** pour Bob : proxy LLM, Supabase, Paddle, PostHog, Resend, dépôt séparé `genez-suite-web`. Sans `.env.app`, `just dev` n'a ni compte ni Bob (CLAUDE.md).

### Modularité déjà présente

- **Registre d'actions** : `ui/src/actions/registry.ts` (134 lignes) ; clavier, palette, menus en dérivent ; `shortcuts.json`, éditeur et préréglages (`shortcutPresets.ts`) ; tests (`registry.test.ts`). Bémol : les actions sont déclarées dans `useAppActions.ts` (1 397 lignes).
- **Registre de panneaux** : `ui/src/panels/registry.tsx` (151 lignes) + `PanelContent.tsx` avec `ErrorBoundary` (ajouté depuis l'audit technique : `ui/src/components/ErrorBoundary.tsx`).
- **Layouts dockables purs et testés** : `ui/src/layout/` (2 372 lignes, 32 tests).
- **Plugins UI** : `ui/src/plugins/registry.ts`, `access.ts` (droit par offre), `PluginPanel.tsx`, `PluginsDialog.tsx`. C'est un catalogue de panneaux internes (Trackine), pas encore une API de plugin (« API de plugin, skills de Bob, effets en shaders : à faire », 0.3.md).
- **Réglages déclaratifs** par niveau Essentiel / Avancé / Expert (`ui/src/settings/defs/`, sur `ux-audit`).
- **Crates à frontières écrites** : chaque README dit « ne doit pas » (core sans FFmpeg ni GPU ; account sans réseau ; telemetry sans envoi ; tracking sans FFmpeg/wgpu/core). Règles par domaine dans `.claude/rules/*.md` (non commitées au moment de l'inventaire).
- **Gestion d'erreurs IPC** : `ui/src/lib/ipc.ts` (`reportIpcError`) introduit, 45 fichiers l'utilisent ; il reste 44 fichiers avec des `void commands.` à vérifier.

### Modularité manquante

- Aucun drapeau de fonctionnalité : une fonction hors périmètre s'enlève en supprimant son code ou son action, pas en la coupant (pas de `features` Cargo ni de registre « expérimental » côté UI). Le droit `plugins` (offre) n'est pas un drapeau de maturité.
- Pas de découpage en crates optionnelles pour `tracking`, `graphics` animé, `account`/`telemetry` : tous compilés dans `crates/app`, qui câble tout dans `lib.rs` (402 lignes) et 159 commandes Tauri.
- Pas de sélecteurs fins du store projet (`useClip(id)`, `useTrack(id)`).
- Pas de test de bout en bout (lancement, import, coupe, export), pas d'images de référence de rendu.
- Pas d'API de plugin ni de manifeste ; Scaline, Figine, shaders, VST3/CLAP/OpenFX : briefs seulement (`knowledge/14`).

## 3. Dette et risques

### Bugs et défauts ouverts (audits du 24)

- **P0 restant (vérifié par moi)** : fermer la fenêtre ou Cmd+Q ne demande rien si le projet est modifié ; aucun hook de panic (copie de secours et journal de crash). Autosave : présente.
- **Branche `ux-audit` fusionnée** dans `dev-0.3.0` (vérifié le 2026-11-24 avec `git branch --merged`) : Suppr qui referme, JKL navette, I/O d'export par défaut, cadrage vertical, Réglages ⌘,. « Rien n'a été vu à l'écran » pour ces lots (553 tests vitest verts, `draw.perf.test.ts` instable).
- **Défauts francs vus à l'écran le 24** : carte d'effet qui déborde, trois notices empilées sur la timeline, layout Keyframes mal proportionné, « Ouvrir » actif sur plugins « Bientôt ».
- Sortie audio non rouverte ; ordre de publication ; fichier `film.tmp` partagé/écrasable (`persist.rs:127`) ; `.part` d'export orphelins ; copie de secours partagée par deux fichiers dupliqués (`recovery.rs:62-78`) ; caches sans plafond.
- Écritures de config qui échouent en silence (`layout/store.ts:116`, `ai/conversation.ts:148`, `tour/onboarding.ts:43`).
- Accessibilité : timeline en canvas sans rôle ; couches de pointage sans focus ; palette sans piège de focus.

### Jamais validé

- **V3 à V7 sur aucun OS à la main** (audit technique), dont texte/formes, sous-titres, transitions, keyframes, effets, couleur, audio, mouvement 2D : « environ 150 à 200 gestes jamais vus par un humain ».
- **Toute la 0.3** : « rien vu à l'écran » (plugins, imbrication, Trackine, texte animé, rendu en arrière-plan). Trackine testé sur synthèse seulement.
- **Test des 5 novices (V9)** : jamais fait. Prévente, Fondateur, site, liste d'attente : en attente du fondateur (V10).
- **Critère « 8 demandes sur 10 »** de Bob (M6/V2) : jamais mesuré avec la clé du fondateur ; paiement Paddle sandbox et connexion complète à tester.
- Acceptation YouTube/TikTok des exports ; écoute des coupes de silence sur une vraie interview.
- Fluidité (zoom, glisser des clips, navette, aperçus, fenêtre Réglages) : jamais vue.

### Plateformes

- **macOS** : plateforme de développement actuelle (M1 Pro), V5 à 0.3 écrits et essayés ici ; mesures prises session verrouillée (chiffres prudents).
- **Windows** : validé jusqu'à M4 et V0 par le fondateur ; non revalidé depuis V4 ; panneaux de dossiers/volumes et `Get-Content` mojibake documentés ; DX12 forcé.
- **Linux** : livré par la CI de release mais jamais lancé (`bench/RESULTS.md:12` : machine « à compléter ») ; FFmpeg Linux non épinglé (BtbN `latest`) ; CI Workspace sous Windows et macOS seulement.
- **GPU** : écarts connus entre arrondis f16 Apple et chemin zéro-copie/swscale ; aucune non-régression visuelle.

## 4. Proposition brute de tri (à discuter, pas une décision)

Critère : 80 % des usages d'un créateur francophone face caméra, avec Bob au centre (`knowledge/13-business.md:30`), pour 20 % du travail, et ce que le fondateur a déjà validé à la main (M3, M4 sous Windows).

### Colonne A : cœur v1, à durcir

| Élément | Justification en une ligne |
|---|---|
| Modèle, Command API, undo, persistance, bindings (`core`) | Le vrai socle, solide et testé ; c'est ce que Bob pilote. |
| Import, médias, proxys, waveforms (`media`, panneau Médias) | Indispensable et validé sous Windows (M2) ; à durcir : plafonds de cache, import de dossier. |
| Lecture, viewer, mixage de base (`render`, `audio`, `player`) | Le coeur perçu de qualité ; à durcir : reprise de la sortie audio, ordre de publication. |
| Timeline multi-pistes, coupes, undo, I/O, raccourcis, palette | Validé (M3) ; appliquer le lot « confiance » (Suppr, JKL, fermeture sans perte, panic hook). |
| Export H.264/HEVC avec préréglages YouTube/Shorts, I/O, loudness | Validé (M4) ; corriger I/O par défaut et cadrage vertical. |
| Transcription locale, silences, sous-titres (génération en 1 bouton, styles, SRT/VTT) | Cas d'usage n°1 du face caméra ; V3 partie 2 à valider à la main. |
| Fondus, vitesse simple, texte simple (titre, sous-titre) | 80 % de l'habillage ; le reste de V3 et V4 s'appuie dessus. |
| Bob : propositions Appliquer/Annuler, requêtes lecture, palette, compte et quotas | Le produit ; mesurer enfin les « 8 sur 10 », une seule barre Appliquer, avant/après. |
| Compte, jeton de droits, mises à jour, télémétrie à consentement | Nécessaire au modèle économique ; Rust solide, flux réels à valider. |
| Sauvegarde, récupération, fermeture sûre, ErrorBoundary, journal de crash | Le seul risque de perte de travail ; passe avant toute nouvelle fonction. |

### Colonne B : à masquer derrière un drapeau ou retirer de l'UI 0.3

| Élément | Justification en une ligne |
|---|---|
| Trackine complet (suivi, stabilisation, caméra 3D, mode suivi, onglet Suivi) | 8 500 lignes jamais vues à l'écran, moteur testé sur synthèse seulement. |
| Compositions imbriquées, calque de réglage | Rendu aplati, non découvrable, jamais vu ; coût d'invariants élevé. |
| Texte animé avancé (animateurs par lettre, texte sur tracé, 11 titres, ombres multiples) | Moteur testé, rien vu ; garder au plus 3 ou 4 animations d'entrée. |
| Catalogue de plugins, panneaux Figine/Scaline « Bientôt » | Vitrine sans produit derrière ; bruit pour un débutant. |
| Rendu en arrière-plan, « Rendre la zone », dialogue du cache | Optimisation 0.3 jamais vue, ajoute un second chemin de rendu. |
| Keyframes avancés, éditeur de courbe, bibliothèque de courbes, trajectoires | Besoin d'un monteur expérimenté ; garder deux ou trois mouvements prêts. |
| Mouvement 2D avancé (pivots, parentage, caméra 2D, comportements) | Jamais validé ; un zoom lent suffit au début. |
| Effets (12) et couleur avancée (LUT, scopes, chroma, masques) | Aucun aperçu, UX jugée générique ; garder 3 ou 4 filtres et une correction simple. |
| Table de mixage détaillée, égaliseur, ducking | Garder « Nettoyer la voix » en un geste ; le reste en mode Expert. |
| Mesures et mode démo, outils de développement dans les menus | À réserver au développement (P0-11 de l'audit). |

### Colonne C : à reporter

| Élément | Justification en une ligne |
|---|---|
| Scaline, Figine, outils vectoriels (plume, booléens, morphing), 3D, glTF, texte extrudé | « À faire » dans `0.3.md`, rien n'est écrit ; briefs seulement. |
| API de plugin, marketplace, skills de Bob vendus, VST3/CLAP/OpenFX | Déjà repoussés après la 0.3 ; demande modèle de sécurité et paiement. |
| Détection de visage, normalisation d'un clip seul, sous-titres incrustables en MP4, lecture arrière continue | Dans `IDEAS.md` ; gros chantiers (L). |
| Support Linux officiel | Jamais lancé ; ne pas promettre avant un vrai test. |
| Fonctions cloud « studio » (`knowledge/09`), packs de crédits, offres Entreprise | Après validation du coeur et du paiement sandbox. |
| Hors ligne complet de l'agent, BYOK | Décision déjà prise : tout passe par Bob (cloud). |

### Ordre de travail suggéré pour durcir le cœur

1. Fermeture sûre, panic hook, ErrorBoundary, plafond des caches, tests média obligatoires en CI (`BOBINE_REQUIRE_MEDIA=1`).
2. Fusion vérifiée de `ux-audit` (Suppr, JKL, I/O export, cadrage vertical, Réglages) avec captures à 375 et 1 280 px.
3. Passe de validation manuelle sous macOS puis Windows des domaines gardés (liste A), en commençant par sous-titres, export et Bob.
4. Test de bout en bout minimal (lancement, import, coupe, export) et test de fumée de la release.
5. Retirer ou masquer la colonne B de l'UI avant le test des 5 novices.

## Limites de cet inventaire

- Lu : `CLAUDE.md`, `ETAT.md`, extraits de `0.3.md`, `V8.md`, `V10.md`, audits du 24 (synthèse, technique, panneaux, en-têtes des 8 rapports), `audit-final.md`, `knowledge/14` (début), READMEs de six crates. Non relus en détail : `M0` à `M7`, `V0` à `V7`, `V9`, `knowledge/12` (73 Ko), `knowledge/02`.
- Les comptes de tests sont des motifs `#[test]` et `it(`/`test(` : un test paramétré ou ignoré compte pour un seul ou pour un test ordinaire.
- `ux-audit` est fusionnée dans `dev-0.3.0` (vérifié avec `git branch --merged`) ; tests et app non relancés pour cet inventaire.
- Aucune mesure de performance faite pendant cet inventaire.
