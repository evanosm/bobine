#!/usr/bin/env bash
# Régénère les médias de test versionnés dans crates/media/tests/fixtures (moins de 3 Mo au total).
# Outils de génération seulement (ffmpeg système, libx264, `say` sur macOS) : jamais livrés avec l'app.
# Les fichiers sont versionnés : ne relancer que pour les changer, puis relire le README du dossier.
set -euo pipefail
cd "$(dirname "$0")/.."
out=crates/media/tests/fixtures
mkdir -p "$out"

has_encoder() { ffmpeg -hide_banner -encoders 2>/dev/null | grep -q " $1 "; }
has_encoder libx264 || { echo "ffmpeg sans libx264"; exit 1; }
# HEVC : libx265 d'abord (réglages de couleur HDR fiables), sinon VideoToolbox, sinon H.264.
if has_encoder libx265; then hevc=libx265
elif has_encoder hevc_videotoolbox; then hevc=hevc_videotoolbox
else hevc=""; echo "pas d'encodeur HEVC : le rush vertical est en H.264, le fichier HDR est ignoré"; fi

ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }
beep="sine=frequency=1000:sample_rate=48000,volume='if(lt(mod(t,1),0.1),1,0)':eval=frame"

# Face caméra : 1080p30 H.264 + AAC, 3 s (mire animée, voix remplacée par un ton).
ff -f lavfi -i testsrc2=size=1920x1080:rate=30 -f lavfi -i "sine=frequency=220:sample_rate=48000" -t 3 \
  -c:v libx264 -preset veryfast -b:v 700k -pix_fmt yuv420p -c:a aac -b:a 64k -movflags +faststart \
  "$out/camera-1080p-h264-aac.mp4"

# Fichier tronqué : erreur lisible, pas de plantage.
head -c 40000 "$out/camera-1080p-h264-aac.mp4" > "$out/corrupt.mp4"

# Rush de téléphone : 1920x1080 stocké, pivoté de 90 degrés (donc 1080x1920 affiché), cadence variable.
# -display_rotation est une option d'entrée, sens anti-horaire : -90 = pivoter de 90 degrés horaire.
if [ -n "$hevc" ]; then
  codec=(-c:v "$hevc" -b:v 900k -tag:v hvc1)
  [ "$hevc" = libx265 ] && codec+=(-preset ultrafast -x265-params log-level=error)
else
  codec=(-c:v libx264 -preset veryfast -b:v 900k)
fi
ff -f lavfi -i "testsrc2=size=1920x1080:rate=60,select='not(mod(n\,3))+not(mod(n\,5))'" \
  -f lavfi -i "sine=frequency=330:sample_rate=48000" -t 3 -fps_mode vfr "${codec[@]}" -pix_fmt yuv420p \
  -c:a aac -b:a 64k "$out/phone-raw.mov"
ff -display_rotation:v:0 -90 -i "$out/phone-raw.mov" -c copy "$out/phone-vertical-vfr.mov"
rm "$out/phone-raw.mov"

# HDR façon iPhone : HEVC 10 bits HLG BT.2020, 1280x720 stocké, pivoté de 90 degrés.
if [ -n "$hevc" ]; then
  if [ "$hevc" = libx265 ]; then
    hdr=(-c:v libx265 -preset ultrafast -b:v 1200k
      -x265-params colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:log-level=error)
  else
    hdr=(-c:v hevc_videotoolbox -profile:v main10 -b:v 1200k)
  fi
  ff -f lavfi -i testsrc2=size=1280x720:rate=30 -f lavfi -i "$beep" -t 3 "${hdr[@]}" -pix_fmt yuv420p10le \
    -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -tag:v hvc1 -c:a aac -b:a 64k \
    "$out/hdr-raw.mov"
  ff -display_rotation:v:0 -90 -i "$out/hdr-raw.mov" -c copy "$out/hdr-hevc10-hlg-vertical.mov"
  rm "$out/hdr-raw.mov"
fi

# Parole française avec silences : voix `say` (macOS), blancs ajoutés par ffmpeg entre les phrases.
if command -v say >/dev/null 2>&1; then
  tmp=$(mktemp -d)
  say -v Thomas -o "$tmp/a.aiff" "Bonjour et bienvenue. Aujourd'hui, euh, nous parlons du montage."
  say -v Thomas -o "$tmp/b.aiff" "Il faut couper les silences et garder le rythme."
  # Blanc de 1,5 s avant chaque phrase (deux sources distinctes : un filtre ne se réutilise pas).
  ff -i "$tmp/a.aiff" -i "$tmp/b.aiff" -f lavfi -t 1.5 -i "anullsrc=r=16000:cl=mono" \
    -f lavfi -t 1.5 -i "anullsrc=r=16000:cl=mono" -filter_complex \
    "[0:a]aresample=16000,aformat=channel_layouts=mono[a];[1:a]aresample=16000,aformat=channel_layouts=mono[b];\
[2:a][a][3:a][b]concat=n=4:v=0:a=1[o]" -map "[o]" -ar 16000 -ac 1 "$out/speech-fr-silences.wav"
  # Même parole noyée dans un bruit rose, pour le nettoyage de la voix.
  ff -i "$out/speech-fr-silences.wav" -f lavfi -i "anoisesrc=color=pink:amplitude=0.08:sample_rate=16000" \
    -filter_complex "[0:a][1:a]amix=inputs=2:duration=first:normalize=0" -ar 16000 -ac 1 "$out/noisy-speech.wav"
  rm -r "$tmp"
else
  echo "pas de commande say : fichiers de parole ignorés"
fi

# Synchro : flash blanc et bip au début de chaque seconde, 6 s.
ff -f lavfi -i "color=c=black:size=320x180:rate=30,drawbox=c=white:t=fill:enable='lt(mod(t,1),0.1)'" \
  -f lavfi -i "$beep" -t 6 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 64k "$out/sync-flash-beep.mp4"

# Sinus 440 Hz à 1/8 de la pleine échelle (-18 dBFS), 44,1 kHz, 3 s (mesure de sonie).
ff -f lavfi -i sine=frequency=440:sample_rate=44100 -t 3 -c:a libmp3lame -b:a 64k "$out/sine-440.mp3"
# MP3 avec pochette (flux image ATTACHED_PIC) : doit rester un média audio.
ff -f lavfi -i sine=frequency=440:sample_rate=44100 -f lavfi -i color=c=red:size=300x300 \
  -map 0:a -map 1:v -frames:v 1 -t 3 -c:a libmp3lame -b:a 64k -c:v mjpeg -disposition:v attached_pic \
  -metadata title="Titre" -metadata artist="Artiste" "$out/music-cover.mp3"
# PNG transparent : carré orange à 60 % sur fond transparent.
ff -f lavfi -i "color=c=orange@0.6:size=384x384,format=rgba,pad=512:512:64:64:color=black@0.0" \
  -frames:v 1 "$out/logo-alpha.png"

# Caméscope AVCHD : MPEG-TS, 1080i entrelacé, AC-3, horloge qui commence à 1 h, 4 s.
ff -f lavfi -i testsrc2=size=1920x1080:rate=50 -f lavfi -i "$beep" -t 4 \
  -vf "tinterlace=interleave_top,setfield=tff" -c:v libx264 -flags +ildct+ilme -x264opts tff=1 \
  -g 12 -bf 2 -b:v 1M -pix_fmt yuv420p -c:a ac3 -b:a 96k -output_ts_offset 3600 -f mpegts "$out/avchd-interlaced.mts"

du -ch "$out"/* | tail -1
