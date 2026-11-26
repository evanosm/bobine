#!/usr/bin/env bash
# Génère les médias de test synthétiques dans bench/media (voir bench/media/README.md).
# Demande un ffmpeg avec libx264 : outil de génération seulement, jamais livré avec l'app.
set -euo pipefail
cd "$(dirname "$0")/.."
out=bench/media
mkdir -p "$out"

ffmpeg -hide_banner -encoders 2>/dev/null | grep -q libx264 || { echo "ffmpeg sans libx264"; exit 1; }
beep="sine=frequency=1000:sample_rate=48000,volume='if(lt(mod(t,1),0.1),1,0)':eval=frame"

gen() {
  local name=$1; shift
  if [ -f "$out/$name" ]; then echo "ok  $name (déjà présent)"; return; fi
  echo "... $name"
  ffmpeg -hide_banner -loglevel error -y "$@" "$out/$name"
}

gen test-4k30-h264.mp4 -f lavfi -i testsrc2=size=3840x2160:rate=30 -f lavfi -i "$beep" \
  -t 120 -c:v libx264 -preset veryfast -profile:v high -pix_fmt yuv420p -b:v 45M -c:a aac -b:a 192k -movflags +faststart
gen test-1080p60-h264.mp4 -f lavfi -i testsrc2=size=1920x1080:rate=60 -f lavfi -i "$beep" \
  -t 30 -c:v libx264 -preset veryfast -pix_fmt yuv420p -b:v 12M -c:a aac -b:a 192k
# Lecture à haute cadence (0.3) : 4K60 et 1080p120, son de synchro.
gen test-4k60-h264.mp4 -f lavfi -i testsrc2=size=3840x2160:rate=60 -f lavfi -i "$beep" \
  -t 30 -c:v libx264 -preset veryfast -profile:v high -pix_fmt yuv420p -b:v 60M -c:a aac -b:a 192k -movflags +faststart
gen test-1080p120-h264.mp4 -f lavfi -i testsrc2=size=1920x1080:rate=120 -f lavfi -i "$beep" \
  -t 30 -c:v libx264 -preset veryfast -pix_fmt yuv420p -b:v 25M -c:a aac -b:a 192k -movflags +faststart
gen test-sync.mp4 -f lavfi -i "color=c=black:size=1920x1080:rate=30,drawbox=c=white:t=fill:enable='lt(mod(t,1),0.1)'" \
  -f lavfi -i "$beep" -t 60 -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -b:a 192k
gen test-1080p60-noaudio.mp4 -f lavfi -i testsrc2=size=1920x1080:rate=60 \
  -t 30 -c:v libx264 -preset veryfast -pix_fmt yuv420p -b:v 12M
# PNG avec transparence : fond transparent, carré orange semi-transparent.
gen test-logo-alpha.png -f lavfi \
  -i "color=c=orange@0.6:size=384x384,format=rgba,pad=512:512:64:64:color=black@0.0" -frames:v 1
# Musique MP3 à 44,1 kHz (teste aussi le resampling vers 48 kHz).
gen test-music.mp3 -f lavfi -i sine=frequency=440:sample_rate=44100 -t 60 -c:a libmp3lame -b:a 192k
# MP3 avec pochette (flux image ATTACHED_PIC) et tags : doit rester un média audio.
gen test-music-cover.mp3 -f lavfi -i sine=frequency=440:sample_rate=44100 -f lavfi -i color=c=red:size=300x300 \
  -map 0:a -map 1:v -frames:v 1 -t 10 -c:a libmp3lame -b:a 128k -c:v mjpeg -disposition:v attached_pic \
  -metadata title="Titre" -metadata artist="Artiste"
# Cadence variable : des frames à intervalles irréguliers, comme un smartphone.
gen test-vfr.mp4 -f lavfi -i "testsrc2=size=1280x720:rate=60,select='not(mod(n\,3))+not(mod(n\,5))'" \
  -t 20 -fps_mode vfr -c:v libx264 -preset veryfast -pix_fmt yuv420p
# Façon iPhone : 4K HEVC 10 bits HDR HLG, filmée à la verticale (rotation dans les métadonnées).
if [ ! -f "$out/test-iphone-hevc10-hlg.mov" ]; then
  gen iphone-raw.mov -f lavfi -i testsrc2=size=3840x2160:rate=30 -f lavfi -i "$beep" \
    -t 10 -c:v libx265 -preset ultrafast -pix_fmt yuv420p10le \
    -x265-params colorprim=bt2020:transfer=arib-std-b67:colormatrix=bt2020nc:log-level=error \
    -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -tag:v hvc1 -c:a aac -b:a 192k
  # -display_rotation est une option d'entrée, sens anti-horaire : -90 = pivoter de 90° horaire.
  ffmpeg -hide_banner -loglevel error -y -display_rotation:v:0 -90 -i "$out/iphone-raw.mov" -c copy \
    "$out/test-iphone-hevc10-hlg.mov"
  rm "$out/iphone-raw.mov"
fi
# Interview parlée (M5) : voix de synthèse française (`say` sur macOS), silences et « euh ».
if [ ! -f "$out/test-interview.wav" ] && command -v say >/dev/null 2>&1; then
  say -v Thomas -o "$out/interview.aiff" "Bonjour et bienvenue dans cette interview de test. [[slnc 1200]] \
Aujourd'hui, euh, nous allons parler du montage vidéo. [[slnc 900]] \
Le montage, c'est l'art de choisir les bons moments. [[slnc 1500]] \
Il faut, euh, couper les silences et garder le rythme. [[slnc 800]] \
Une bonne interview respire, mais elle ne traîne pas. [[slnc 2000]] \
Les hésitations sont naturelles, euh, mais on peut les retirer. [[slnc 1000]] \
Le logiciel détecte la parole et propose les coupes. [[slnc 1300]] \
L'utilisateur garde toujours le dernier mot. [[slnc 1100]] \
Merci de nous avoir écoutés, et à bientôt."
  ffmpeg -hide_banner -loglevel error -y -i "$out/interview.aiff" -ar 48000 -ac 1 "$out/test-interview.wav"
  rm "$out/interview.aiff"
fi
[ -f "$out/corrupt.mp4" ] || head -c 200000 "$out/test-1080p60-h264.mp4" > "$out/corrupt.mp4"
echo "Médias de test prêts dans $out"
# Caméscope AVCHD (.MTS) : MPEG-TS, H.264 1080i entrelacé, AC-3, horloge qui commence à ~1 h.
gen test-avchd.mts -f lavfi -i testsrc2=size=1920x1080:rate=50 -f lavfi -i "$beep" -t 20 \
  -vf "tinterlace=interleave_top,setfield=tff" -c:v libx264 -flags +ildct+ilme -x264opts tff=1 \
  -g 12 -bf 2 -pix_fmt yuv420p -c:a ac3 -b:a 256k -output_ts_offset 3600 -f mpegts
