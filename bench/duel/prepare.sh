#!/usr/bin/env bash
# Prépare les médias du banc en duel dans bench/duel/media/ (hors git), sans rien retranscrire :
# rushes Wesur (C0006 à C0008) liés depuis leur dossier, avec le transcript corrigé, le sommaire, les
# signaux et le dossier du modèle vidéo que l'app a déjà faits (cache lu, jamais modifié). Les ids
# de média du dossier sont réécrits en ids du banc (assur-1…). Le gaming et le podcast se lient seuls.
#
#   bench/duel/prepare.sh [dossier des rushes Wesur, ~/Downloads par défaut]
set -euo pipefail
cd "$(dirname "$0")/../.."
rushes="${1:-$HOME/Downloads}"
cache="${BOBINE_CACHE:-$HOME/Library/Caches/dev.editor.poc/media}"
out=bench/duel/media
mkdir -p "$out"

link() { [ -e "$2" ] || ln -s "$1" "$2"; }

n=1
for clip in C0006 C0007 C0008; do
  src="$rushes/$clip.MP4"
  id="assur-$n"; n=$((n + 1))
  [ -f "$src" ] || { echo "manque $src"; continue; }
  link "$src" "$out/$clip.MP4"
  size=$(stat -f %z "$src")
  key=$(ls "$cache" | grep -m1 "^$size-.*\.transcript\.json$" | sed 's/\.transcript\.json$//' || true)
  [ -n "$key" ] || { echo "$clip : pas de transcript dans le cache de l'app (le transcrire dans Bobine)"; continue; }
  cp "$cache/$key.transcript.json" "$out/$clip.json"
  [ -f "$cache/$key.outline.json" ] && cp "$cache/$key.outline.json" "$out/$clip.outline.json"
  [ -f "$cache/$key.signals.json" ] && cp "$cache/$key.signals.json" "$out/$clip.signals.json"
  if [ -f "$cache/$key.dossier-v1.json" ]; then
    jq --arg id "$id" '.media = $id
      | .lines |= map(.media = $id | .id = ($id + "#" + (.id | split("#") | last)))
      | .moments |= map(.media = $id) | .shots |= map(.media = $id)' \
      "$cache/$key.dossier-v1.json" > "$out/$clip.dossier-v1.json"
  fi
  echo "$clip -> $id : transcript, sommaire, signaux, dossier"
done

link "$PWD/bench/brut/gaming-vod.mp4" "$out/gaming-vod.mp4"
for f in podcast-live.mp4 podcast-live.json podcast-live.outline.json podcast-live.signals.json; do
  [ -f "bench/perception/media/$f" ] && link "$PWD/bench/perception/media/$f" "$out/$f"
done
echo "Prêt. Puis : cargo test --release -p bobine --test duel duel_media_are_ready -- --ignored --nocapture"
