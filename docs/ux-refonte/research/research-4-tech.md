# Bobine : étude technique (état fin 2026)

Date : 19 novembre 2026. Périmètre : trois questions d'architecture, chacune avec une recommandation
chiffrée. Sources : lecture du dépôt (`CLAUDE.md`, `knowledge/01`, `knowledge/10`, README des crates,
`bench/RESULTS.md`, `docs/milestones/V3.md`) et recherches web (liens en fin de section).
Les chiffres marqués « estimé » sont des ordres de grandeur, pas des mesures.

## 0. Ce que dit le dépôt (faits mesurés)

| Élément | Valeur |
| --- | --- |
| UI `ui/src` | 243 fichiers TS/TSX, 44 390 lignes au total : 81 `.tsx` (19 708 lignes), 105 `.ts` hors tests et bindings (15 029 lignes), 56 fichiers de tests (4 210 lignes), `bindings.ts` généré (5 443 lignes), 1 089 lignes de CSS |
| Plus gros composants | `TimelinePanel.tsx` 2 405 lignes, `ExportPanel.tsx` 1 150, `ViewerOverlay.tsx` 1 010, `TextInspector.tsx` 830, `InspectorPanel.tsx` 785 |
| Surface IPC | 91 commandes distinctes appelées depuis l'UI, plus les événements (`ProjectChanged`, `McpProposal`…) |
| Traductions | 1 708 clés dans `fr.json` |
| Rust | ~48 700 lignes dans `crates/` |
| Timeline | déjà dessinée en Canvas 2D (`components/timeline/draw.ts`, test de perf `draw.perf.test.ts`) |
| État UI | stores maison (`useSyncExternalStore`), pas de Zustand ni Redux |
| Texte (V3) | Parley 0.13 + `vello_cpu` 0.4 : 5,4 ms en moyenne, 8,2 ms au pire par image 1080×1920 (spike) ; dans l'app 1,2 ms en moyenne ; +3,4 Mo de binaire ; lecture et export octet pour octet (test sur GPU réel) |
| Décodage matériel | les images VideoToolbox / D3D11 sont recopiées en mémoire CPU (`av_hwframe_transfer_data`, `crates/media/src/ffi.rs:64`) puis renvoyées au GPU |
| Menus | aucun menu natif : `tauri-plugin-prevent-default` coupe même le menu contextuel natif, tous les menus sont en React (Radix) |
| RAM au repos (Windows) | 211 à 580 Mo selon les lancements (mesure instable, à recouper) ; budget macOS 300 Mo, pas encore mesuré sur une version complète |

Contrainte humaine qui pèse sur tout le reste : le développeur vient du web, n'écrit ni Rust ni Swift,
et travaille avec des agents de code. Tout choix qui ajoute un langage ou une deuxième UI à maintenir
coûte double.

---

## 1. Client macOS natif (Swift) contre Tauri amélioré

### Recommandation

**Garder Tauri sur les deux OS. Ne pas écrire de client Swift avant d'avoir des utilisateurs payants
qui se plaignent du « pas assez Mac ».** Investir 3 à 4 semaines dans un « Tauri natif » ciblé
(vibrancy, menus natifs, gestes, flou du viewer dans wgpu). Réévaluer à la fin de V8 avec un critère
précis : si les tests utilisateurs citent l'UI comme frein à l'achat sur Mac, lancer un spike Swift
limité à un écran (Médias ou Export), pas une réécriture.

### Gains réels d'un client Swift, un par un

