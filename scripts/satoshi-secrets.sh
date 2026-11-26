#!/usr/bin/env bash
# Pose la police Satoshi en deux secrets GitHub sur le dépôt public, pour la CI de release
# (.github/workflows/release.yml, étape « Police Satoshi »). Sa licence (ITF FFL) interdit de la
# diffuser dans un dépôt public : elle n'est pas dans l'export, la CI la reconstitue.
# Un secret fait 48 Ko au plus : le base64 du fichier (~57 Ko) est coupé en deux.
#
#   scripts/satoshi-secrets.sh [dépôt]    # dépôt par défaut : evanosm/bobine
set -euo pipefail

repo="${1:-evanosm/bobine}"
root="$(cd "$(dirname "$0")/.." && pwd)"
font="$root/ui/src/assets/fonts/Satoshi-Variable.woff2"
expected="e739aff9b4d02c264341d6d4872edcda28e79373aeda936f659566a1cd3eb47f" # = SATOSHI_SHA256 de release.yml

[ -f "$font" ] || { echo "Police introuvable : $font" >&2; exit 1; }
sum="$(shasum -a 256 "$font" | cut -d' ' -f1)"
[ "$sum" = "$expected" ] || { echo "Empreinte inattendue ($sum) : mettre à jour SATOSHI_SHA256 dans release.yml" >&2; exit 1; }

b64="$(base64 < "$font" | tr -d '\n')"
half=$(( (${#b64} + 1) / 2 ))
part1="${b64:0:half}"
part2="${b64:half}"
for part in "$part1" "$part2"; do
  [ "${#part}" -le 48000 ] || { echo "Morceau trop long pour un secret (${#part} caractères)" >&2; exit 1; }
done

# Le secret passe par l'entrée standard : il n'apparaît ni dans la ligne de commande ni dans l'historique.
printf '%s' "$part1" | gh secret set SATOSHI_WOFF2_B64_1 --repo "$repo"
printf '%s' "$part2" | gh secret set SATOSHI_WOFF2_B64_2 --repo "$repo"
echo "SATOSHI_WOFF2_B64_1 et SATOSHI_WOFF2_B64_2 posés sur $repo (${#b64} caractères en base64)."
