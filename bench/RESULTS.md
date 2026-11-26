# Résultats des mesures

Budgets et méthode : [knowledge/01-architecture.md](../knowledge/01-architecture.md#budgets-de-légèreté).
Mise à jour à chaque milestone. Mesures brutes : `bench/out/*.json` (hors git), produites par `just bench`.

## Machines de référence

| Id | Machine | CPU | GPU | RAM | OS |
| --- | --- | --- | --- | --- | --- |
| `win-nv` | PC Windows de dev | AMD Ryzen 5 7600X (6 cœurs) | NVIDIA GeForce RTX 3060 Ti (+ iGPU AMD Radeon) | 31 Go | Windows 11 Home 10.0.26200 |
| `mac-as` | Mac Apple Silicon de dev | Apple M1 Pro | M1 Pro (intégré) | 16 Go | macOS 26.5.1 |
| `linux` | PC Linux prêté (M0, M2, M7) | à compléter | | | |
| `modeste` | Machine modeste pour la démo M7 (Mac M1 8 Go ou iGPU) | à trouver | | | |

## 0.3 performance

### Latence d'une modification du son pendant la lecture (`mac-as`, 2026-11-25)

Banc `edit_latency_on_this_machine` (`crates/app/src/mixer.rs`, ignoré, carte son réelle) :
`cargo test -p editor-app --release --lib -- --ignored --nocapture edit_latency`. Un sinus de 30 s en lecture, 20
modifications (volume de piste ±12 dB) à 250 ms d'intervalle ; délai = attente du remix + son encore devant dans la file
+ latence de sortie mesurée par cpal (26,4 ms, 44,1 kHz, tampon par défaut de la carte). Chemin du mixeur seulement :
dispatch et publication (< 16 ms, `just bench-dispatch`) non comptés.

| | File de la carte en lecture | Modification entendue après (moyenne / pire) | Sous-alimentations (20 modifications) |
| --- | --- | --- | --- |
| Avant (file de 0,5 s jouée jusqu'au bout) | 506 ms | 533 / 549 ms | 0 |
| File retirée au-delà de 50 ms, décodeurs rouverts | 207 ms | 76 / 78 ms | 8 (réouverture d'un WAV : 27 à 40 ms) |
| **Après** (décodeurs gardés et déplacés) | 203 ms | **76 / 78 ms** | **0** |

Le curseur de volume et ceux du ducking font aussi entendre la valeur pendant le glissement (`show_in_viewer`), au lieu
d'attendre le relâchement. Non mesuré : avec des pistes baissées sous la voix (préroulé du ducking à chaque remix),
avec des AAC / MP3 longs, sous Windows et Linux.

### Zéro-copie VideoToolbox → Metal (`mac-as`, 2026-11-24)

Banc `video_path_bench` (`crates/render/examples`) : décodage VideoToolbox, envoi au GPU, compositing 1280×720
et attente du GPU, image par image, sans limite de cadence. « Avant » = `--cpu` (copie GPU → CPU des plans
puis `write_texture`, chemin inchangé), « après » = zéro-copie. Même binaire, passages alternés.

**Conditions défavorables** : machine saturée par d'autres compilations (charge moyenne 110 à 260 sur
8 cœurs), profil `dev` (opt-level 2 pour médias, rendu et dépendances ; la compilation `release` n'a pas abouti en
une heure sous cette charge). Les valeurs absolues sont donc basses et bruitées ; les rapports avant / après, mesurés
côte à côte, sont nets et constants. À refaire au calme en `release` (et `just bench` dans l'app).

| Source (4K) | Pistes | Avant (images/s) | Après (images/s) | Envoi GPU / image avant → après | RSS du banc avant → après |
| --- | --- | --- | --- | --- | --- |
| H.264 8 bits 30 i/s | 1 | 21,6 à 22,3 | 64,6 à 66,8 | 10,2 ms → 0,1 ms | 110-121 → 59-62 Mo |
| H.264 8 bits 30 i/s | 3 | 7,4 | 26,5 | 33,4 ms → 0,4 ms | 255 → 59 Mo |
| HEVC 10 bits HLG (iPhone) | 1 | 13,8 | 115,5 | 21,7 ms → 0,1 ms | 205 → 78 Mo |
| HEVC 10 bits HLG (iPhone) | 3 | 2,9 | 49,7 | 110,5 ms → 0,3 ms | 465 → 142 Mo |

- Le « décodage » par image baisse aussi (25 → 12 ms en H.264, 39 → 5 ms en HEVC 10 bits) : il incluait le
  transfert `av_hwframe_transfer_data` et la recopie en plans compacts (deux copies de 12 à 24 Mo par image 4K).
- Le rendu + attente baisse (8,8 → 2,4 ms) : plus de `write_texture` de 12 à 24 Mo à attendre dans la file du GPU.
- Pixels composés identiques à l'octet entre les deux chemins, 8 et 10 bits (`tests/zero_copy_render.rs`).
- Lecteur : le cache de frames garde au plus 8 images GPU (`MAX_GPU_FRAMES`, ≈ 100 Mo en 4K) au lieu de remplir
  ses 512 Mo de copies CPU d'originaux 4K : RAM de lecture attendue nettement plus basse, à mesurer dans l'app
  (`just bench`, `BOBINE_ZERO_COPY=0` pour l'avant). CPU et RAM de l'app au repos et en lecture : non mesurés ici
  (machine partagée, app non lancée).

### Effets fusionnés en une passe (2026-11-24)

Banc `compose_bench … effets` (`crates/render/examples`) : calques 4K NV12 envoyés une fois, chacun avec 4 effets
« par pixel » (correction, LUT 17³, vignette, grain), composés dans un cadre 3840×2160 ; **temps GPU médian** par
horodatage (deux passes vides autour du compositing ; le temps mur était inexploitable, machine chargée par d'autres
compilations, charge 10 à 20). Même binaire, « par effet » = `set_effect_fusion(false)`, mesures alternées.
`mac-as` (M1 Pro), release.

| Cas | Une passe par effet | Fusionnés | Gain |
| --- | --- | --- | --- |
| 1 calque 4K, composition 3840×2160 | 6,50 à 6,60 ms | 5,48 à 5,59 ms | −1,0 ms (−15 %) |
| 3 calques 4K, composition 3840×2160 | 10,96 à 10,97 ms | 9,14 à 9,16 ms | −1,8 ms (−17 %) |
| 1 calque 4K, composition ½ (1920×1080) | 2,96 ms | 2,81 ms | −5 % |

- Premier essai avec un point d'entrée générique (boucle sur les effets + `switch`) : **plus lent** que les passes
  séparées (6,8 contre 6,1 ms). Shader écrit pour chaque suite d'effets (`fused_source`) : gain ci-dessus.
- Les effets eux-mêmes (calcul) dominent ; la fusion économise une lecture et une écriture de texture 4K
  `Rgba16Float` (66 Mo) par effet fusionné.
- Pixels : identiques à l'octet à une passe par effet (paires et piles de 5 effets avec une netteté au milieu, 8 et
  16 bits, `fused_pixel_effects_give_the_same_bytes_*`), et les passes simples réécrites donnent les mêmes octets que
  l'ancien shader (empreintes des 46 préréglages comparées avant / après). Sans imiter l'arrondi d'écriture en
  demi-flottant (vers zéro sur Apple), l'écart montait à 9 niveaux (clé chroma après une correction).
- Non mesuré : Windows et Linux (arrondi au plus proche attendu, sondé au premier usage), lecture dans l'app.

### Rendu en arrière-plan (2026-11-24)

`cargo test -p editor-app --release --lib render_cache_bench -- --ignored --nocapture` : clip 4K30 H.264
(`test-4k30-h264.mp4`) avec flou gaussien fort (rayon 40), lueur douce, correction « cinéma », netteté ; un morceau de
2 s (60 images). Chaque mesure passe par `ExportFrames` + `OffscreenRenderer` et **relit l'image 4K** (33 Mo) : ce sont
des temps du chemin de l'export, pas du viewer (qui ne relit rien). `mac-as`, release, machine chargée (charge ~30).

| Mesure | ms par image |
| --- | --- |
| Recomposé à chaque image (décodage de l'original + 4 effets 4K) | 45,9 |
| Lu depuis le morceau rendu (décodage VideoToolbox + un calque sans effet) | 16,6 (2,8× moins) |
| Rendu du morceau en tâche de fond (`h264_videotoolbox`) | 47,1 (soit 0,6× le temps réel à 30 i/s) |

- Taille : 0,5 Mo pour 2 s de cette image très floue (débit variable visé 75 Mb/s en 4K30, très en dessous sur une image
  lisse) ; à mesurer sur une image détaillée.
- Fidélité : un morceau rendu (1080p60, correction + vignette) contient les images de l'export au même instant, écart
  moyen de luma < 3 niveaux sur trois images testées (`a_rendered_chunk_holds_the_export_frames_of_its_span`).
- Non mesuré : lecture dans l'app (images perdues avant / après sur une zone lourde), Windows et Linux.

### Zéro-copie à l'export (2026-11-24)

Tests `export_stages_4k` et `export_speed_4k` (`crates/app/src/export.rs`, `--ignored --nocapture`) : source 4K
(`test-4k30-h264.mp4`, ou `BOBINE_BENCH_MEDIA=test-iphone-hevc10-hlg.mov`), 150 images pour les étapes, 8 s d'export
complet vers 3840×2160 (`h264_videotoolbox`). « Avant » = `BOBINE_ZERO_COPY=0`, passages alternés, même binaire.
`mac-as` (M1 Pro), **profil `test` (dev, opt-level 2 pour les dépendances), machine très chargée (charge moyenne 33 à 45
sur 10 cœurs)** : valeurs absolues pessimistes et bruitées, rapports avant / après constants d'un passage à l'autre. À
refaire en release au calme.

| Étape par image (4K) | Avant | Après |
| --- | --- | --- |
| H.264 8 bits : décodage + envoi au GPU | 34 à 45 ms | 12 à 15 ms |
| H.264 8 bits : compositing + relecture 4K | 10 à 15 ms | 7 à 11 ms |
| HEVC 10 bits HLG (rendu 16 bits) : décodage + envoi | 72 à 78 ms | 6 ms |
| HEVC 10 bits HLG : compositing + relecture | 19 ms | 9 à 11 ms |

- Avant l'encodage : H.264 52 → 20 ms par image (2,6×), HEVC 10 bits 91 → 17 ms (5×). Plus de copie GPU → CPU des plans
  ni de `write_texture` de 12 à 24 Mo par image, et pas de plans compacts gardés en mémoire.
- **Export complet : pas de gain mesurable** (H.264 4K → 4K : 15 à 19 i/s dans les deux cas, bruit de ±20 % avec la charge ;
  HEVC 10 bits : 6,5 à 13 i/s avant, 10 à 13 i/s après). L'étage limitant est l'encodage : conversion RGBA → YUV et
  encodeur dans le thread du muxeur (la file courte de 3 images fait attendre le rendu). Le zéro-copie y libère du CPU et de la
  mémoire (pas de pic de plans CPU, 4K 10 bits) mais l'export n'ira pas plus vite tant que la conversion RGBA → YUV n'est
  pas déplacée sur le GPU (piste suivante).
- Octets identiques au chemin CPU : 8 bits (H.264) et 10 bits (HEVC HLG, rendu 16 bits), cinq instants dont un saut
  (`export_zero_copy_composes_the_same_bytes_as_the_cpu_path`).
- Bogue corrigé en chemin : le rendu hors écran 16 bits (export 10 bits) sortait une image nulle sous Metal
  (`Rgba16Unorm` refusé comme cible de rendu sans `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`).

### Cache de rendu : taille, HDR (2026-11-24)

- Un morceau d'une source HEVC 10 bits HLG est rendu en HEVC Main 10 VideoToolbox par le rendu 16 bits, relu en P010 ;
  écart de luma moyen avec l'export 16 bits au même instant < 3 niveaux sur 3 images
  (`a_hlg_source_is_cached_in_ten_bits_and_reads_back_as_the_export_frames`).
- Limite 20 Go par défaut, éviction du moins récemment utilisé, ménage au démarrage : tests sur fichiers creux
  (`a_new_limit_evicts_the_oldest_chunks_and_is_remembered`), aucune mesure de coût (un `readdir` par éviction).

### CPU (suivi, masques, analyse d'image)

Décision du 2026-11-24 : performance maximale. Chemins chauds du CPU accélérés **sans changer les résultats** : boucles
réécrites pour l'auto-vectorisation (tranches de même longueur, pas de bornes vérifiées dans la boucle interne, cas
intérieur séparé du bord) et `rayon` pour le parallélisme de données. Pas de `wide` : l'auto-vectorisation a suffi, rien
à portabiliser à la main. Pas d'`unsafe`, pas de `std::simd`.

Déterminisme : chaque élément (ligne, point, tirage RANSAC) garde exactement son ordre de calcul flottant et les
résultats sont rassemblés dans l'ordre (`collect`), jamais de réduction flottante à ordre variable. Les tirages RANSAC
sortent tous du même générateur dans le même ordre, seule leur évaluation est répartie (paquets de 32, même règle d'arrêt
relue dans l'ordre). Preuve : une empreinte (hachage des bits du résultat) est identique avant et après pour chaque
mesure ci-dessous, et les tests existants passent sans toucher à leurs tolérances.

Mesure : `cargo test -p editor-tracking --release cpu_bench -- --ignored --nocapture` (images de synthèse 960 × 540, 300 points,
minimum de 15 répétitions), `cargo test -p editor-graphics --release cpu_bench -- --ignored --nocapture` (calque 4K, masque
à 2048 px), `cargo test -p editor-app --release cpu_bench -- --ignored --nocapture` (réduction d'une image 4K décodée).
Machine : `mac-as` (M1 Pro, 8 cœurs de performance + 2 d'efficacité).

**Réserve importante** : ces chiffres ont été pris pendant que d'autres compilations saturaient la machine (charge système de
100 à 220 sur 10 cœurs). Ils sont donc **pessimistes** pour le parallélisme (chaque fil ne reçoit qu'une fraction d'un cœur),
et bruités (minimum de plusieurs passes). À refaire sur une machine au repos avant de s'en servir comme budget.

| Cible | Avant | Après | Gain | Technique |
| --- | --- | --- | --- | --- |
| Détection FAST-9 (image 960 × 540) | 72 ms | 12 ms | 6× | masques de bits sur les 16 pixels du cercle (9 contigus par décalages), plus de `clamp` par pixel, lignes en parallèle |
| LK, 300 points (un sens) | 19 ms | 6,6 ms | 2,9× | un point par tâche (`track_points`), lecture bilinéaire sans `clamp` à l'intérieur, base de la fenêtre calculée une fois |
| LK, 20 points | 1,1 ms | 0,7 ms | 1,5× | idem (tâches de 8 points au moins) |
| Pyramide (960 × 540, 4 niveaux) | 18,6 ms | 13,1 ms | 1,4× | flou 5 × 5 et gradients sur des tranches de lignes, lignes en parallèle |
| Coins de Shi-Tomasi (`good_features`) | 16,1 ms | 12,9 ms | 1,25× | fenêtre lue par tranches, lignes en parallèle, tri par grille d'espacement |
| RANSAC homographie (500 corresp., 2 000 tirages) | 1,5 ms | 0,97 ms | 1,5× | tirages évalués par paquets en parallèle (SVD 9 × 9 chacun) |
| RANSAC similitude | 0,1 ms | 0,1 ms | aucun | ajustement trop court : laissé séquentiel |
| Estimateur de mouvement (`MotionEstimator`, par image) | 98 ms | 73 ms | 1,3× | somme des précédents |
| Pistes du décor (`FeatureTracker`, par image) | 87 ms | 68 ms | 1,3× | somme des précédents |
| Contour progressif d'un masque (3 flous de boîte, calque 2048 × 1152) | 560 à 620 ms | 80 à 105 ms | environ 6× | passe verticale par lignes entières (accès contigus au lieu d'un saut de `w` flottants par pas), passe horizontale en lignes parallèles ; flottants identiques bit à bit (test) |
| Réduction 4K → 960 en niveaux de gris (`to_gray`, suivi) | 15,4 ms | 5 à 7 ms | 2 à 3× | une ligne de sortie par tâche, sommes entières par colonne |

Rien donné : conversion `u8` → `f32` de `Plane::from_frame` (déjà vectorisée), analyse audio (crêtes des vumètres : un bloc de
quelques milliers d'échantillons par appel, négligeable ; formes d'onde et loudness : le temps est celui du décodage et de
`ebur128` côté FFmpeg, pas une boucle scalaire de Rust), rastérisation Vello CPU du masque (22 à 33 ms, bibliothèque
externe, hors périmètre), `stabilizer.rs` (n'est qu'un enchaînement d'appels aux fonctions ci-dessus). Les mesures « avant »
de `to_gray` et du contour progressif viennent des anciennes fonctions gardées dans les tests comme référence d'égalité.
### Qualité de lecture, proxys ProRes, profilage

Mesuré le 2026-11-24 sur `mac-as`, build release, FFmpeg 9 de Homebrew. Machine chargée par d'autres compilations
pendant les mesures (chiffres prudents). Session macOS verrouillée pendant la mesure : l'app en mode bench ne démarre
pas (l'UI attend `requestAnimationFrame`, que macOS ne déclenche pas écran verrouillé), donc les chiffres viennent des
bancs sans fenêtre (`compose_bench`, `decode_bench`, `proxy_bench`). Les lectures `just bench` en 4K60 et 1080p120
(images perdues, Pleine contre Auto) restent à faire session ouverte (commandes plus bas).

**Postes les plus chers d'une lecture 4K** (3 calques 4K, viewer plein écran Retina 2880×1620) :

| Poste (thread) | Coût par image | Budget 60 i/s : 16,7 ms ; 120 i/s : 8,3 ms |
| --- | --- | --- |
| Envoi des frames CPU → GPU (`upload_yuv`, rendu) | 4,5 ms par calque 4K NV12 (13,6 ms pour 3) | dépasse à lui seul le budget 120 i/s dès 2 calques |
| Décodage matériel H.264 4K (`clip-video`) | 10,9 ms d'attente VideoToolbox, 3,8 ms de CPU (copie GPU → CPU `transfer_to_cpu` + `copy_plane`) | 92 i/s par décodeur en 4K60 |
| Décodage matériel H.264 1080p120 | 5,3 ms, 1,7 ms de CPU | 188 i/s |
| Compositing seul (3 calques, sans effets) | 1,6 ms en Pleine, 0,6 ms en ½, 0,5 ms en ¼ | |

Conclusion : la qualité de lecture réduite ne gagne que ~1 ms par image sur des calques sans effets ; le vrai coût
est la copie des frames (GPU → CPU au décodage, CPU → GPU à l'envoi), visée par le lot zéro-copie VideoToolbox → Metal.
Les effets sont rendus à la taille de la SOURCE, pas du cadre composé : ½ et ¼ ne les allègent pas encore (lot
« effets fusionnés »).

**Qualité de lecture** (`compose_bench`, cadre 2880×1620, frames renvoyées à chaque image comme en lecture) :

| Qualité | Composition | 3 calques 4K | 1 calque 4K (cadre 1600×900) |
| --- | --- | --- | --- |
| Pleine | 2880×1620 | 22,5 ms | 9,7 ms |
| ½ | 1440×810 | 21,8 ms | 9,3 ms |
| ¼ | 720×405 | 20,8 ms | 9,9 ms |

**Proxys** (source `test-4k30-h264.mp4`, 2 min, proxy 1280×720, 3 600 images) :

| Mesure | MJPEG (avant, toutes plateformes) | ProRes 422 Proxy `prores_videotoolbox` (macOS, après) | ProRes `prores_ks` (repli) |
| --- | --- | --- | --- |
| Génération | 92 s (60 s de CPU) | **55 s (29 s de CPU)** | 193 s (342 s de CPU) |
| Taille | 203 Mo | 218 Mo | 211 Mo |
| Décodage, débit | 564 i/s (logiciel) | 230 i/s (VideoToolbox, 3 600 / 3 600 images sorties du GPU) | 863 i/s en logiciel multi-thread |
| Décodage, CPU par image | 1,8 ms | 2,3 ms | 4,1 ms |

FFmpeg passe bien par VideoToolbox pour le ProRes (`decoded_on_gpu` vrai sur chaque image). Mais VideoToolbox
rend du 4:2:2 10 bits (P210) : la copie vers le CPU puis la conversion en NV12 par swscale coûtent plus que le
décodage MJPEG logiciel. Le gain viendra avec le zéro-copie (textures Metal) ou une sortie NV12 demandée à VideoToolbox.
Les deux codecs sont intra-image : un seek décode une image. Plage limitée lue dans le proxy ProRes (testé),
dernière image gardée (durée des paquets posée, testé).

**Lectures dans l'app, à mesurer session ouverte** (`EDITOR_BENCH_QUALITY=full|auto`, `EDITOR_BENCH_PROXIES=wait`) :

```sh
EDITOR_BENCH_QUALITY=full just bench single bench/media/test-4k60-h264.mp4 30
EDITOR_BENCH_QUALITY=auto just bench single bench/media/test-4k60-h264.mp4 30
EDITOR_BENCH_QUALITY=full just bench single bench/media/test-1080p120-h264.mp4 30
EDITOR_BENCH_QUALITY=auto just bench single bench/media/test-1080p120-h264.mp4 30
```

Le rapport donne `slow_frames`, `dropped_frames`, `late_frames`, `frame_cpu_ms_avg` / `frame_budget_ms`,
`acquire_ms_avg`, `render_scale` et `scale_changes`. Le viewer présente à la VSync (`PresentMode::AutoVsync`,
une image d'avance) : une séquence 120 i/s sur l'écran à 60 Hz montre une image sur deux (ProMotion : section
suivante).

### ProMotion (120 Hz) et zéro-copie des proxys ProRes (`mac-as`, 2026-11-24)

**Zéro-copie 4:2:2.** VideoToolbox rend le ProRes 422 Proxy en 4:2:2 10 bits biplanaire (plan UV en demi-largeur et
PLEINE hauteur). Le shader échantillonne le plan UV en coordonnées normalisées : il lit donc le 4:2:2 tel quel, sans
changement de shader ni du compositor (seuls `MacSurface::layout` et la taille mémoire changent côté média). Le lecteur
l'active déjà pour les proxys (`VideoFile.hardware`).

Banc `video_path_bench` sur le proxy ProRes 720p de `test-4k30-h264.mp4` (`proxy_bench` : 78 s de
génération ici contre 55 s plus haut, machine chargée), profil `dev`, passages alternés, 600 images, une seule file d'attente de
décodage (le lecteur décode chaque clip sur son fil) :

| Pistes | Avant (`--cpu`) | Après (zéro-copie) | Décodage / image | Envoi GPU / image | CPU du banc | RSS |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 81 à 83 i/s | **198 à 203 i/s** | 9,8 → 3,2 ms | 0,7 → 0,05 ms | 73 % → 32 % d'un cœur | 55 → 47-51 Mo |
| 3 | 42 i/s | **85 i/s** | 20,0 → 9,1 ms | 1,3 → 0,2 ms | 60 % → 26 % | 71 → 49 Mo |

Pour mémoire, le MJPEG (ancien proxy, logiciel, mêmes conditions, chemin CPU) fait 303 à 311 i/s en 1 piste (CPU 76 %) et
126 i/s en 3 pistes : en débit de décodage séquentiel le MJPEG reste devant le ProRes zéro-copie (VideoToolbox attend
~3 ms par image), mais le ProRes consomme moins de la moitié du CPU et se génère en 55 s au lieu de 92 s. Les deux
dépassent 120 i/s en une piste ; en lecture réelle les décodeurs tournent en parallèle, à mesurer dans l'app.

Pixels (`tests/zero_copy_render.rs::prores_422_zero_copy_stays_close_to_the_cpu_conversion`) : PAS identiques à l'octet,
par construction. Le chemin CPU convertit le 4:2:2 en P010 par swscale (chrominance décimée en demi-hauteur) puis le
shader l'étire ; le zéro-copie garde la chrominance en pleine hauteur. Écart mesuré (image de test synthétique, calque
tourné de 7°) : moyenne 0,33/255 (0,22/255 contre le repli `into_cpu`, qui moyenne deux lignes de chrominance), maximum
55/255 sur les contours très colorés ; le test exige une moyenne < 1/255. Le zéro-copie est le plus fidèle à la source.

**120 Hz.**

- Fréquence de l'écran lue par `NSScreen.maximumFramesPerSecond` (`display.rs`, thread principal), relue quand la fenêtre
  bouge ou change de densité ; exposée dans les stats (`display_max_hz`, 0 = inconnue). Le budget d'une image
  (`frame_budget`) suit : 8,3 ms pour 120 i/s sur ProMotion, plus de `DISPLAY_PERIOD` figé à 60 Hz (testé).
- Cadence de dessin (`render_period`) : en lecture le viewer ne dessine plus à chaque VSync mais au plus à
  `min(écran, max(séquence, 60 Hz))` : 120 i/s sur ProMotion = 120 Hz, 60 i/s = 60 Hz, 24 ou 30 i/s = 60 Hz (avant :
  120 recompositions par seconde d'une séquence à 30 i/s sur un écran 120 Hz). Écran inconnu (Windows, Linux) : pas de
  limite, comportement d'avant. À l'arrêt, la boucle dort déjà tant que rien ne change (aucun dessin à 120 Hz).
- Le viewer ne dépend pas de la cadence de la WebView : il est présenté par son propre fil (`render`) sur la
  `CAMetalLayer`, `displaySyncEnabled`, au rythme de `get_current_texture`. La tête de lecture de l'UI interroge le moteur
  à chaque `requestAnimationFrame` et peut rester à 60 : seule la position affichée de la règle en dépend.
- `CAMetalLayer` n'a pas d'API de fréquence préférée sur macOS (`preferredFrameRateRange` n'est pas exposé par
  `objc2-quartz-core` 0.3 et ne concerne que les `CADisplayLink` / animations) : on compte sur le fait que macOS, sur un
  écran ProMotion en mode « Variable », monte la fréquence quand des drawables sont présentés plus vite que 60 Hz.

**Non vérifié (session macOS verrouillée pendant le travail : `CGSSessionScreenIsLocked`, l'UI de l'app n'a pas de
`requestAnimationFrame`, l'app en mode bench ne démarre pas)** : le 120 Hz réel à l'écran, le plafond éventuel du
`requestAnimationFrame` de WKWebView (préférence WebKit « Prefer Page Rendering Updates near 60fps »), `NSScreen` sur
un écran externe, les lectures de l'app. Commandes à lancer session ouverte, sur l'écran interne du MacBook Pro
(Réglages Système > Écrans > Fréquence de rafraîchissement = ProMotion) :

```sh
export EDITOR_CONFIG_DIR=$(mktemp -d)
# 1080p120 : display_fps doit approcher 120 (rapport du bench), late_frames / slow_frames ~ 0
EDITOR_BENCH_QUALITY=full just bench single bench/media/test-1080p120-h264.mp4 30
EDITOR_BENCH_QUALITY=auto just bench single bench/media/test-1080p120-h264.mp4 30
# 4K60 original (zéro-copie H.264) puis avec proxys ProRes (zéro-copie 4:2:2)
EDITOR_BENCH_QUALITY=full just bench single bench/media/test-4k60-h264.mp4 30
EDITOR_BENCH_QUALITY=auto EDITOR_BENCH_PROXIES=wait just bench single bench/media/test-4k60-h264.mp4 30
```

À regarder dans le rapport : `display_max_hz` (120 attendu), `display_fps`, `frame_budget_ms` (8,3 en 120 i/s),
`slow_frames`, `dropped_frames`, `frame_cpu_ms_avg`, `acquire_ms_avg`. Si `display_fps` plafonne à 60 sur ProMotion, la
`CAMetalLayer` est limitée par le système : essayer de présenter avec `PresentMode::Immediate` (`displaySyncEnabled`
faux) ou un `CAMetalDisplayLink` (macOS 14, `as_hal` sur la surface). Pour le `requestAnimationFrame` : ouvrir
l'inspecteur Web (`just dev`), `let n=0,t=performance.now();(function f(){n++;if(performance.now()-t<2000)requestAnimationFrame(f);else console.log(n/2)})()`,
et, si ça donne 60 sur ProMotion, la WebView est plafonnée (réglage WebKit privé
`PreferPageRenderingUpdatesNearSixtyFPSEnabled`, non testé) : sans conséquence pour le viewer, seulement pour la fluidité
de la règle.

## V7 : mouvement 2D

Scénario ajouté : `just bench motion` (la vidéo, 10 formes animées avec comportements liées à un
pivot qui tourne, caméra en Ken Burns). **Pas encore lancé** : l'app n'a pas tourné pendant V7.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Lecture 1080p, 10 calques animés + caméra | 60 i/s sans image perdue | à mesurer | à mesurer | à mesurer |

## V6 : effets, couleur et audio

Mesuré le 2026-11-18 sur `mac-as` (Apple Silicon, Metal), build release pour les temps GPU.
App non lancée : seules les mesures automatiques sont faites.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| 1080p, 5 effets empilés (correction, vignette, grain, lueur, netteté), 60 images, relecture comprise (`effects_render`, ignoré par défaut) | 60 i/s (< 16,7 ms) | | ✅ 5,3 ms par image | |
| Flou gaussien rayon 40 en 4K | mesuré | | 16,3 ms par image | |
| Export = preview, chaque préréglage de chaque effet GPU, graine fixe, deux devices | identique à l'octet | | ✅ | |
| Panoramique à droite : canal gauche ; volume de piste −6 dB (mixeur, WAV décodé par FFmpeg) | silence ; ×0,5 | | ✅ < 10⁻⁴ ; 0,50 | |
| Réduction de bruit : calage du son sur l'image (clic isolé) | ± 2 échantillons | | ✅ | |
| RAM au repos avec le code des effets | inchangée | | non mesurée (app non lancée) | |

## V5 : keyframes et easing

Mesuré le 2026-11-18 sur `mac-as` (premier milestone développé sur le Mac). App non lancée :
seules les mesures automatiques sont faites.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Dessin de la timeline, 500 clips, **toutes les lignes de keyframes dépliées**, toute la séquence visible (`draw.perf.test.ts`, JS seul) | < 4 ms par image | | ✅ 1,4 ms | |
| 20 keyframes étirées à 200 % puis Ctrl+Z (`twenty_keyframes_stretched_to_200_percent_then_undone_are_exact`) | 1 transaction, état exact | | ✅ | |
| Ressort : valeur rendue (lecteur et export, `video_layers_at`) = calcul de l'UI | identique | | ✅ à 10⁻³ près (3 points de référence) | |
| Projet v1 rouvert (migration vers `format_version` 2) | inchangé | | ✅ | |
| Lecture dans l'app, lancement, RAM | budgets de `01` | non mesuré (rien de V5 dans le chemin de lecture) | à mesurer au premier lancement sur le Mac | |

## V4 : fondus, transitions et vitesse

Mesuré le 2026-11-18 sur `win-nv`, build release, **config isolée** (`EDITOR_CONFIG_DIR`).

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Lecture dans l'app, scénario `retime` : rush 4K coupé en trois, rampe « Héros » (≈ 15 s), morceau de 8 s **lu à l'envers**, fondus enchaînés de 1 s aux deux coupes (image + son), fondu de sortie ; 30 s avec les proxys (`just bench retime bench/media/test-4k30-h264.mp4 30`) | 0 image perdue | 1 image perdue (décodée mais dépassée), 0 en retard, affichage 144 i/s, écart A/V max 9,9 ms, 0 sous-alimentation audio | | |
| Même lecture : RAM | | 1 286 Mo pendant la lecture (dont cache de frames plein : 512 Mo) ; 621 Mo au repos avant le scénario (même instabilité qu'aux V1 à V3) | | |
| Lancement → accueil | < 2 s | ✅ 1 107 ms | | |
| Fondu sortant de 1 s en puissance constante, au mixeur (WAV décodé par FFmpeg) | −3 dB ± 0,5 à mi-fondu | ✅ (`a_one_second_constant_power_fade_out_is_minus_3_db_at_its_middle`) | | |
| Coupe franche (+0,5 → −0,5), plus grand saut d'un échantillon à la jonction | sous le seuil | ✅ < 0,02 avec micro-fondus de 3 ms (> 0,5 sans) | | |
| Vitesse 200 % puis 50 % : bascule 440 → 880 Hz au bon instant, hauteur | synchro, même hauteur | ✅ à 40 ms près ; 440 ± 12 Hz et 880 ± 20 Hz | | |
| `atempo` seul (`editor-media`) : 2 s à 200 % ; 0,5 s à 10 % | longueur, hauteur | ✅ 1,00 s, 440 Hz ; 4,8 s (fin de flux : −0,2 s constant), 440 Hz | | |
| Export = preview (fondus, fondu enchaîné, rampe, recadrage arrondi, bordure, ombre, balayage, inverse), GPU réel, 480×270 | identique | ✅ écart ≤ 1 niveau sur 7 instants | | |
| Lecture inverse d'un original 4K **sans** proxy | | non mesuré (le scénario utilise les proxys déjà en cache) : à mesurer, voir « Fragile » de `docs/milestones/V4.md` | | |

Commande : `just bench retime bench/media/test-4k30-h264.mp4 30` (nouveau scénario `retime`),
lancée à la main avec `EDITOR_CONFIG_DIR` vers un dossier de test.

## V3 : sous-titres (partie 2)

Mesuré le 2026-11-18 sur `win-nv`.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Interview de 5 min transcrite (750 mots) → pages + dry-run de la proposition (`a_five_minute_interview_gets_its_captions_proposed_in_under_two_seconds`) | < 2 s | ✅ 187 pages en 1,0 ms (release), 3,4 ms (debug) ; hors lecture des transcripts JSON du cache | | |
| Rendu export = preview, 8 styles (GPU réel) | identique | ✅ octet pour octet (`every_caption_style_renders_the_same_pixels_in_playback_and_in_export`) | | |
| SRT, VTT, ASS relus par FFmpeg 8 (`.deps/ffmpeg/bin/ffmpeg.exe`) | sans erreur | ✅ (`srt_vtt_and_ass_exports_are_read_back_by_ffmpeg`) | | |
| Lecture d'une piste de sous-titres dans l'app | 60 i/s | non mesuré : même chemin que le texte (une page redessinée pendant l'entrée de chaque mot, 0,2 s, comme un titre en pop : 1,2 ms par image en moyenne dans `just bench text`) | | |

## V3 : texte et formes (partie 1)

Mesuré le 2026-11-18 sur `win-nv`, build release, **config isolée** (`EDITOR_CONFIG_DIR`).

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Spike, moteur seul : 1080×1920, 4 mots en pop, contour 8 px, ombre (`cargo run -p editor-graphics --release --example spike`, 240 images) | < 16,7 ms (60 i/s) | ✅ moyenne 5,4 ms, 95e centile 7,0 ms, max 8,2 ms | | |
| Dans l'app : séquence 1080×1920, vidéo 4K dessous, un titre de 4 mots en pop par seconde (redessiné à chaque image pendant 0,5 s), 20 s (`just bench text`) | 60 i/s, 0 image perdue | ✅ affichage 144 i/s (écran 144 Hz), 0 perdue, 0 en retard ; dessin du texte 1,2 ms par image en moyenne, 8,2 ms au pire | | |
| Même lecture sans texte (`just bench single`, même session) | | 144 i/s, 0 perdue | | |
| Poids : Parley + Vello CPU (binaire de test, même profil release) | | +3,4 Mo (cosmic-text seul : +2,1 Mo, sans SDF) | | |
| Poids : polices OFL embarquées | < 8 Mo | ✅ 3,69 Mo | | |
| Lancement → accueil | < 2 s | ✅ 795 ms (`text`), 778 ms (`single`) | | |
| RAM au repos (accueil, avant le scénario) | < 550 Mo Windows | 582 Mo et 581 Mo : **même valeur avec et sans texte** (le moteur de texte n'est créé qu'au premier texte) ; même instabilité qu'au V1, à recouper | | |

Commandes : `just bench text bench/media/test-4k30-h264.mp4 20` (nouveau scénario `text`) avec
`EDITOR_CONFIG_DIR` posé. `graphics_max_ms` / `graphics_total_ms` / `graphics_frames` : nouveaux
champs de `PlaybackStats` (temps CPU passé à préparer textes, formes et GIF dans une image).
Taille du binaire de l'app en release : 30,7 Mo (pas de mesure d'avant V3 dans le même profil :
l'écart vient du spike ci-dessus).

## V2 : agent au premier plan

Mesuré le 2026-11-18 sur `win-nv`.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Dictée : relâchement → texte, phrase de 5 s (modèle `base`, chargé pendant l'écoute) | < 1,5 s | ✅ 0,89 s (meilleur de 3 ; chargement du modèle 0,14 s pendant l'écoute) | | |
| Idem sans fenêtre d'encodeur réduite (`audio_ctx`) | | ❌ 4,93 s : d'où `audio_ctx` = durée + 2 s | | |
| CPU de l'app au repos (accueil, build debug, app + 6 processus WebView2, 30 s) | | 2,56 s de CPU sur 30 s = 0,71 % de la machine (12 cœurs) | | |
| Bouton agent et curseur au repos | 0 | par construction : aucune animation ni minuteur au repos (tests `agentUi.test.ts`) ; part dans la mesure ci-dessus **à isoler** (voir note) | | |

Commandes : `cargo test -p editor-ai --release --test local_models dictation -- --ignored --nocapture`
(5 s de `bench/media/test-interview.wav`, voix de synthèse, pas le micro). CPU : somme de
`TotalProcessorTime` de l'app lancée par `just dev` (config isolée) et de ses processus enfants,
avant/après 30 s sans toucher à rien.

Note CPU : la mesure couvre toute l'app (lecteur, webview), pas seulement le bouton et le
curseur ; isoler leur part demande l'onglet Performance des outils de développement de WebView2
(aucune image dessinée au repos attendue). À faire à la main, et en build release.

## V1 : accueil, compositions, dérush

Mesuré le 2026-11-18 sur `win-nv`, build release, logo animé + écran d'accueil au lancement,
**config isolée** (`EDITOR_CONFIG_DIR`, aucun fichier de l'utilisateur lu ou écrit), 2 lancements
successifs. Commande : variables de `just bench single … 10` avec `EDITOR_CONFIG_DIR` posé.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Lancement → accueil interactif (`ui:ready`, logo compris) | < 2 s | ✅ 703 ms et 822 ms | | |
| RAM au repos, projet vide | < 550 Mo Windows | 187 Mo puis 579 Mo : **instable, à recouper** (même écart qu'au V0, voir note) | | |
| Lecture 4K30 H.264, 10 s | 0 frame perdue | ✅ 0 perdue, 299 présentées, A/V 8,4 ms | | |
| Changer format + cadence d'un projet de 50 clips | 1 transaction chacun | ✅ test `compositions.rs` (debug, < 10 ms) | | |

Note RAM : la mesure prend la somme des processus de l'app et de ses webviews 3 s après le
lancement ; sur deux lancements identiques elle varie du simple au triple (préchargements de
WebView2). À remesurer avec `scripts/memory-breakdown.ps1` sur plusieurs lancements.

Note : `Start-Process -Wait` (recette `just bench` sous Windows) peut attendre indéfiniment un
`crashpad-handler` de WebView2 resté orphelin après la fermeture de l'app ; attendre le seul
processus (`Start-Process -PassThru | Wait-Process`) évite ce blocage.

## V0 : refonte UI

Mesuré le 2026-11-18 sur `win-nv`, build release, nouvelle UI (layout Montage, sidebar agent dépliée).
Commande : `just bench single bench/media/test-4k30-h264.mp4 30`.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Lancement → UI interactive | < 2 s | ✅ 744 ms (M7 : 1 075 ms à froid) | | |
| RAM au repos, projet vide | < 550 Mo Windows, < 300 Mo macOS | ✅ 211 Mo (voir note) | | |
| Lecture 4K30 H.264, 30 s | 0 frame perdue | ✅ 0 perdue, 0 en retard, 899 présentées, A/V 8,5 ms | | |
| RAM pendant la lecture 4K | – | 759 Mo (cache de frames plein : 512 Mo) | | |
| Dessin d'une image de timeline, 500 clips (JS seul, `draw.perf.test.ts`) | 60 fps (16,7 ms) | ✅ < 4 ms (test inchangé, vert) | | |
| Timeline à 60 fps **pendant** la lecture 4K, 500 clips | 60 fps | **non mesuré** : le bench ne mesure pas la cadence de la webview. Marche à suivre dans `docs/milestones/V0.md` (« Valider », point 2) | | |
| Bundle JS de l'UI | – | 778 Ko (235 Ko gzip) ; Heroicons : seules les 49 icônes utilisées par taille | | |

Note RAM au repos : 211 Mo contre 516 Mo au M7, mesurés par le même `memory::total_rss_mb`
pendant l'attente du bench. L'écart est trop grand pour venir de la seule UI : à confirmer avec
`scripts/memory-breakdown.ps1` (working set de chaque processus webview) avant d'en tirer une
conclusion.

## M7 : distribution et mises à jour

Mesuré le 2026-11-18 sur `win-nv`, installeur construit en local avec la configuration de la CI (`release-config.py`, clé de l'updater).

| Mesure | Valeur |
| --- | --- |
| Installeur Windows (NSIS, FFmpeg LGPL et `bobine-mcp` inclus, hors modèles IA) | 56,3 Mo (budget < 150 Mo) |
| Signature de mise à jour (`.sig`) | produite ; paquet falsifié refusé (`tests/updater.rs`) |
| Build release complet de l'app | 2 min 52 s (cache chaud) |
| Première vérification de mise à jour | 5 s après le lancement, sur un thread à part |
| macOS, Linux | à mesurer au premier passage de la CI de release |

## M6 : agent et serveur MCP

Mesuré le 2026-11-18 sur `win-nv`, sans appel réseau.

| Mesure | Valeur |
| --- | --- |
| Définitions d'outils envoyées à chaque appel | 21 Ko de JSON compact (≈ 6 000 tokens), relus depuis le cache de prompt après le premier appel |
| Coût d'une demande type (Opus 5.5, 2 à 3 appels) | à mesurer avec `live_requests` ; estimé à quelques centimes |
| 10 demandes du brief, bonnes au premier essai | **à mesurer** (`cargo test -p editor-ai --test live_requests -- --ignored --nocapture`, avec `ANTHROPIC_API_KEY`) |
| Tests sans réseau (agent, MCP, requêtes, formats) | 29 tests Rust + 3 tests UI (résumé en clair) |
| Ports ouverts, serveur MCP désactivé | aucun |

## M5 : IA locale

Mesuré le 2026-11-18 sur `win-nv` (CPU, build release), `bench/media/test-interview.wav` (44 s, voix de synthèse française).
Commande : `cargo test -p editor-ai --release --test local_models -- --ignored --nocapture`.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| VAD Silero (whisper.cpp) | – | 0,71 s pour 44 s (≈ 5 s pour 5 min) | | |
| Transcription Whisper `base` | – | 17,9 s pour 44 s (≈ 2 min pour 5 min) | | |
| Silences > 0,5 s trouvés | ≥ 90 % | ✅ 8 / 8 | | |
| Calcul de la transaction, 5 min, analyse faite | < 2 s | ✅ < 1 ms (63 coupes) | | |

Whisper `small` (défaut) : environ 3 fois plus lent que `base` sur CPU (non mesuré ici, 488 Mo à télécharger).

## M4 : export

Mesuré le 2026-11-18 sur `win-nv`, build release (tests `crates/app/src/export.rs`, `crates/media/tests/encode.rs`).

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Export 1 min 1080p (source 4K H.264, YouTube 1080p, NVENC) | < 60 s (plus rapide que le temps réel) | ✅ 29,4 s (×2,04) | | |
| Même mesure avant le thread d'encodage | – | 59,3 s (×1,01) | | |
| Encodeurs vidéo utilisables | – | NVENC, AMF (H.264, HEVC), Media Foundation H.264, OpenH264, Kvazaar, ProRes | | |
| Images exportées, 3 s à 60 i/s | 180 exactement | ✅ 180 | | |
| Synchro A/V après export (flash ↔ bip) | < 1 image | ✅ | | |

## M3 : montage

Mesuré le 2026-11-18 sur `win-nv`.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Dessin d'une image de timeline, 500 clips visibles (JS seul, `draw.perf.test.ts`) | 60 fps (16,7 ms) | ✅ < 4 ms | | |
| Lancement → UI interactive, nouvelle UI | < 2 s | à remesurer en release (2,3 s en debug) | | |
| RAM au repos, nouvelle UI | < 550 Mo Windows | à remesurer | | |
| `multitrack` avec la timeline à l'écran | 0 frame perdue | à remesurer | | |

Vérification visuelle (debug, `multitrack`) : timeline avec vignettes et waveforms, lecture fluide, la vue suit la tête de lecture.

## M2 : lecture

Mesuré le 2026-11-17 sur `win-nv`, build release, backend DX12, horloge maître audio.
Commande : `just bench <scénario>` (voir `crates/app/src/bench.rs`).

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Lancement → UI interactive | < 2 s | ✅ 825 ms | | |
| RAM au repos | < 550 Mo Windows, < 300 Mo macOS | ✅ 522 Mo | | |
| `multitrack` : 3 pistes vidéo 4K + 2 audio, 60 s, **proxys** | 0 frame perdue | ✅ 0 perdue, 0 en retard / 5 400 | | |
| `multitrack` sur les originaux (sans proxys) | – | ✅ 0 perdue, 0 en retard / 5 400 | | |
| Écart A/V max (horloge audio ↔ frame affichée), `multitrack` | < 1 frame (33 ms) | ✅ 18 ms | | |
| `sync` : clip de synchro ×5, 5 min | < 1 frame après 5 min | ✅ 0 perdue, 0 en retard / 8 995 ; écart A/V max 18 ms sur 5 min ; 1 coupure audio | | |
| `scrub` : seek → frame exacte affichée, 3 pistes 4K, proxys | < 50 ms | ✅ 20 ms max (14 ms le dernier) | | |
| `scrub` sur les originaux (H.264 4K, keyframes toutes les ~8 s) | – | 781 ms | | |
| RAM en lecture, 3 pistes 4K | – | 1,1 Go (cache de frames plein : 512 Mo) | | |
| Génération du proxy (4K H.264, 2 min → MJPEG 720p) | – | 73 s | | |
| Coupures audio au démarrage | – | 0 (mixeur pré-rempli) | | |
| Latence de sortie audio (compensée) | – | 41,8 ms | | |

Décodage matériel `d3d11va` sur les originaux, logiciel sur les proxys MJPEG.
Compositing en lumière linéaire (`Rgba16Float`, matrices 4×4) : remesuré après le passage, `multitrack` toujours à 0 perdue, 0 en retard, écart A/V 18,5 ms, 144 fps d'affichage ; RAM au repos 536 Mo.

Deux bugs trouvés par ces mesures :
- **Fuite de paquets FFmpeg** (présente depuis le M0) : la mémoire privée montait de ~5,4 Mo/s
  en lecture 4K. Elle faussait la RAM de lecture mesurée au M0.
- **Décodeurs empilés au scrubbing** : chaque seek relançait les décodeurs matériels 4K sans
  attendre la fin des anciens (11 Go de RAM, échecs du décodage matériel). Corrigé : un décodeur
  persistant par clip, seeks interruptibles. `scrub` : 1,1 Go stables.

## M1 : core

Pas de budget de performance propre à M1. Suite de tests `editor-core` : 99 tests, dont 2
propriétés à 300 scénarios aléatoires chacune, exécutés en 0,1 s (debug, `win-nv`).

## M0 : spike viewer et décodage

Média : `bench/media/test-4k30-h264.mp4` (3840×2160, 30 fps, H.264 High, 45 Mbps, 2 min, généré par `just media`).

### Décodage seul (`decode_bench`, release)

| Machine | Décodeur | Débit | Note |
| --- | --- | --- | --- |
| `win-nv` | matériel `d3d11va` + copie GPU → CPU (NV12) | 87,6 fps | La copie GPU → CPU domine (voir knowledge/03) |
| `win-nv` | logiciel (FFmpeg, threads par frames) | 206,1 fps | |

### Budgets (`just bench`, lecture 4K dans l'app)

Mesuré le 2026-11-17, build release, backend wgpu Vulkan (choix automatique), écran 144 Hz.

| Mesure | Budget | `win-nv` | `mac-as` | `linux` |
| --- | --- | --- | --- | --- |
| Taille de l'installeur | < 150 Mo hors modèles IA | ✅ 56,3 Mo (NSIS, M7) | | |
| Lancement à froid → UI interactive | < 2 s | ✅ 1 075 ms | | |
| RAM au repos, projet vide | < 550 Mo Windows, < 300 Mo macOS | ✅ 516 Mo | | |
| Lecture 4K H.264, 1 piste | 0 frame perdue sur 60 s | ✅ 0 perdue / 1 796 affichées (d3d11va) | | |
| Scrubbing sur proxys | < 50 ms | M2 (proxys) | | |

RAM pendant la lecture 4K : 716 Mo.

### Détail de la RAM au repos (`scripts/memory-breakdown.ps1`, working set)

| Processus | Vulkan | DX12 |
| --- | --- | --- |
| `editor-app` (Rust + pilote GPU) | 197 Mo | 195 Mo |
| WebView2 (navigateur, renderer, GPU, utilitaires, crashpad) | 317 Mo | 315 Mo |
| **Total** | **514 Mo** | **509 Mo** |

Lecture : WebView2 seul dépasse déjà le budget de 300 Mo sous Windows. Le working set compte les
DLL partagées une fois par processus, il surestime donc l'empreinte réelle, mais c'est la méthode
du brief (« RSS total »). Le choix du backend wgpu ne change rien.

## Refresh 0.3 : avant suppression (2026-11-24)

Point de départ de la phase 0 (`docs/milestones/0.3.md`), branche `dev-0.3.0`, commit `5163cc3`. Machine : `mac-as`
(Apple M1 Pro, macOS, rustc 1.100.0, FFmpeg Homebrew en liaison dynamique). À refaire à l'identique après la phase 1.

### Lignes de code

Commande : `find <dossier> -name '*.rs' | xargs cat | wc -l` (tokei absent). Le total « src » compte les modules de
tests unitaires intégrés (`#[cfg(test)]`) ; « tests/ » compte les tests d'intégration et `benches/`.

| Crate | src | tests/ | `#[test]` (src + tests/) |
| --- | --- | --- | --- |
| `app` | 23 311 | 102 | 183 |
| `core` | 16 775 | 8 074 | 374 |
| `tracking` | 5 055 | 0 | 44 |
| `media` | 4 689 | 955 | 78 |
| `ai` | 4 649 | 2 293 | 89 |
| `render` | 4 621 | 865 | 54 |
| `graphics` | 2 197 | 396 | 34 |
| `account` | 1 380 | 47 | 43 |
| `audio` | 1 098 | 0 | 16 |
| `telemetry` | 330 | 0 | 8 |
| `mcp-bridge` | 132 | 0 | 0 |
| **Total Rust** | **64 237** | **12 732** | **923** |

Tests : `grep -r "#\[test\]" crates/<crate>/src crates/<crate>/tests | wc -l` (les `#[ignore]` sont comptés).

`ui/src` (TypeScript, TSX, CSS, hors `bindings.ts` qui fait 7 557 lignes ; les lignes de tests `*.test.ts(x)` sont
comprises) :

| Dossier | Lignes | dont tests |
| --- | --- | --- |
| `components` | 50 144 | 4 464 |
| `project` | 9 577 | 2 183 |
| `actions` | 2 879 | 358 |
| `styles` | 2 465 | 250 |
| `layout` | 2 372 | 412 |
| `browser` | 1 160 | 230 |
| `lib` | 726 | 293 |
| `settings` | 665 | 107 |
| `plugins` | 423 | 92 |
| `state` | 268 | 30 |
| `dev` | 227 | 0 |
| `panels` | 207 | 23 |
| `i18n` | 105 | 42 |
| fichiers à la racine de `ui/src` (sans `bindings.ts`) | 358 | |

Cas vitest : **664 tests dans 108 fichiers** (`pnpm --dir ui test`, tous verts, 3,6 s).

### Dépendances

- Rust : `cargo tree --workspace -e normal --prefix none | sort -u | wc -l` = **584** entrées (nom et version
  distincts, dont 20 environ sont des crates du dépôt).
- npm (`ui/package.json`) : **13** dépendances, **9** de développement.

### Taille et compilation

| Mesure | Valeur | Commande |
| --- | --- | --- |
| Binaire release `editor-app` | **30 548 192 octets (29,1 Mo)** | `cargo build --release -p editor-app`, puis `ls -l target/release/editor-app`. FFmpeg n'y est pas inclus (liaison dynamique Homebrew) |
| Compilation release à froid | **5 min 24 s** (324 s, 1 309 s de CPU) | même commande, `target/release` absent au départ, dépendances comprises |
| Compilation incrémentale debug | **8,4 s** | `touch crates/core/src/lib.rs && cargo build -p editor-app` (cache chaud) |
| Binaire debug `editor-app` | 85 584 488 octets | `ls -l target/debug/editor-app` |
| JS du front (production) | **1 673 kB** en un seul chunk (505 kB gzip) | `pnpm exec vite build --outDir <tmp>` dans `ui/` |

### Mémoire et processeur au repos

Commande : `EDITOR_CONFIG_DIR=<dossier vide> ./target/release/editor-app`, projet vide, aucun clic, deux mesures à 25 s et
45 s (`ps -o rss,%cpu`).

| Processus | RSS | CPU |
| --- | --- | --- |
| `editor-app` | 123,6 Mo | 0,1 à 0,3 % |
| WebKit WebContent + GPU + Networking | 75,2 Mo (30,0 + 26,3 + 18,8) | 0 % |
| **Total** | **198,7 Mo** | **~0,3 %** |

Réserves : valeur plausible mais basse. Le binaire release embarquait l'ancien `ui/dist` du 2026-11-20 (cargo ne
relance pas Vite) et la WebView paraît n'avoir peint qu'un petit contenu (30 Mo pour WebContent) ; le RSS macOS ne se
compare pas au working set Windows du tableau plus haut. Les processus WebKit sont les nouveaux processus apparus au
lancement (pas de lien de parenté sous macOS), sans les services système (`webprivacyd`, `MTLCompilerService`...). À
refaire avec un `ui/dist` à jour (`pnpm --dir ui build`) avant la comparaison de la phase 1.

### Non mesuré

- Taille de l'installeur (dmg, NSIS, AppImage, deb) : aucun bundle construit (le bundle demande la signature et les
  DLL FFmpeg de la CI). Windows et Linux : pas de machine ici.
- Lancement à froid jusqu'à l'UI interactive : pas de moyen de le lire sans voir l'écran ni cliquer.

## Refresh 0.3 : après la phase 1 (2026-11-24)

Fin de la phase 1 (`docs/milestones/0.3.md`), branche `dev-0.3.0`. Mêmes machine, mêmes commandes que la section
« avant suppression ». Le tag `avant-refresh` a été reconstruit dans un worktree temporaire (avec son propre
`CARGO_TARGET_DIR`) pour les mesures de compilation et le JS ; les lignes et les tests « avant » sont ceux de la section
précédente (le tag n'a pas les médias de test ni le projet 4 de référence ajoutés ensuite en phase 0 : `core/tests` y fait
7 465 lignes au lieu de 8 074).

### Lignes de code, tests, dépendances

| Mesure | Avant | Après | Écart |
| --- | --- | --- | --- |
| Rust `src` (hors `tests/`) | 64 237 | 40 035 | -24 202 (-38 %) |
| Rust `tests/` | 12 732 | 9 422 | -3 310 |
| Tests Rust (`#[test]`) | 923 | 655 | -268 |
| `ui/src` (TS, TSX, CSS, hors `bindings.ts`) | 71 576 | 56 943 | -14 633 (-20 %) |
| `ui/src/bindings.ts` (généré) | 7 557 | 5 074 | -2 483 |
| Tests vitest (`pnpm --dir ui test`, 2,9 s) | 664 (108 fichiers) | 560 (93 fichiers) | -104 |
| Dépendances Rust (`cargo tree --workspace -e normal --prefix none \| sort -u \| wc -l`) | 584 | 533 | -51 |
| Dépendances npm (`ui/package.json`) | 13 + 9 de dév. | 13 + 9 de dév. | 0 |

Par crate (`src`) : `app` 23 311 → 15 867, `core` 16 775 → 9 308, `tracking` 5 055 → supprimée, `ai` 4 649 → 3 814, `media`
4 689 → 4 107, `render` 4 621 → 2 756, `graphics` 2 197 → 1 538, `account` 1 380 → 1 353, `audio` 1 098 → 830, `telemetry`
330 et `mcp-bridge` 132 inchangées. Par dossier de `ui/src` : `components` 50 144 → 39 887, `project` 9 577 → 6 638,
`actions` 2 879 → 2 543, `layout` 2 372 → 2 109, `styles` 2 465 → 2 262, `settings` 665 → 532, `plugins` 423 → supprimé.

Dépendances npm : aucune n'est devenue inutile (chacune est encore importée). Dépendances Rust : une seule est inutilisée
(`thiserror` dans `graphics`, déjà avant le refresh), retirée. Les autres (`resvg`, `gif`, `flate2`, `rayon`,
`nnnoiseless` gardée pour le nettoyage de la voix) étaient déjà retirées ou restent utilisées.

### Taille et compilation

| Mesure | Avant | Après | Écart |
| --- | --- | --- | --- |
| Binaire release `editor-app` | 30 548 192 octets (29,1 Mo) | 26 226 816 octets (25,0 Mo) | -4,3 Mo (-14 %) |
| Compilation release à froid | 324 s (section précédente), 308 s (tag reconstruit) | 265 s | -18 % à -14 % |
| Compilation incrémentale debug (`touch crates/core/src/lib.rs`) | 8,4 s | 9 s | inchangée (bruit) |
| JS du front, un chunk | 1 673 kB (505 kB gzip) | 1 407 kB (425 kB gzip) | -16 % |

Le binaire « avant » reconstruit pèse exactement 30 548 192 octets, comme à la phase 0 : la mesure est répétable.
L'incrémentale « avant » n'a pas pu être refaite (disque plein pendant la reconstruction du tag en debug) : la valeur de
la phase 0 est gardée.

### Mémoire et processeur au repos

Commande : `EDITOR_CONFIG_DIR=<dossier vide> ./target/release/editor-app`, projet vide, aucun clic, deux mesures à 25 s et
45 s (`ps -axo pid,rss,%cpu,comm`), après `pnpm --dir ui build` (le `ui/dist` embarqué est à jour, contrairement à la
mesure de la phase 0).

| Processus | RSS | CPU |
| --- | --- | --- |
| `editor-app` | 122,2 Mo | 0,2 à 0,6 % |
| WebKit WebContent + GPU + Networking | 81,1 Mo (33,4 + 26,4 + 21,3) | 0 % |
| **Total** | **203,3 Mo** | **~0,6 %** |

Pas de gain visible au repos : la mesure de la phase 0 (198,7 Mo) portait sur un ancien `ui/dist` (WebContent à 30 Mo)
et n'a pas pu être refaite avec un `ui/dist` à jour (disque plein au moment de reconstruire le tag en release). Le
repos est dominé par le moteur (wgpu, WebKit, FFmpeg), pas par le code supprimé. À refaire en phase 5 avec les deux
binaires construits côte à côte.
