#!/usr/bin/env bash
# Programme de rendu HyperFrames pour le développement (0.9, lot 2d) :
#   BOBINE_HF_RENDER="$PWD/scripts/hf-render.sh" just dev
# L'app l'appelle comme `hyperframes render ...`. La version suit celle du banc (court-viral).
# Le programme compilé livré avec l'app le remplace au lot 2f.
set -euo pipefail
exec npx --yes hyperframes@0.10.21 "$@"
