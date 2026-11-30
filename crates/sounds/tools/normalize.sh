#!/bin/bash
# Passe 2 : ramène la crête APRÈS Opus à -1,0 dBFS (± 0,1)
OUT="$1"
for w in "$OUT"/wav/*.wav; do
  id=$(basename "$w" .wav)
  peak=$(ffmpeg -v info -i "$w" -af volumedetect -f null - 2>&1 | grep -o 'max_volume: [-0-9.]*' | cut -d' ' -f2)
  gain=$(awk "BEGIN{print -1.0 - ($peak)}")
  for i in 1 2 3; do
    ffmpeg -v error -y -i "$w" -af "volume=${gain}dB" -c:a libopus -b:a 56k -application audio "$OUT/$id.opus"
    after=$(ffmpeg -v info -i "$OUT/$id.opus" -af volumedetect -f null - 2>&1 | grep -o 'max_volume: [-0-9.]*' | cut -d' ' -f2)
    gain=$(awk "BEGIN{print $gain + (-1.0 - ($after))}")
  done
  echo "$id peak=$after size=$(stat -f%z "$OUT/$id.opus")"
done
