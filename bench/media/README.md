# Médias de test (hors git)

Ce dossier n'est pas versionné, sauf ce README. Liste complète : [knowledge/03-moteur-media.md](../../knowledge/03-moteur-media.md#médias-de-test).

## Médias synthétiques

`just media` génère les fichiers reproductibles (mire + bip) :

| Fichier | Contenu | Sert à |
| --- | --- | --- |
| `test-4k30-h264.mp4` | 3840×2160, 30 fps, H.264, 2 min, bip chaque seconde | Budget de lecture 4K (M0) |
| `test-1080p60-h264.mp4` | 1920×1080, 60 fps, H.264, 30 s | Lecture 60 fps |
| `test-4k60-h264.mp4` | 3840×2160, 60 fps, H.264, 30 s | Lecture 4K60 (0.3, budget 16,7 ms) |
| `test-1080p120-h264.mp4` | 1920×1080, 120 fps, H.264, 30 s | Lecture 120 fps (0.3, budget 8,3 ms) |
| `test-sync.mp4` | Flash blanc + bip synchrones chaque seconde | Synchro A/V (M2) |
| `corrupt.mp4` | Fichier tronqué | Erreur lisible, pas de crash |
| `test-avchd.mts` | 1080i entrelacé, AC-3, MPEG-TS qui commence à ~1 h | Caméscope : origine du temps, seek sans index, désentrelacement |

La génération demande un FFmpeg avec `libx264` (GPL). Ce n'est pas un problème : il sert uniquement à fabriquer des fichiers de test, il n'est jamais livré avec l'app.

## Médias réels (à ajouter à la main)

- Vidéo iPhone 4K HEVC 10 bits HDR, tournée à la verticale (rotation, HDR, VFR)
- Vidéo Android à cadence variable
- Interview face caméra de 5 min avec silences et hésitations (sert aussi en M5)
- Un MP3 de musique
- Un PNG avec transparence
