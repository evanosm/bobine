#!/usr/bin/env bash
# Essai 0.9 (lot 1) : copie un plan HF de court-viral dans ui/public/hf-probe/ (hors git) pour la sonde du viewer.
#   scripts/hf-probe.sh [dossier hf] [page]   puis   VITE_HF_PROBE=<page> just dev
# Le runtime HyperFrames (seek déterministe) et probe.js sont chargés avant les scripts de la page.
set -euo pipefail
hf="${1:-../court-viral/hf}"
page="${2:-band-overlay.html}"
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/ui/public/hf-probe"
runtime="$(find ~/.npm/_npx -path '*hyperframes/dist/hyperframe.runtime.iife.js' 2>/dev/null | head -1)"
[ -n "$runtime" ] || { echo "runtime HyperFrames introuvable : lancer une fois npx hyperframes@0.10.21" >&2; exit 1; }
mkdir -p "$out"
rsync -a --delete --exclude '*.mp4' --exclude '*.mov' --exclude 'rush/' "$hf/assets/" "$out/assets/"
cp "$runtime" "$out/runtime.js"
cp "$root/ui/src/dev/hfProbe/probe.js" "$out/probe.js"
sed 's#<head>#<head><script src="runtime.js"></script><script src="probe.js"></script>#' "$hf/$page" > "$out/$page"
echo "$out/$page"
