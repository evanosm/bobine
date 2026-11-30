#!/bin/bash
# Usage : make.sh <dossier raw> <dossier sortie>
set -e
RAW="$1"; OUT="$2"; mkdir -p "$OUT" "$OUT/wav"

# id|source|début s|durée s|fondu de sortie s
LIST='whoosh|whoosh2_0.wav|0.65|1.2|0.25
swish-1|swishes/swishes/swish-9.wav|0|0.2|0.05
swish-2|swishes/swishes/swish-7.wav|0|0.19|0.05
swish-3|swishes/swishes/swish-3.wav|0|0.145|0.04
pop-1|3pops/3pops/pop1.ogg|0|0.4|0.05
pop-2|3pops/3pops/pop2.ogg|0|0.29|0.04
pop-3|3pops/3pops/pop3.ogg|0|0.32|0.04
boom|explosion.wav|0|0.95|0.2
impact|qubodup-crash.ogg|0|0.58|0.1
ding|bell_ding1.wav|0|1.3|0.5
ding-2|bell_ding3.wav|0|1.3|0.5
bell|bell_ding2.wav|0|1.3|0.5
check|Accept%20UI%20Menu.flac|0|0.8|0.3
error|Decline%20UI%20Menu.flac|0|0.8|0.3
shutter|photo.ogg|0|0.88|0.05
cash|snd_purchase_0.wav|0|1.4|0.3
coin|coin_drop.wav|0.38|0.7|0.2
laugh|group_giggling.ogg|0.1|1.6|0.4'

while IFS='|' read -r id src ss dur fade; do
  fo=$(awk "BEGIN{print $dur - $fade}")
  ffmpeg -v error -y -ss "$ss" -t "$dur" -i "$RAW/$src" -ac 1 -ar 48000 \
    -af "afade=t=in:d=0.004,afade=t=out:st=$fo:d=$fade" "$OUT/wav/$id.wav"
done <<< "$LIST"

# Sons synthétiques (CC0, générés ici) : montée de bruit et sinus, et clic.
ffmpeg -v error -y -f lavfi -i "aevalsrc='(0.6*sin(2*PI*(200*t+600*t*t))+0.5*(random(0)*2-1)*t/1.6)*pow(t/1.6,2)':d=1.6:s=48000" -ac 1 -af "volume=0.4,afade=t=in:d=0.01,afade=t=out:st=1.595:d=0.005" "$OUT/wav/riser.wav"
ffmpeg -v error -y -f lavfi -i "aevalsrc='(random(0)*2-1)*exp(-t*500)*0.8+0.5*sin(2*PI*1800*t)*exp(-t*350)':d=0.06:s=48000" -ac 1 "$OUT/wav/click.wav"

for w in "$OUT"/wav/*.wav; do
  id=$(basename "$w" .wav)
  peak=$(ffmpeg -v info -i "$w" -af volumedetect -f null - 2>&1 | grep -o 'max_volume: [-0-9.]*' | cut -d' ' -f2)
  gain=$(awk "BEGIN{print -1.6 - ($peak)}")
  ffmpeg -v error -y -i "$w" -af "volume=${gain}dB" -c:a libopus -b:a 56k -application audio "$OUT/$id.opus"
  after=$(ffmpeg -v info -i "$OUT/$id.opus" -af volumedetect -f null - 2>&1 | grep -o 'max_volume: [-0-9.]*' | cut -d' ' -f2)
  echo "$id gain=$gain peak_after_opus=$after size=$(stat -f%z "$OUT/$id.opus")"
done
