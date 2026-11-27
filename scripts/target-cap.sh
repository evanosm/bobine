#!/usr/bin/env bash
# Garde `target/` sous un plafond (5 Go par défaut, `TARGET_CAP_GB`). Lancé au début des recettes
# qui compilent. Cargo ne supprime jamais ses anciennes compilations : sans ça, le dossier montait
# à 16 Go et a rempli le disque (2026-11-26).
#  1. Au-delà du plafond : vide les caches incrémentaux (recompilation de nos crates seulement).
#  2. Encore au-delà : supprime le build release (`just bench`, `just build` le refont).
#  3. Encore au-delà : `cargo clean` (tout se recompile au prochain build).
set -euo pipefail

cap_gb="${TARGET_CAP_GB:-5}"
dir="${CARGO_TARGET_DIR:-target}"
[ -d "$dir" ] || exit 0

size_gb() { du -sk "$dir" | awk '{ printf "%.1f", $1 / 1024 / 1024 }'; }
over() { awk -v s="$(size_gb)" -v c="$cap_gb" 'BEGIN { exit !(s > c) }'; }

over || exit 0
echo "target-cap : $dir fait $(size_gb) Go (plafond $cap_gb Go), caches incrémentaux vidés"
find "$dir" -maxdepth 2 -type d -name incremental -prune -exec rm -r {} +
over || exit 0
if [ -d "$dir/release" ]; then
  echo "target-cap : encore $(size_gb) Go, build release supprimé"
  cargo clean --release --target-dir "$dir" -q
  over || exit 0
fi
echo "target-cap : encore $(size_gb) Go, cargo clean (le prochain build repart de zéro)"
cargo clean --target-dir "$dir" -q
