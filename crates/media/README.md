# editor-media

**Rôle** : tout ce qui lit ou écrit des fichiers média, via FFmpeg (`ffmpeg-next`). Probe, décodage vidéo (matériel par défaut, repli logiciel automatique), et plus tard proxys, cache de frames, encodage et mux. Brief : [knowledge/03-moteur-media.md](../../knowledge/03-moteur-media.md) et [05-export.md](../../knowledge/05-export.md).

**Entrées** : des chemins de fichiers.
**Sorties** : des `ProbeInfo`, des `VideoFrame` (NV12/P010) horodatées en `Flicks`, des échantillons audio, des proxys, des analyses audio.

**Ne doit pas** :
- modifier le projet (le résultat du probe est ajouté par une commande `SetMediaInfo` côté app) ;
- utiliser un encodeur GPL ou nonfree (pas de libx264/libx265 : FFmpeg est compilé en LGPL) ;
- contenir de l'`unsafe` hors des modules `ffi` (bindings FFmpeg) et `macos_surface` (Core Video), chaque
  bloc étant commenté ;
- ouvrir autre chose qu'un fichier LOCAL ordinaire : tout passe par `input::open_input` (pas d'URL, pas de
  `concat:`, pas de partage réseau `\\serveur`, `protocol_whitelist=file`). Les chemins viennent de projets
  peut-être partagés ; images réduites à 8192 px (`MAX_IMAGE_SIDE`) bornées.

## Pré-requis

FFmpeg en build **LGPL shared** (headers + bibliothèques). Sous Windows, `scripts/setup-windows.ps1` le télécharge dans `.deps/ffmpeg` et définit `FFMPEG_DIR`. Sous macOS, `brew install ffmpeg pkg-config`. Sous Linux, les paquets `libav*-dev`.

## État (fin de M2)

| Module | Contenu |
| --- | --- |
| `probe` | durée, cadence, résolution (et taille affichée), rotation, codec, couleur, VFR, `to_media_info` ; `probe_with_audio` ajoute codec, fréquence et canaux du meilleur flux audio (0.3, panneau Fichiers) |
| `decode` | vidéo matérielle (D3D11VA, VideoToolbox, VA-API) + repli logiciel, NV12 ou P010 (10 bits), seek exact interruptible (l'image décodée après la cible est gardée pour `next_frame` : pas de trou après un seek, 0.3), couleur et rotation par frame |
| `macos_surface` | 0.3, zéro-copie : `VideoDecoder::set_gpu_frames(true)` rend les images VideoToolbox sans les copier (`VideoFrame.surface = GpuSurface::VideoToolbox`, `CVPixelBuffer` retenu, plans CPU VIDES) quand elles sont en 4:2:0 biplanaire 8 ou 10 bits OU en 4:2:2 biplanaire (proxys ProRes : chrominance en pleine hauteur, `MacSurface::is_422`) ; sinon chemin CPU. `into_cpu()` = repli (copie des plans, un 4:2:2 est ramené en 4:2:0 par moyenne de deux lignes), `byte_size()` compte aussi les images GPU (taille réelle des plans), `live_gpu_frames()` les compte (test de non-fuite). Seul le lecteur l'active |
| `color` | matrice (601/709/2020), courbe (SDR/PQ/HLG), plage |
| `audio` | décodage + resampling f32, seek, nombre de canaux source |
| `still` | images fixes en RGBA (transparence conservée) |
| `proxy` | règle Auto/Toujours/Jamais, génération 720p à cadence constante (règle le VFR) : MJPEG (Windows, Linux) ou ProRes 422 Proxy `prores_ks` décodé par VideoToolbox (macOS, 0.3) ; `ProxyCodec` donne le nom en cache |
| `analysis` | waveform (min/max par 10 ms) + loudness EBU R128 (LUFS intégré, true peak) |
| `fingerprint` | empreinte rapide (taille + hash des premiers et derniers Mo) |
| `thumbnail` | vignette RGBA d'une frame (timeline, panneau Médias), réduction en Rust pur, rotation appliquée |
| `vector` | 0.6-D : SVG lu par resvg (pas par FFmpeg) : lecture bornée, aucune ressource externe (ni chemin, ni URL, ni police du SVG ; images `data:` PNG/JPEG vérifiées), plafonds de nœuds et de profondeur ; rendu à la taille demandée (≤ 8 192 px), calque seul, décomposition en formes de Bobine. Dépendances : resvg et usvg (Apache-2.0 OR MIT), tiny-skia (BSD-3-Clause) |
| `remux` | Rendu cloud des plugins : `copy_video_range` recopie le flux vidéo d'une plage SANS réencodage (copie de paquets depuis l'image clé précédente, Matroska, sans son) ; `CopiedRange.offset` = écart entre ce début et le point demandé. Seek reculé pas à pas pour un MPEG-TS sans index |
| `tempo` | V4 : `Tempo`, vitesse du son sans changer sa hauteur (filtre `atempo` de FFmpeg, LGPL, 1 à 6 étages pour descendre à 10 %), vitesse constante |
| `encode` | catalogue des encodeurs LGPL (matériels et logiciels) et test de ceux qui marchent ; `Muxer` : RGBA → BT.709 → encodeur, son f32 → AAC / MP3 / PCM, mux MP4 / MOV / WAV / MP3 ; ProRes par `prores_ks` (YUV 4:2:2 planaire 10 bits) ou `prores_videotoolbox` (P210, rendus des plugins) |
| `web` | Version web d'un partage (`docs/compte/partage.md` §9) : `inspect_for_web` + `web_plan` (tel quel, recopie `faststart` sans réencodage, ou réencodage), `transcode_for_web` (premier encodeur H.264 du catalogue des exports, matériel d'abord, High, 1080p au plus, ~ 8 Mb/s, AAC 160 kb/s, BT.709, `faststart`, rotation appliquée, 60 i/s au plus ; fichier supprimé à l'arrêt ou à l'échec), `poster_jpeg` (image à 10 %, 1280 px de large au plus, MJPEG de FFmpeg). Pas d'adaptation des tons d'une source HDR |

Le HDR → SDR est fait au rendu (shader de `editor-render`), à partir des métadonnées portées par chaque frame.

## Tester

```sh
cargo test -p editor-media
# Décode un fichier et affiche les statistiques (fps de décodage, accélération utilisée) :
cargo run -p editor-media --release --example decode_bench -- bench/media/test-4k30-h264.mp4
# SVG : lecture, rendu 1920 / 3840 / 8192 px, décomposition (sans fichier : 500 éléments générés)
cargo run -p editor-media --release --example svg_bench -- [logo.svg]
```
