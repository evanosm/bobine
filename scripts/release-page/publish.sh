#!/usr/bin/env bash
# Tableau des fichiers par système en tête des notes d'une release du dépôt public (evanosm/bobine).
# Le README du dépôt est celui du code : ce script n'y touche pas (2026-11-26, fin de bobine-releases).
# Lancé par la CI après chaque release. À la main (gh connecté, droits d'écriture sur le dépôt) :
#   scripts/release-page/publish.sh evanosm/bobine v0.3.5      (DRY_RUN=1 : essai sans écriture)
set -euo pipefail

repo=$1
tag=$2
work=$(mktemp -d)

gh release view "$tag" -R "$repo" --json assets,body > "$work/release.json"

# Installeurs par système : nom, taille en Mo (virgule française), lien. Les fichiers de mise à jour
# automatique (.sig, latest.json, .app.tar.gz) et la passerelle MCP ne sont pas listés.
jq '
  def mo: (. / 100000 | round / 10 | tostring | sub("\\."; ",")) + " Mo";
  def os: if test("\\.dmg$") then "mac"
          elif test("\\.exe$|\\.msi$") then "windows"
          elif test("\\.AppImage$|\\.deb$|\\.rpm$") then "linux" else null end;
  [.assets[] | select(.name | test("\\.sig$|\\.json$|\\.app\\.tar\\.gz$|bobine-mcp") | not)
   | {name, os: (.name | os), size: (.size | mo), url}
   | select(.os)] | sort_by(.os as $o | ["mac", "windows", "linux"] | index($o))
' "$work/release.json" > "$work/files.json"

# Le tableau remplace celui d'un passage précédent (entre les marqueurs).
{
  echo "<!-- fichiers -->"
  echo "### Télécharger"
  echo
  echo "| Système | Fichier | Taille |"
  echo "| :-- | :-- | --: |"
  jq -r '
    {mac: "macOS, puce Apple", windows: "Windows 10 ou 11", linux: "Linux x86_64"} as $label
    | .[] | "| **\($label[.os])** | [`\(.name)`](\(.url)) | \(.size) |"
  ' "$work/files.json"
  echo
  echo "<sub>Une fois installée, Bobine se met à jour toute seule. Les fichiers \`.sig\` et \`latest.json\` servent à ces mises à jour.</sub>"
  echo "<!-- /fichiers -->"
} > "$work/downloads.md"
# $(...) retire les lignes vides de fin : une seule ligne vide sépare les notes du tableau.
notes=$(jq -r .body "$work/release.json" | awk '/<!-- fichiers -->/{skip=1} !skip{print} /<!-- \/fichiers -->/{skip=0}')
{ printf '%s\n\n' "$notes"; cat "$work/downloads.md"; } > "$work/body.md"

if [ -n "${DRY_RUN:-}" ]; then
  echo "Essai : $work/body.md"
  exit 0
fi

gh release edit "$tag" -R "$repo" --notes-file "$work/body.md" > /dev/null
echo "Notes de $tag : tableau des fichiers à jour."
