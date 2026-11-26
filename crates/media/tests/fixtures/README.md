# Médias de test versionnés

Petits fichiers (2,5 Mo au total) générés par `just fixtures` (`scripts/make-fixtures.sh`, ffmpeg système avec
libx264, `say` sur macOS pour la voix). Ils sont commités : les tests ne dépendent plus de `bench/media`, qui garde les
vrais bancs de performance (`just media`, 4K, 2 min). Dossier partagé par `crates/media`, `crates/render` et les
tests d'IA, d'où son emplacement unique ici.

| Fichier | Contenu | Sert à |
| --- | --- | --- |
| `camera-1080p-h264-aac.mp4` | 1920x1080, 30 i/s, H.264 + AAC, 3 s | seek, proxys, zéro-copie, rendu |
| `corrupt.mp4` | les 40 premiers Ko du précédent | erreur lisible, pas de plantage |
| `phone-vertical-vfr.mov` | HEVC 1920x1080 stocké, pivoté de 90 degrés, cadence variable, AAC, 3 s | rotation, VFR, proxy MJPEG |
| `hdr-hevc10-hlg-vertical.mov` | HEVC 10 bits HLG BT.2020, 1280x720 stocké, pivoté de 90 degrés, 3 s | HDR, P010, zéro-copie 10 bits |
| `speech-fr-silences.wav` | voix française (`say -v Thomas`), 16 kHz mono, 9,6 s, blancs de 1,5 s ajoutés par ffmpeg | transcription, silences |
| `noisy-speech.wav` | la même parole + bruit rose | nettoyage de la voix |
| `sync-flash-beep.mp4` | 320x180, flash et bip chaque seconde, 6 s | synchro audio / vidéo, forme d'onde |
| `sine-440.mp3` | sinus 440 Hz à 1/8 d'échelle, 44,1 kHz, 3 s | mesure de sonie |
| `music-cover.mp3` | MP3 avec pochette | un MP3 à pochette reste un média audio |
| `logo-alpha.png` | 512x512, carré orange à 60 % | canal alpha |
| `avchd-interlaced.mts` | MPEG-TS 1080i, AC-3, horloge à 1 h, 4 s | origine du temps, désentrelacement |

Limites : les fichiers sont synthétiques (mire, tons), pas de vrai visage ni de vraie parole captée. Le HEVC est
encodé par libx265 si présent, sinon VideoToolbox, sinon H.264 (le fichier HDR est alors absent). Régénérer change
les octets : relancer les tests ensuite.