| Sujet | Tauri aujourd'hui | Tauri amélioré | Swift natif | Gain net du natif |
| --- | --- | --- | --- | --- |
| Vibrancy derrière l'UI | absente | `window-vibrancy` (`apply_vibrancy`, et `apply_liquid_glass` sous macOS 26) ou `tauri-plugin-liquid-glass` derrière une webview transparente : les zones transparentes de la webview montrent le flou du bureau | `NSVisualEffectView` / `NSGlassEffectView` par panneau | faible : le flou « derrière la fenêtre » est accessible depuis Tauri |
| Flou **au-dessus** du contenu GPU (HUD sur le viewer) | impossible en CSS : le `backdrop-filter` de WKWebView ne voit pas les pixels wgpu, qui sont sous la webview | à faire dans wgpu : une passe de flou sur la zone du HUD (le shader de flou existe déjà dans `effects.wgsl`) | `NSVisualEffectView` en `withinWindow` au-dessus du `CAMetalLayer`, gratuit | réel mais étroit, et compensable en 1 semaine dans wgpu |
| Menus | React : pas de barre de menus macOS, pas de recherche dans le menu Aide, pas de raccourcis affichés par le système | API `Menu`/`Submenu`/`PredefinedMenuItem` de Tauri 2, générée depuis le registre d'actions (`ui/src/actions`) ; menus contextuels natifs par `menu.popup()` | NSMenu | nul une fois l'API de Tauri branchée sur le registre |
| Gestes trackpad | le pincement arrive en `wheel` + `ctrlKey`, le défilement inertiel est natif dans WKWebView ; pas de rotation à deux doigts ni de « force click » | idem, plus `gesturestart`/`gesturechange` (événements propres à WebKit) | `NSGestureRecognizer`, `pressureChange` | faible pour un éditeur vidéo (zoom et défilement suffisent) |
| Latence | IPC JSON de Tauri : ~0,1 à 1 ms par appel (estimé), un frame de compositing de la webview au-dessus de wgpu | inchangé ; les poignées du viewer passent déjà par `show_in_viewer` | appels directs, un seul compositeur | perceptible seulement sur le glisser de poignées à 120 Hz ; mesurer avant d'agir |
| Animations | `motion` + CSS, compositées par WebKit (Core Animation dessous) | inchangé | Core Animation et SwiftUI (`spring`, `matchedGeometryEffect`) | faible : WebKit compose déjà via Core Animation |
| Accessibilité | ARIA traduit par WebKit pour VoiceOver, correct pour les formulaires ; la timeline canvas est muette | ajouter un arbre ARIA parallèle pour la timeline (2 semaines, estimé) | `NSAccessibility` à écrire aussi pour une timeline dessinée à la main | nul : le travail difficile (timeline) existe dans les deux cas |
| RAM | processus WebContent de WKWebView : ~80 à 150 Mo (estimé) | inchangé | ~40 à 80 Mo pour une UI AppKit/SwiftUI de cette taille (estimé) | ~70 à 100 Mo gagnés, pour un budget de 300 Mo : utile mais pas décisif |
| Sensation « app Mac » | barre de titre en superposition déjà faite (V0) | vibrancy + menus natifs + sons et retours haptiques du trackpad (`NSHapticFeedbackManager` via une commande Rust `objc2`) | complète | réelle, mais 80 % s'obtient en restant sur Tauri |

### Coût de la migration

Base : ~35 000 lignes de TS/TSX non générées à réécrire, 91 commandes et une dizaine d'événements à
exposer par FFI, 1 708 clés à porter vers les `.xcstrings`, 56 fichiers de tests UI à réécrire en
XCTest.

| Poste | Semaines (1 dev + agents, estimé) |
| --- | --- |
| Couche FFI : crate `editor-ffi` avec UniFFI (proc-macros), callbacks d'événements, boucle de rendu wgpu sur un `CAMetalLayer` fourni par Swift | 3 à 5 |
| Coquille : fenêtre, panneaux dockables (l'arbre de layout est pur et testé, mais l'affichage est à refaire), barre de titre, menus | 4 à 6 |
| Timeline (2 405 lignes, canvas, gestes complexes) en AppKit/Core Graphics ou Metal | 5 à 8 |
| Viewer et poignées (`ViewerOverlay`, `transformGesture`) | 3 à 4 |
| Inspector, Texte, Sous-titres, Effets, Couleur, Mixage, Keyframes, Export, Agent, Accueil, Découverte | 10 à 14 |
| Parité, tests, i18n, accessibilité | 3 à 4 |
| **Total macOS** | **28 à 41 semaines**, soit 7 à 10 mois sans aucune fonction nouvelle |

