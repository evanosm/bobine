#!/usr/bin/env bash
# Page du dépôt public des téléchargements (evanosm/bobine-releases) :
# - tableau des fichiers par système en tête des notes de la release ;
# - pour une version stable qui est la dernière : README (cartes par système, fichiers, nouveautés
#   lues sur https://genez.app/bobine/nouveautes.json, publiées par le dépôt genez) et ses images (.github/page/).
# Lancé par la CI après chaque release. À la main (gh connecté, droits d'écriture sur le dépôt) :
#   scripts/release-page/publish.sh evanosm/bobine-releases v0.1.0
set -euo pipefail

repo=$1
tag=$2
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
version=${tag#v}
notes_version=${version%%-*}
work=$(mktemp -d)

gh release view "$tag" -R "$repo" --json assets,body,publishedAt,isPrerelease > "$work/release.json"

# Fichiers téléchargeables par système : nom, taille en Mo (virgule française), lien, rôle.
jq '
  def mo: (. / 100000 | round / 10 | tostring | sub("\\."; ",")) + " Mo";
  def os: if test("\\.dmg$|\\.app\\.tar\\.gz$") then "mac"
          elif test("\\.exe$|\\.msi$") then "windows"
          elif test("\\.AppImage$|\\.deb$|\\.rpm$") then "linux" else null end;
  def role: if test("\\.dmg$") then "Installeur"
            elif test("\\.app\\.tar\\.gz$") then "Mise à jour automatique (inutile à la main)"
            elif test("\\.exe$|\\.msi$") then "Installeur"
            elif test("\\.AppImage$") then "Toutes distributions, sans installation"
            elif test("\\.deb$") then "Debian, Ubuntu et dérivées"
            else "Paquet" end;
  def ext: if test("\\.app\\.tar\\.gz$") then ".app.tar.gz" else (capture("(?<e>\\.[^.]+)$").e) end;
  [.assets[] | select(.name | test("\\.sig$|\\.json$|bobine-mcp") | not)
   | {name, os: (.name | os), size: (.size | mo), url, role: (.name | role), ext: (.name | ext),
      button: (.name | test("\\.app\\.tar\\.gz$") | not)}
   | select(.os)] | sort_by(.os as $o | ["mac", "windows", "linux"] | index($o))
' "$work/release.json" > "$work/files.json"

# Bouton shields.io « Télécharger | .dmg · 29,8 Mo » (les tirets s'écrivent -- dans une étiquette).
buttons() {
  jq -r --arg os "$1" '
    [.[] | select(.os == $os and .button)
     | "<a href=\"\(.url)\"><img src=\"https://img.shields.io/badge/T%C3%A9l%C3%A9charger-\("\(.ext) · \(.size)" | gsub("-"; "--") | @uri)-FF2E48?style=for-the-badge\" alt=\"Télécharger \(.name)\"></a>"]
    | if length == 0 then "<sub><i>Pas de fichier pour cette version</i></sub>" else join("<br>\n") end
  ' "$work/files.json"
}
table() {
  jq -r --arg os "$1" '
    [.[] | select(.os == $os)] as $f
    | if ($f | length) == 0 then "_Pas de fichier pour cette version._"
      else (["| Fichier | Taille | Usage |", "| :-- | --: | :-- |"]
            + [$f[] | "| [`\(.name)`](\(.url)) | \(.size) | \(.role) |"]) | join("\n") end
  ' "$work/files.json"
}

# 1. Notes de la release : le tableau remplace celui d'un passage précédent (entre les marqueurs).
{
  echo "<!-- fichiers -->"
  echo "### Télécharger"
  echo
  echo "| Système | Fichier | Taille |"
  echo "| :-- | :-- | --: |"
  jq -r '
    {mac: "macOS, puce Apple", windows: "Windows 10 ou 11", linux: "Linux x86_64"} as $label
    | .[] | select(.button) | "| **\($label[.os])** | [`\(.name)`](\(.url)) | \(.size) |"
  ' "$work/files.json"
  echo
  echo "<sub>Une fois installée, Bobine se met à jour toute seule. Les fichiers \`.sig\` et \`latest.json\` servent à ces mises à jour.</sub>"
  echo "<!-- /fichiers -->"
} > "$work/downloads.md"
# $(...) retire les lignes vides de fin : une seule ligne vide sépare les notes du tableau.
notes=$(jq -r .body "$work/release.json" | awk '/<!-- fichiers -->/{skip=1} !skip{print} /<!-- \/fichiers -->/{skip=0}')
{ printf '%s\n\n' "$notes"; cat "$work/downloads.md"; } > "$work/body.md"

# 2. README : seulement pour la dernière version stable (une bêta ou une ancienne version ne le touche pas).
latest=$(gh release view -R "$repo" --json tagName -q .tagName)
readme=yes
if [ "$(jq -r .isPrerelease "$work/release.json")" = "true" ] || [ "$latest" != "$tag" ]; then
  readme=
fi

curl -fsSL https://genez.app/bobine/nouveautes.json | jq --arg v "$notes_version" '.versions[] | select(.version == $v)' > "$work/news.json"
if [ ! -s "$work/news.json" ]; then
  echo '{"title":"Corrections et améliorations","summary":"","items":[]}' > "$work/news.json"
fi

jq -n -r \
  --rawfile tpl "$here/README.template.md" \
  --slurpfile news "$work/news.json" \
  --slurpfile rel "$work/release.json" \
  --arg repo "$repo" --arg tag "$tag" --arg version "$version" \
  --arg mac_buttons "$(buttons mac)" --arg windows_buttons "$(buttons windows)" --arg linux_buttons "$(buttons linux)" \
  --arg mac_table "$(table mac)" --arg windows_table "$(table windows)" --arg linux_table "$(table linux)" '
  def frdate: (.[0:10] | strptime("%Y-%m-%d")) as $d
    | ["janvier","février","mars","avril","mai","juin","juillet","août","septembre","octobre","novembre","décembre"] as $m
    | "\($d[2]) \($m[$d[1]]) \($d[0])";
  ($news[0]) as $n
  | {
      REPO: $repo, TAG: $tag, VERSION: $version,
      DATE_BADGE: ($rel[0].publishedAt | frdate | gsub("-"; "--") | @uri),
      TITLE: $n.title, SUMMARY: $n.summary,
      ITEMS: ([$n.items[] | "- **\(.area).** \(.text)"] | join("\n")),
      MAC_BUTTONS: $mac_buttons, WINDOWS_BUTTONS: $windows_buttons, LINUX_BUTTONS: $linux_buttons,
      MAC_TABLE: $mac_table, WINDOWS_TABLE: $windows_table, LINUX_TABLE: $linux_table
    } as $vars
  | reduce ($vars | to_entries[]) as $e ($tpl; split("{{\($e.key)}}") | join($e.value))
' > "$work/README.md"

if grep -q '{{' "$work/README.md"; then
  echo "Variable non remplacée dans le README :" >&2
  grep -n '{{' "$work/README.md" >&2
  exit 1
fi

# Essai à blanc : DRY_RUN=1 laisse les notes et le README dans un dossier temporaire, sans rien publier.
if [ -n "${DRY_RUN:-}" ]; then
  echo "Essai : $work/body.md${readme:+ et $work/README.md}"
  exit 0
fi

gh release edit "$tag" -R "$repo" --notes-file "$work/body.md" > /dev/null
echo "Notes de $tag : tableau des fichiers à jour."
if [ -z "$readme" ]; then
  echo "README inchangé : $tag n'est pas la dernière version stable ($latest)."
  exit 0
fi

# Écrit un fichier du dépôt par l'API (pas de clone) s'il a changé : le sha d'un fichier dans
# l'API est celui de `git hash-object`.
put() {
  local path=$1 file=$2 remote local_sha
  remote=$(gh api "repos/$repo/contents/$path" -q .sha 2>/dev/null || true)
  local_sha=$(git hash-object "$file")
  if [ "$remote" = "$local_sha" ]; then return; fi
  local args=(-X PUT "repos/$repo/contents/$path" -f "message=Page : $path ($tag)" -f "content=$(base64 < "$file" | tr -d '\n')")
  if [ -n "$remote" ]; then args+=(-f "sha=$remote"); fi
  gh api "${args[@]}" > /dev/null
  echo "Mis à jour : $path"
}

put .github/page/banner-dark.svg "$here/banner-dark.svg"
put .github/page/banner-light.svg "$here/banner-light.svg"
for f in "$here"/os/*.svg; do put ".github/page/os/$(basename "$f")" "$f"; done
put README.md "$work/README.md"
echo "README de $repo à jour pour $tag."
