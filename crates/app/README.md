# bobine

**Rôle** : le binaire Tauri. Crée la fenêtre, la surface wgpu sous la webview, expose les commandes IPC (types TS générés par `tauri-specta`), orchestre les threads de fond (lecture, mixage, tâches par média), écrit les logs et pilote le mode bench.

**Entrées** : les appels IPC du frontend, les événements de fenêtre.
**Sorties** : de l'état, des événements (`ProjectChanged`, `MediaStatusChanged`, `McpProposal`…) et des mesures vers le frontend, des pixels via `editor-render`, du son via `editor-audio`.

**Ne doit pas** : contenir de logique métier de montage (c'est `editor-core`, via `dispatch`), décoder ou dessiner lui-même (c'est `editor-media` et `editor-render`), appliquer une transaction proposée par l'IA (l'UI la montre, l'utilisateur décide), ouvrir un port réseau hors de `127.0.0.1` ou sans que l'utilisateur l'ait activé.

## Modules

| Fichier | Contenu |
| --- | --- |
| `lib.rs` | Construction de l'app Tauri, liste des commandes IPC et des événements, export des bindings TS |
| `project.rs` | Le projet (`Editor`) : `dispatch`, undo/redo, retour à un état de l'historique, valeurs animées d'un clip à un instant, nouveau projet (format ou « Automatique »), ouvrir / enregistrer, « Afficher dans le dossier », `show_in_viewer` (V3 : montre une transaction dans le viewer sans l'appliquer, pendant un geste de poignée), moniteur source (V1 : le viewer lit un média au lieu de la séquence), coupes déplacées par un changement de cadence ; propage chaque changement au lecteur, à l'UI et aux tâches de fond |
| `commands.rs` | Transport (lecture, pause, seek, position légère `get_playhead`), viewer, résolution de preview, proxys, statuts des médias, analyse audio, mesures |
| `import.rs` | Import + placement en fin de séquence en une transaction (utilisé par le bench) |
| `export.rs` | Export en arrière-plan : snapshot, rendu hors écran depuis les originaux (`ExportFrames`, partagé avec le test « export = preview » de : fondus, transitions, vitesse, recadrage), mixage + normalisation de loudness, thread d'encodage, progression, annulation ; préréglages utilisateur. Zéro-copie macOS (0.3) : les décodeurs matériels de `ExportFrames` rendent des `CVPixelBuffer` importés dans le device de l'export (`upload_video_frame`, repli CPU) |
| `effect_thumbs.rs` | 0.5 : vignettes du panneau Effets (`render_effect_thumbs`) : les commandes de chaque vignette sur une COPIE du projet, rendues par `ExportFrames` dans un petit rendu hors écran gardé ; une bande PNG par vignette (boucle de mouvement sur l'image vidéo de son premier instant, `ExportFrames::draws_with_media_at`), demande périmée abandonnée entre deux images |
| `export_queue.rs` | 0.3.3 : file des exports (état Tauri, événement `ExportQueueChanged`) ; chaque tâche fige copie de la séquence, réglages résolus, plage et chemin, un thread par tâche, une à la fois ; retrait, annulation, compte pour la confirmation de fermeture ; pas de persistance |
| `library.rs` | Panneau Médias : import de fichiers (une transaction ; un fichier déjà dans le projet, même chemin ou même empreinte, est repris au lieu d'être réimporté), `expand_media_paths` (dossiers → médias, 0.3), dates des fichiers pour le tri (`get_media_file_dates`, lecture seule), vignettes (cache mémoire, décodées une à la fois, depuis le proxy s'il existe), médias hors ligne |
| `folder_import.rs` | 0.3, import de dossiers (pur, testé) : médias d'un dossier et de ses sous-dossiers d'après l'extension (`browser::rules::kind_of`), fichiers cachés, paquets et liens vers un dossier ou hors du dossier ignorés, 8 niveaux et 500 médias au plus |
| `export_settings.rs` | Réglages et préréglages d'export (format JSON documenté), résolution des valeurs « de la séquence », taille estimée, validation (fonctions pures, testées) |
| `ai_tasks.rs` | IA locale : modèles, transcription en arrière-plan, VAD, plan de suppression des silences (jamais appliqué ici), recherche dans les transcripts de tous les médias |
| `agent.rs` | Agent : réglages IA (`ai_settings.json` : validation, dictée, MCP), fournisseur et clé API (`keyring`) **en build de développement seulement** (`direct_providers`, une release n'appelle aucun fournisseur), contexte de l'UI, demande à l'agent en tâche de fond avec étapes émises au fil de l'eau (`AgentProgressEvent`), conversations par projet (`conversations/<fnv1a>.json` du dossier de données), fenêtre de l'agent détachée (`detach_agent`, `attach_agent`, `AgentWindowClosed`), journal `logs/agent.jsonl` |
| `ai_jobs.rs` | IA de la v1 (docs/ia/derush-et-effets-v1.md, section IPC) : dérush et effets sur la sélection en tâche de fond par le proxy de crédits (`run_derush`, `propose_effect`, annulation, `DerushProgressEvent`, `AiTaskFinished`), estimations en crédits, `derush_selection`, `rebase_effect` (effet rejoué sur le projet actuel), bibliothèques de l'utilisateur (`library_folders`, `AppHost::library` : fichiers réguliers des dossiers déclarés) ; rien n'est appliqué ici |
| `secrets.rs` | Trousseau du système (session, clés API de dev) : chaque secret lu UNE fois par lancement puis gardé en mémoire, écrit seulement s'il change (sous macOS, chaque accès peut demander une autorisation). Le jeton de droits, signé et vérifié hors ligne, est dans `<données>/entitlement.jwt` (`account.rs`) |
| `voice.rs` | Dictée : micro ouvert par `start_listening`, vumètre (`VoiceLevel`), modèle whisper chargé en parallèle, transcription au `stop_listening`, `cancel_listening` (Échap) ; audio jamais écrit ni envoyé |
| `mcp_server.rs` | Serveur MCP local : lectures signalées à l'UI pour le curseur de l'agent (`McpRead`) ; HTTP sur 127.0.0.1 avec jeton, désactivé par défaut, un client à la fois, propositions envoyées à l'UI (prévisualisation), `mcp.json` pour la passerelle `bobine-mcp`, journal `logs/mcp.jsonl` |
| `ui_config.rs` | Réglages d'affichage de l'utilisateur (`layouts.json`, `shortcuts.json`, `recents.json` : projets récents et nouveautés) dans le dossier de config, écriture atomique |
| `native.rs` | Natif macOS (refonte UI) : menu de la barre des menus décrit par l'UI (`set_native_menu`, reconstruit si sa forme change, sinon états mis à jour sur place ; clic → `NativeMenuAction` vers la fenêtre `main`), thème et fond de fenêtre (`set_window_theme`), fenêtre montrée au premier rendu (`show_main_window`, filet 2 s après le chargement), retour haptique d'aimantation (`snap_feedback`, NSHapticFeedbackManager). Rien sous Windows et Linux |
| `paths.rs` | Dossiers config / données / journaux, rendus des plugins (`<Vidéos>/Bobine/Rendus`) ; `EDITOR_CONFIG_DIR` les isole (`<dossier>/renders` pour les rendus) |
| `extensions.rs`, `boutique d'extensions.rs`, `extension_protocol.rs` | Plugins, thèmes, skills : registre, installation, boutique d'extensions, fichiers servis aux iframes isolées |
| `native_worker.rs`, `plugin_frames.rs` | Programmes natifs des plugins et images décodées pour eux (`media.frames`, `every_frame` : chaque image d'un intervalle `[from, to)`, budget estimé avant décodage) |
| `plugin_encode.rs` | Lot P5 : `media.encode.*`, images RGBA du worker → ProRes 422 `.mov` sans son (`Muxer`, un thread par session), importé par UNE transaction d'origine plugin ; une session par plugin, annulée par `native_worker::stop` |
| `cloud_render.rs` | Rendu cloud des plugins (`cloud.render.*`) : permission `cloud:render` accordée et paquet de la boutique d'extensions, jeton du compte jamais montré au plugin ; plage du clip recopiée sans réencodage, réservée (`POST /gpu/jobs`), envoyée (PUT signé), suivie (3 s), téléchargée dans le dossier des rendus et importée (fichier hostile) par un thread par tâche ; événement `ExtensionCloud` ; annulée par le plugin, à sa désactivation ou désinstallation et à la fermeture de l'app |
| `share.rs` | Partage d'un export par un lien : version web faite sur la machine (`editor_media::web`, phase `Preparing`, refus d'offre et de stockage AVANT un réencodage, fichiers dans `<données>/share-work` supprimés à la fin, à l'abandon et à la fermeture), affiche JPEG (PUT sur `poster_url`), `web_ready` ; sonde la vidéo, ouvre l'envoi (`POST /share/files`, offre, quota et taille refusés tout de suite), envoie les parts de 64 Mo sur des URL signées (lots de 100, renouvelées après 45 min, 3 essais par part, pause reprenable qui garde les parts parties), termine (`/complete`) ; événement `ShareUploadEvent` ; annulé (ou à la fermeture de l'app) par `DELETE …/upload`. lien créé par l'UI juste après l'ouverture de l'envoi (`share_create_link`, 30 jours, §8), version web suivie par `share_web_state` (`GET /share/files/:id`), refus prévus avant un rendu à partager par `share_preflight` (taille estimée, compteurs de `GET /share/files`) ; régler les liens et gérer le stockage se fait sur le site (`share_open_site` ouvre `<origine du site>/dashboard?file=<id>`) |
| `timeline.rs` | Ce que la lecture doit savoir du projet : séquence active, médias, proxys ; séquence temporaire du moniteur source (`Timeline::for_source`, jamais dans le projet) |
| `player.rs` | Thread de rendu : horloge (audio maître), choix des frames, compositing, mesures ; `layer_draw` (calque → compositing, partagé avec l'export) |
| `viewer_webview.rs` | Viewer dessiné par la webview (Linux ou `BOBINE_VIEWER_WEBVIEW=1`) : choix du chemin, boîte d'une image (`Frames`, une image en retard est sautée), protocole `bobine-viewer` tiré par l'UI, mesures du transport (`PlaybackStats.webview`) |
| `playback_quality.rs` | 0.3 : qualité de lecture du viewer (Auto, Pleine, ½, ¼) : taille du compositing en lecture, régulateur d'Auto (baisse après 4 images lentes sur 8, remonte après 3 s fluides, attente doublée si rechute), toujours pleine à l'arrêt ; jamais lue par l'export (testé) ; budget d'image et cadence de dessin selon la fréquence réelle de l'écran (`render_period`, 0.3 ProMotion) |
| `display.rs` | 0.3 ProMotion : fréquence maximale de l'écran de la fenêtre (`NSScreen.maximumFramesPerSecond`, thread principal seulement, `None` ailleurs) ; relue au déplacement de la fenêtre (`Player::set_display_hz`) |
| `graphics_layers.rs` | texte, formes et GIF animés dessinés sur le CPU (`editor-graphics`) par le MÊME code au lecteur et à l'export (redessinés seulement s'ils changent) ; IPC `measure_graphics` (tailles pour le viewer) et `list_fonts` |
| `video_pool.rs` | Un décodeur par clip visible (pré-ouverture 2 s, poignées des transitions comprises), seeks interruptibles, proxy ou original ; : frames horodatées selon la vitesse du clip (`local_at_source`), tolérance d'1 ms commune avec l'export (`FRAME_TOLERANCE`) |
| `frame_cache.rs` | Cache LRU de frames (512 Mo) : frame la plus proche au seek, préchargement à l'arrêt |
| `mixer.rs` | `SequenceMix` : le son de la séquence bloc par bloc (volume animé, mute, solo ; fondus, fondus enchaînés en puissance constante, micro-fondus anti-clic de 3 ms, vitesse sans changer la hauteur par `atempo`), partagé par la lecture (`Mixer` → carte son) et l'export ; tests des critères V4 sur des WAV écrits par le test |
| `media_tasks.rs` | Tâches de fond par média : probe, proxy (MJPEG, ProRes 422 Proxy sous macOS depuis la 0.3 ; un MJPEG déjà en cache reste lu), waveform + loudness, cache sur disque |
| `bench.rs` | Mode bench piloté par variables d'environnement (`just bench [single\|multitrack\|scrub\|sync]`) |
| `bench_render.rs` | Export réduit d'une plage de la séquence active (`export::freeze` + `run`) : proxy du modèle vidéo de Bob (`video_model`) |
| `memory.rs` | RAM totale de l'app et de ses processus webview |
| `logging.rs` | Logs locaux tournants (`tracing`), pas de télémétrie |
| `browser/` | 0.3, panneau Fichiers (accès rapides) : `rules.rs` (pur, testé : racines autorisées canonisées, liens symboliques sortants refusés, chemins réseau refusés, listage, pages, recherche dans les sous-dossiers, réglages `browser.json`, accès rapide qui suit son volume), `volumes.rs` (disques montés par `sysinfo`, identifiant stable : UUID `diskutil` sous macOS, `/dev/disk/by-uuid` sous Linux, numéro de série sous Windows ; surveillés toutes les 2 s → `BrowserPlacesChanged`), `meta.rs` (probe et formes d'onde réduites en cache chemin + taille + date, une lecture de fichier à la fois), `preview.rs` (préécoute sur une sortie cpal à part, volume séparé), `mod.rs` (IPC `browser_*`) |

## Threads

```text
render ──► wgpu (VSync)          clip-video ×N ──► frames ──► render
audio-mix ──► carte son (horloge) media-tasks ──► proxys, analyses (un à la fois)
browser-volumes ──► disques (2 s)  browser-preview ──► sortie son de la préécoute
```

## Configuration

- `tauri.conf.json` : fenêtre **transparente** (`transparent: true`) pour que la vidéo peinte par wgpu soit visible à travers la webview. Sur macOS, `macOSPrivateApi` est requis pour la transparence.
- `tauri.macos.conf.json` : barre de titre en superposition (`titleBarStyle: "Overlay"`, titre masqué, boutons de fenêtre décalés). Il **répète** toute l'entrée de fenêtre de `tauri.conf.json` (les tableaux ne se fusionnent pas) : modifier les deux ensemble.
- `capabilities/default.json` : permissions de la webview (ouverture de fichier, déplacement de la fenêtre par la barre du haut `data-tauri-drag-region`).
- `tauri-plugin-prevent-default` (`lib.rs`) : retire les réflexes de navigateur (recherche, impression, code source, menu contextuel natif…). Ctrl+O et Maj+Tab restent à l'app ; F5 et les outils de développement restent en debug.
- `build.rs` : manifeste Windows embarqué aussi pour les tests (voir le commentaire).
- Cache des médias (proxys, analyses) : `<cache de l'app>/media`, indexé par empreinte de fichier.
- `EDITOR_CONFIG_DIR` (builds debug et mode bench) : config, données et journaux dans `<dossier>/config|data|logs` au lieu des dossiers de l'utilisateur. À utiliser pour toute capture, tout essai ou toute mesure.

## Tester

```sh
cargo test -p bobine   # horloges, mixage, import, cache + régénère ui/src/bindings.ts
just dev
just bench multitrack       # ou single, scrub, sync (voir bench.rs)
```

Images de référence du rendu (T4, `player/reference_render.rs`) : 10 montages types rendus par l'export, comparés au
zéro-copie, au lecteur, à son cache, au proxy et aux PNG de `tests/reference/` (tolérances en tête du fichier). Après un
changement VOULU du rendu : `BOBINE_UPDATE_REFERENCES=1 cargo test -p bobine reference_render`, puis regarder les PNG.

## Profiler

- **Tracy** (CPU, par thread) : `just profile [scénario] [fichier] [secondes]` compile avec la feature `profiling`
  (désactivée par défaut, `tracing-tracy`), lance le mode bench et enregistre `bench/out/profile-<scénario>.tracy`
  avec `tracy-capture`, puis affiche les zones les plus chères (`tracy-csvexport`). Ouvrir le fichier dans
  `tracy-profiler` pour la frise. Le serveur doit avoir le MÊME protocole que le client embarqué : `tracing-tracy`
  0.12 embarque Tracy 0.14.1 (protocole 82), Homebrew installe 0.15.0 (protocole 83, refusé) ; compiler Tracy
  0.14.1 (`capture/` et `profiler/` du dépôt, CMake) ou attendre un `tracy-client-sys` en 0.15. Client
  `ondemand` : rien n'est collecté tant que Tracy n'est pas connecté.
  **Aucune version publiée ne parle le protocole de Tracy 0.15.** Le dernier
  `tracy-client-sys` (0.30.1, 2026-10-20) embarque encore Tracy 0.14.1 (`tracy/common/TracyVersion.hpp`), et
  `tracy-client` 0.19.0 / `tracing-tracy` 0.12.0 (nos versions) sont les dernières ; la mise à jour vers Tracy 0.15
  est la PR ouverte nagisa/rust_tracy_client#171 (Tracy 0.15.0 est sorti le 2026-11-05). Les versions du
  tableau de compatibilité du dépôt amont (README) disent laquelle prendre : dès que `tracy-client-sys` 0.31
  paraît, `cargo update -p tracy-client-sys` suffit (`tracy-client` accepte `>=0.23, <0.31` aujourd'hui, donc
  relever sa borne aussi). D'ici là, la parade reste le Tracy 0.14.1 compilé à part (ou `sample`).
- **Sans Tracy** : `sample <pid> 10` (macOS) sur l'app ou sur les bancs `decode_bench` / `compose_bench` (exemples
  de `editor-media` et `editor-render`) donne la pile la plus chaude.
- Spans (`tracing::trace_span!`, filtrés sans la feature) : `player.frame` (une image de la boucle de rendu),
  `player.advance` / `sync` / `pull` / `upload` / `graphics`, `viewer.render` / `viewer.acquire` (VSync + GPU),
  `compositor.draw` / `blur` / `compose`, `decode.frame` / `decode.convert` (copie GPU → CPU,
  conversion NV12), `mix.block` (un bloc audio), `ipc.get_playhead`, `proxy.generate`.
- **GPU** : Instruments, modèle *Metal System Trace* (macOS), sur le binaire de `just bench` ; Tracy ne voit que le CPU.
- Sans Tracy, `get_stats` (panneau Mesures) donne le temps CPU par image, l'attente de la surface, les images lentes
  et la qualité de lecture en cours.

## Installeurs habillés

`installer/` contient l'habillage des installeurs (sources dans `scripts/installer/`, `just installer-art` les
régénère ; fichiers commités, la CI ne les refait pas) :

- Windows (NSIS, `tauri.conf.json` > `bundle.windows.nsis`) : `sidebar.bmp` (pages Bienvenue et Fin), `header.bmp`
  (en-tête des autres pages, à droite), en BMP 24 bits rendus en 2x ; `hooks.nsh` redéfinit titres et textes des
  pages Bienvenue et Fin en français et en anglais (langue du système). Tauri l'inclut avant les pages : seuls des
  `!define MUI_*` et des `LangString` y vont. Le pied de page (`BrandingText`) est `bundle.copyright`.
- macOS (`tauri.macos.conf.json` > `bundle.macOS.dmg`) : `dmg-background.tiff` (1x et 2x) ; les socles du fond
  sont centrés sur `appPosition` et `applicationFolderPosition` : bouger l'un = bouger l'autre.