Risques : élevé. Le développeur n'écrit pas Swift (nouvelle langue, Xcode, signature) ; UniFFI reste
en 0.x (v0.32.0 le 30 juin 2026, l'asynchrone Swift n'est pas encore `Sendable`) ; les types TS
générés par `specta` disparaissent côté Mac, donc deux contrats d'API à garder alignés ; et surtout
**deux UI à faire évoluer pour chaque milestone** si Windows reste sur Tauri (coût de chaque
fonctionnalité d'UI ×1,7 à ×2, estimé).

Choix du pont si un jour on le fait : **UniFFI** (Mozilla, utilisé en production par Firefox et
Matrix), pas `swift-bridge` (un seul mainteneur) ni `cbindgen` à la main (C brut, tout l'`unsafe` pour
nous). Modèle à suivre : Ghostty, cœur en C ABI, GUI Swift (AppKit + SwiftUI) sur macOS, GTK sur Linux.

### Windows ensuite

- **Garder Tauri (WebView2) sous Windows dans tous les cas.** WinUI 3 progresse (Windows App SDK 2.0
  stable le 29 avril 2026, 2.4 en août, poussée de Microsoft à la Build 2026), mais ce serait une
  troisième UI en C# ou C++/WinRT : hors de portée.
- Si un client Swift voit le jour, Windows garde l'UI React actuelle : c'est exactement la situation
  qui double le coût de chaque milestone.

### Ce qu'ont fait d'autres apps

| App | Choix | Ce que ça dit pour Bobine |
| --- | --- | --- |
| Ghostty | cœur Zig (`libghostty`, C ABI), GUI Swift AppKit/SwiftUI sur macOS, GTK4 sur Linux | marche parce que l'UI est minuscule (un terminal) et l'auteur maîtrise Swift |
| Zed (1.0 le 29 avril 2026) | UI maison en Rust (GPUI : Metal, DirectX 11, Vulkan) | ni web ni natif ; port Windows long et douloureux d'après l'équipe ; GPUI hors de Zed reste non officiel |
| Rerun | egui (Rust, mode immédiat), même code en natif et en web | demande d'écrire l'UI en Rust : exclu ici |
| Screen Studio | Electron (selon des traceurs tiers, non confirmé par l'éditeur) | l'app de référence du segment « vidéo pour créateurs » vend très bien avec une UI web |
| Figma, Linear, Descript | Electron, rendu lourd en natif ou WASM | même schéma que Bobine : UI web + moteur natif |
| Final Cut, Resolve | AppKit / Qt, équipes de dizaines de personnes | hors de portée |

Sources :
[Ghostty, architecture](https://ghostty.org/docs/about) ·
[Zed 1.0](https://zed.dev/blog/zed-1-0) ·
[The Register, port Windows de Zed](https://www.theregister.com/2025/08/22/everything_is_different_on_windows/) ·
[UniFFI, bindings Swift](https://mozilla.github.io/uniffi-rs/latest/swift/overview.html) ·
[UniFFI CHANGELOG](https://raw.githubusercontent.com/mozilla/uniffi-rs/main/CHANGELOG.md) ·
[window-vibrancy](https://docs.rs/window-vibrancy/) ·
[tauri-plugin-liquid-glass](https://docs.rs/crate/tauri-plugin-liquid-glass/latest) ·
[Windows App SDK 2.x](https://learn.microsoft.com/en-us/windows/apps/windows-app-sdk/release-notes/windows-app-sdk-2-0) ·
[Build 2026, WinUI](https://www.windowscentral.com/software-apps/microsoft-drives-developers-toward-native-windows-apps-at-build-2026) ·
[Screen Studio, Electron (tiers)](https://desktopinsights.com/apps/screen-studio)

### Plan « Tauri natif » (3 à 4 semaines)

1. Barre de menus macOS générée depuis le registre d'actions (raccourcis, coches, états grisés) et
   menus contextuels natifs par `menu.popup()` (1 semaine).
2. Vibrancy ou Liquid Glass sur la colonne d'icônes, la sidebar agent et l'accueil via `window-vibrancy`
   (fond transparent des panneaux concernés ; jamais sous le viewer, règle `.panel-card` déjà en place)
   (0,5 semaine, risque : API privée selon le plugin, à tester sur macOS 15 et 26).
3. Flou des HUD posés sur le viewer rendu par wgpu (réutilise le flou d'`effects.wgsl`) (1 semaine).
4. Retour haptique du trackpad (aimantation de la timeline) par une commande Rust `objc2` (0,5 semaine).
5. Mesure de la latence poignée → image à 120 Hz ; n'agir que si > 1 image (0,5 semaine).

---

## 2. Texte animé et motion design : moteur web ou moteur Rust

### Recommandation

**Garder le moteur Rust (Parley + Vello CPU) comme seule source de pixels, et l'enrichir.** Le rendu
web ne passe aucun des critères qui comptent pour un éditeur (aperçu = export, vitesse 4K, ordre des
calques et effets). Ce qui rend le web séduisant, c'est la facilité d'écriture : on la récupère en
décrivant les animations de texte comme des **données** (sélecteurs par lettre, mot, ligne, à la
manière des « Text Animators » d'After Effects), éditées en TS et calculées en Rust, comme les
keyframes et les comportements de V5 et V7.

### Comparaison

| Critère | Web (HTML/CSS/WAAPI ou Canvas, capture image par image) | Rust actuel (Parley + Vello CPU) |
| --- | --- | --- |
| Aperçu = export | Mauvais. L'aperçu vivrait dans WKWebView (macOS) ou WebView2 (Windows) et l'export dans un Chromium sans tête (Remotion, HyperFrames) : deux moteurs de texte, crénage, lissage et graisses variables qui diffèrent. Rendre l'export dans la webview système elle-même passe par des captures lentes (`takeSnapshot`, `CapturePreview`) et dépend de l'OS | Excellent et déjà prouvé : test octet pour octet lecture / export, indépendant du GPU |
| Ordre des calques, effets, caméra | Cassé. La webview est AU-DESSUS du rendu wgpu : un texte web ne peut pas passer sous une vidéo, recevoir un flou ou un glitch du pipeline, suivre la caméra 2D ou un parent sans être rastérisé puis renvoyé au GPU, donc sans repasser par une capture | Natif : le texte est une image prémultipliée comme les autres calques (`upload_rgba_premultiplied`) |
| Vitesse d'export 4K | Capture headless : ~50 à 200 ms par image 3840×2160 (estimé ; Remotion ne publie pas de chiffre 4K et conseille JPEG plutôt que PNG), soit 5 à 20 i/s, parallélisable au prix de la RAM | 1080×1920 : 1,2 à 8,2 ms par image. En 4K, ~4 fois plus de pixels pour un titre plein cadre : 5 à 30 ms (estimé), donc 30 à 200 i/s, et un texte inchangé n'est pas redessiné |
| RAM | +300 à 600 Mo par Chromium sans tête (estimé), à ajouter à un budget de 300 Mo ; ou une seconde webview cachée | moteur créé au premier texte, aucune RAM au repos (mesuré au V3) |
| Poids | Chromium sans tête : 150 à 300 Mo, hors budget de l'installeur (< 150 Mo) ; sinon dépendance au navigateur de l'utilisateur | +3,4 Mo (mesuré) |
| Richesse typographique | Très bonne : OpenType, polices variables, `text-shadow`, `background-clip: text`, dégradés, filtres CSS. Contour CSS (`-webkit-text-stroke`) centré, mal fait pour les gros contours | Bonne : Parley gère OpenType, polices variables, bidi ; Vello fait contours, dégradés, ombres et halos par filtres. Manquent : texte sur tracé, flou par lettre (faisable via les effets GPU du calque) |
| Effets d'animation de texte | GSAP SplitText (gratuit depuis le rachat par Webflow), WAAPI : très riche et très connu | Déjà : révélation par mot ou lettre, pop, glisse, machine à écrire, karaoké. Manquent : sélecteurs par ligne, décalage aléatoire, flou, rotation par lettre, « vague » |
| Facilité pour un dev web | Excellente | Faible en Rust, mais l'ajout d'un effet = une fonction pure `effect_look(p)` de 20 à 40 lignes, que les agents écrivent sans difficulté ; les préréglages restent du JSON |
| Licence | Remotion : gratuit jusqu'à 3 personnes, ensuite licence entreprise (25 $ par siège et par mois, minimum 100 $ par mois) ; HyperFrames (HeyGen, Apache-2.0, avril 2026, v0.7) ; Motion Canvas sans activité depuis début 2025 | MIT / Apache, aucun coût |
| Maturité fin 2026 | Remotion v4 mature, rendu client (`@remotion/web-renderer`, WebCodecs) récent, sans multithreading, Safari 26 minimum ; HyperFrames jeune | Parley 0.x et Vello CPU 0.x, mais mécanismes stables et figés par nos tests |

### Coût

| Option | Semaines (estimé) | Risque |
| --- | --- | --- |
| Rendu web du texte (webview offscreen ou Chromium, synchronisation du temps, passage en texture wgpu, préréglages en CSS) | 8 à 12, plus un double chemin à maintenir pour toujours | élevé : déterminisme perdu, budget RAM et poids dépassés |
| Animateurs de texte en Rust : sélecteurs lettre / mot / ligne avec plage, décalage, ordre (aléatoire à graine fixe), propriétés (opacité, position, échelle, rotation, flou, couleur), éditeur TS dans l'onglet Animation | 4 à 6 | faible : même modèle que `UnitLook` et `effect_look` |
| Lottie en import (`velato`) | 2 à 3 | moyen : `velato` dessine dans une scène `vello` (GPU), pas `vello_cpu` ; il faut soit un adaptateur de scène, soit Vello GPU pour ce seul cas. Velato 0.8 en décembre 2025, 0.11 publiée depuis, encore 0.x |
| Rive (`.riv`) en import | 4 à 6 | moyen à élevé : runtime C++ (`rive-runtime`, très actif) et binding Rust officiel `rive-rs` sur Vello, peu documenté |

### Ce que le web peut quand même apporter (sans rendre de pixels)

- **Aperçus de préréglages** dans l'UI en CSS, comme `CaptionStylePreview`, avec la règle déjà écrite :
  « le viewer fait foi ». Mieux : vignettes animées rendues par le moteur Rust (quelques images en
  basse résolution, mises en cache).
- **Import de compositions HyperFrames ou Remotion** comme média : l'utilisateur (ou l'agent via MCP)
  rend une composition HTML en ProRes 4444 avec alpha hors de l'app, puis l'importe. Coût quasi nul,
  zéro dépendance. Idée pour `IDEAS.md`, pas pour un milestone.

Sources :
[Remotion, performances](https://www.remotion.dev/docs/performance) ·
[Remotion, rendu côté client](https://www.remotion.dev/docs/client-side-rendering/) ·
[Remotion, licence](https://www.remotion.dev/docs/license/pricing) ·
[HyperFrames (analyse)](https://silenceper.com/en/article/2026-05-02-hyperframes-html-video-rendering/) ·
[Revideo](https://github.com/redotvideo/revideo) ·
[Motion Canvas (activité)](https://awesome.ecosyste.ms/projects/github.com%2Fmotion-canvas%2Fmotion-canvas) ·
[Velato](https://github.com/linebender/velato) ·
[Linebender, décembre 2025 (Velato 0.8)](https://linebender.org/blog/tmil-24/) ·
[Rive C++ runtime](https://rive.app/docs/runtimes/cpp/overview) ·
[rive-bevy (Rust)](https://github.com/rive-app/rive-bevy)

---

## 3. Autres briques

Légende maturité : **stable** (1.x ou usage large en production), **beta**, **jeune**.

| Brique | État fin 2026 | Recommandation | Gain attendu | Coût | Risque |
| --- | --- | --- | --- | --- | --- |
| **Vello GPU** (`vello_hybrid`, renommé `vello_gpu`) | beta (avril 2026, sparse strips 0.0.7) ; masques, graphes de filtres complexes et certains modes de fusion **paniquent** encore ; Vello classique 0.8 (mars 2026) | **Attendre.** Ombres et halos du texte passent par des filtres : bloquant. Re-spike quand `vello_gpu` gère les filtres, au plus tôt mi-2027. Le CPU reste la référence de l'export | ×3 à ×10 sur le dessin du texte (estimé) | 2 à 3 semaines | élevé aujourd'hui : panique, pixels qui varient selon le GPU |
| **Cache par unité de texte** (alternative à Vello GPU) | technique, pas une brique | **Faire avant Vello GPU** : rastériser chaque mot ou lettre une fois, puis animer opacité, position, échelle et rotation sur le GPU (matrices 4×4 déjà là). Seuls les changements de forme (contour animé, couleur karaoké) redessinent | pop, glisse et fondus passent de 5 à 8 ms à < 1 ms par image | 2 à 3 semaines | faible ; garder le chemin CPU complet pour l'export si les pixels diffèrent (test existant) |
| **Zéro copie VideoToolbox → wgpu** | `CVPixelBuffer` → `IOSurface` → `MTLTexture` → texture wgpu via `wgpu-hal` (interop, `unsafe`) | **Spike si la machine modeste perd des images en 4K.** Aujourd'hui chaque image matérielle descend en RAM (`av_hwframe_transfer_data`) : 12 Mo par image NV12 4K, ~750 Mo/s à 60 i/s | CPU et bande passante mémoire libérés, RAM du cache de frames réduite | 2 à 4 semaines (macOS), autant pour D3D11 sous Windows | moyen : `unsafe` à isoler dans un module d'interop, comme le veut `CLAUDE.md` |
| **AVFoundation à la place de FFmpeg** | stable mais macOS seul | **Non.** FFmpeg utilise déjà VideoToolbox pour décoder et encoder ; garder un seul chemin pour 3 OS | ProRes RAW, métadonnées HDR plus fines | 6 semaines et plus | élevé (double chemin) |
| **Timeline en WebGPU** | WebGPU actif dans Safari 26 et WebView2 | **Non.** Canvas 2D suffit (test de perf en place). Si besoin : `OffscreenCanvas` dans un worker, puis seulement WebGPU | marginal | 3 à 5 semaines | moyen (WebGPU dans WKWebView encore jeune) |
| **Animation de l'UI** | `motion` (déjà en dépendance) + CSS `@starting-style`, View Transitions (Safari 18+, WebView2) | **Garder.** Utiliser View Transitions pour les changements de layout de travail | cohérence | 0 | nul |
| **Gestion d'état** | stores maison sur `useSyncExternalStore` | **Garder.** Aucun gain mesurable à passer à Zustand, Jotai ou aux signals ; ajouter des sélecteurs fins là où le profiler montre des rendus en trop | aucun | 0 | nul |
| **Rive pour les micro-interactions** | runtime web WASM, éditeur Rive payant pour les équipes | **Non pour l'UI courante** (CSS + `motion` suffisent, tokens `--dur-*` déjà en place). Envisageable pour le logo animé ou une mascotte d'onboarding | faible | 1 semaine + licence éditeur | faible |
| **Transcription : Apple SpeechAnalyzer** (macOS 26, `SpeechTranscriber`) | stable, gratuit, aucun modèle à télécharger ; ~2 fois plus rapide que whisper-small à précision comparable (Argmax, M4) ; moins de langues ; Apple Silicon et macOS 26 seulement | **Essayer pour la dictée sous macOS 26** (petite lib Swift appelée depuis Rust par `swift-rs`), garder whisper.cpp pour la transcription des médias (DTW réglé, mots recalés à 99,9 %, 3 OS) | dictée plus rapide, pas de modèle | 1 à 2 semaines | moyen (Swift dans la chaîne de build) |
| **whisper.cpp + encodeur Core ML** | intégré à whisper.cpp (`WHISPER_COREML`), encodeur sur le Neural Engine ; gains annoncés de 15 à 20 % à ×3 selon les sources, non vérifiés ; long temps de première compilation du modèle | **Mesurer** avec `local_models` avant d'adopter | transcription plus rapide sur Mac | 1 semaine | faible (désactivable) |
| **WhisperKit / Parakeet (Core ML)** | WhisperKit (Argmax, Swift) mature ; benchmarks publics contradictoires | **Non** : Swift seulement, et le gain sur whisper.cpp Metal n'est pas démontré | incertain | 2 à 3 semaines | moyen |
| **MLX pour un LLM local** | MLX (Apple) mature en Python et Swift, bindings Rust communautaires | **Pas avant V8** : l'agent passe par le MCP et, bientôt, des crédits. À regarder si un mode « agent hors ligne » entre dans les briefs | agent sans réseau | 3 à 5 semaines | moyen |
| **ScreenCaptureKit** (enregistrement d'écran façon Screen Studio) | stable sous macOS, bindings Rust communautaires | **Hors briefs → `IDEAS.md`.** Fonction à fort potentiel commercial pour le public créateur | nouveau marché | 4 à 8 semaines | moyen |

Sources :
[vello_gpu (docs.rs)](https://docs.rs/vello_gpu) ·
[Linebender, 2026 T1](https://linebender.org/blog/tmil-25/) ·
[vello_hybrid (lib.rs)](https://lib.rs/crates/vello_hybrid) ·
[Argmax, Apple SpeechAnalyzer](https://www.argmaxinc.com/blog/apple-and-argmax) ·
[MacRumors, SpeechAnalyzer contre Whisper](https://macrumors.com/2025/06/18/apple-transcription-api-faster-than-whisper) ·
[Comparatif Whisper sur Apple Silicon](https://www.promptquorum.com/local-llms/apple-silicon-whisper-metal-benchmark) ·
[mac-whisper-speedtest](https://github.com/anvanvan/mac-whisper-speedtest)

---

## Synthèse : ordre conseillé

1. **Tauri natif** (3 à 4 semaines) : menus natifs depuis le registre, vibrancy, flou des HUD dans wgpu,
   retour haptique. Pas de client Swift avant la fin de V8 et des retours d'utilisateurs payants.
2. **Animateurs de texte en Rust** (4 à 6 semaines) + **cache par unité** (2 à 3 semaines). Pas de
   rendu web des pixels. Lottie quand Vello GPU sera prêt (filtres), au plus tôt mi-2027.
3. **Spikes ciblés, mesurés avant adoption** : zéro copie VideoToolbox → wgpu (si la machine modeste
   décroche en 4K), SpeechAnalyzer pour la dictée sous macOS 26, Core ML pour l'encodeur whisper.
   Le reste (WebGPU pour la timeline, Rive, nouvelle gestion d'état, AVFoundation) ne vaut pas son coût.

Limites de l'étude : aucun chiffre de latence ni de RAM n'a été mesuré pour cette étude ; les vitesses
de capture web en 4K et les gains de Core ML sont des estimations ou des sources secondaires, à
confirmer par un spike d'une journée chacun avant toute décision.
