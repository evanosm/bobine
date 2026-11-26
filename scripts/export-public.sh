#!/usr/bin/env bash
# Export d'une version vers le dépôt PUBLIC `evanosm/bobine` (knowledge/15 §9, docs/release/open-source.md).
#
#   scripts/export-public.sh <ref> <clone-du-dépôt-public> [--push]
#
# 1. `git archive <ref>` sans les fichiers privés (liste EXCLUDES ci-dessous), dans un dossier temporaire ;
# 2. contrôles : gitleaks, adresses e-mail, valeurs privées connues (.env.app, $HOME, e-mail git) ; le moindre
#    résultat non listé dans les exceptions arrête l'export ;
# 3. remplace le contenu du clone (sauf .git) par l'export et commite « Bobine <version> » avec l'identité
#    publique (adresse noreply de GitHub, jamais l'e-mail personnel) ;
# 4. pousse `main` seulement avec --push. Jamais de tag d'ici : le tag `v<version>` est
#    créé par la CI de release du dépôt public, déclenchée par ce push.
set -euo pipefail

PUBLIC_REPO="evanosm/bobine"
AUTHOR_NAME="Evan Osmont"
AUTHOR_EMAIL="24658646+evanosm@users.noreply.github.com"

# Fichiers et dossiers du dépôt privé qui ne partent JAMAIS dans l'export, avec la raison.
EXCLUDES=(
  CLAUDE.md                       # consignes de l'agent de code : notes internes, services, comptes
  .claude                         # règles et skills de l'agent : id du projet PostHog, réglages des services
  .agents                         # skills tiers de l'agent (outillage local, pas du code de Bobine)
  skills-lock.json                # verrou de ces skills
  .mcp.json                       # référence du projet Supabase hébergé
  .github/dependabot.yml          # le dépôt public n'accepte aucune branche : Dependabot y échouerait
  knowledge/13-business.md        # coûts, marges, scénarios de revenus
  knowledge/09-studio-cloud.md    # repère de rentabilité et revenu personnel visé
  knowledge/15-open-source-et-licence.md # stratégie de revenus (ce qui reste fermé, commission, dons) : à publier sur décision
  docs/ia                         # perception et styles de Bob : restent côté serveur (knowledge/15 §3)
  docs/audit                      # audits internes (sécurité, UX) et leurs captures
  docs/audit-final.md             # audit interne du POC
  docs/milestones/V8.md           # comptes et ids des services (Paddle, Cloudflare, Resend, Worker)
  ui/src/assets/fonts/Satoshi-Variable.woff2 # licence ITF FFL : diffusion par un dépôt public interdite
)

# Adresses e-mail admises dans l'export : domaines réservés aux exemples, faux domaines des tests,
# noms d'images « @2x » que la recherche prend pour des adresses, et l'adresse publique des commits (ci-dessus).
EMAIL_ALLOWED='@(example\.(com|org|net)|exemple\.(fr|com)|b\.fr|domain\.com|domaine\.fr)$|@[0-9]x\.(png|jpg|webp|avif)$|:24658646\+evanosm@users\.noreply\.github\.com$'

usage() {
  echo "Usage : $0 <ref> <clone-du-dépôt-public> [--push]" >&2
  exit 2
}

push=false
args=()
for arg in "$@"; do
  case "$arg" in
    --push) push=true ;;
    -*) usage ;;
    *) args+=("$arg") ;;
  esac
done
[ "${#args[@]}" -eq 2 ] || usage
ref="${args[0]}"
clone="${args[1]}"

root="$(git rev-parse --show-toplevel)"
command -v gitleaks >/dev/null || { echo "gitleaks introuvable (brew install gitleaks)" >&2; exit 1; }
git -C "$root" rev-parse --verify --quiet "$ref^{commit}" >/dev/null || { echo "Ref inconnue : $ref" >&2; exit 1; }

# --- Le clone vise bien le dépôt public, sur main -----------------------------------------------------
[ -d "$clone/.git" ] || { echo "Pas un clone git : $clone (gh repo clone $PUBLIC_REPO <dossier>)" >&2; exit 1; }
origin="$(git -C "$clone" remote get-url origin)"
case "$origin" in
  *github.com[:/]"$PUBLIC_REPO" | *github.com[:/]"$PUBLIC_REPO".git) ;;
  *) echo "Le clone vise $origin, pas $PUBLIC_REPO" >&2; exit 1 ;;
esac
branch="$(git -C "$clone" symbolic-ref --short HEAD)"
if [ "$branch" != main ]; then
  # Dépôt vide fraîchement cloné : la branche n'existe pas encore, on la nomme main.
  if git -C "$clone" rev-parse --verify --quiet HEAD >/dev/null; then
    echo "Le clone est sur $branch, pas main" >&2
    exit 1
  fi
  git -C "$clone" symbolic-ref HEAD refs/heads/main
fi
if [ -n "$(git -C "$clone" status --porcelain)" ]; then
  echo "Le clone a des changements non commités : $clone" >&2
  exit 1
fi

# --- 1. Archive sans les fichiers privés ---------------------------------------------------------------
export_dir="$(mktemp -d "${TMPDIR:-/tmp}/bobine-export.XXXXXX")"
pathspec=(.)
for path in "${EXCLUDES[@]}"; do pathspec+=(":(exclude)$path"); done
git -C "$root" archive --format=tar "$ref" -- "${pathspec[@]}" | tar -x -C "$export_dir"
version="$(jq -r .version "$export_dir/crates/app/tauri.conf.json")"
echo "Export de $ref (Bobine $version) dans $export_dir"

# --- 2. Contrôles ------------------------------------------------------------------------------------------
failed=false
fail() {
  echo "ÉCHEC : $1" >&2
  failed=true
}

for path in "${EXCLUDES[@]}"; do
  [ ! -e "$export_dir/$path" ] || fail "$path est encore dans l'export"
done
sensitive_files="$(cd "$export_dir" && find . -type f \( -name '.env*' ! -name '.env.app.example' -o -name '*.pem' \
  -o -name '*.p12' -o -name '*.pfx' -o -name '*.key' -o -name '*.dev.vars' -o -name '*.woff2' -path '*Satoshi*' \))"
[ -z "$sensitive_files" ] || fail "fichiers sensibles :"$'\n'"$sensitive_files"

# gitleaks : exceptions commentées dans export-public.gitleaksignore.
if ! (cd "$export_dir" && gitleaks dir . --no-banner --redact --log-level warn \
  --gitleaks-ignore-path "$root/scripts/export-public.gitleaksignore" --report-path "$export_dir.gitleaks.json"); then
  fail "gitleaks a trouvé des secrets (rapport : $export_dir.gitleaks.json)"
fi

# Adresses e-mail : toute adresse hors des domaines d'exemple arrête l'export.
# grep (et pas rg) : présent partout ; -I saute les fichiers binaires, -r lit aussi les fichiers cachés.
emails="$(cd "$export_dir" && grep -rIEno '[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}' . \
  | grep -Ev -e "$EMAIL_ALLOWED" || true)"
[ -z "$emails" ] || fail "adresses e-mail :"$'\n'"$emails"

# Valeurs privées connues : dossier personnel, e-mail git, services de .env.app (jamais écrites dans ce script).
private_values=("$HOME/")
git_email="$(git -C "$root" config user.email || true)"
case "$git_email" in *noreply*|"") ;; *) private_values+=("$git_email") ;; esac
if [ -f "$root/.env.app" ]; then
  while IFS='=' read -r key value; do
    case "$key" in
      BOBINE_SUPABASE_URL)
        host="${value#*://}"
        private_values+=("${host%%.*}") ;;
      BOBINE_SUPABASE_ANON_KEY | BOBINE_POSTHOG_KEY | BOBINE_ENTITLEMENT_PUBLIC_KEY)
        [ "${#value}" -lt 12 ] || private_values+=("$value") ;;
    esac
  done < "$root/.env.app"
fi
for value in "${private_values[@]}"; do
  [ "${#value}" -ge 8 ] || continue
  hits="$(cd "$export_dir" && grep -rIlF -- "$value" . || true)"
  [ -z "$hits" ] || fail "valeur privée (${value:0:6}…) trouvée dans :"$'\n'"$hits"
done

# Identifiants de services en clair (Paddle, PostHog, Supabase, Anthropic).
ids="$(cd "$export_dir" && grep -rIEno \
  -e '(pri|pro|ctm|sub|txn|ntfset|apikey|add|biz|dsc|adj)_01[a-z0-9]{24}' \
  -e 'ph[cx]_[A-Za-z0-9]{20,}' -e 'sb_(secret|publishable)_[A-Za-z0-9_-]{16,}' \
  -e '[a-z]{20}\.supabase\.co' -e 'sk-ant-[A-Za-z0-9_-]{16,}' . || true)"
[ -z "$ids" ] || fail "identifiants de services :"$'\n'"$ids"

if [ "$failed" = true ]; then
  echo "Export arrêté : corriger la source (ou justifier une exception dans ce script), puis relancer." >&2
  exit 1
fi
echo "Contrôles passés (gitleaks, e-mails, valeurs privées, identifiants de services)."

# --- 3. Remplacement du contenu du clone et commit ---------------------------------------------------------
rsync -a --delete --exclude /.git "$export_dir/" "$clone/"
git -C "$clone" add -A
if git -C "$clone" diff --cached --quiet; then
  echo "Rien de nouveau par rapport au dernier export."
else
  # Identité publique imposée (auteur ET committeur), sans signature liée à une autre adresse.
  GIT_AUTHOR_NAME="$AUTHOR_NAME" GIT_AUTHOR_EMAIL="$AUTHOR_EMAIL" \
    GIT_COMMITTER_NAME="$AUTHOR_NAME" GIT_COMMITTER_EMAIL="$AUTHOR_EMAIL" \
    git -C "$clone" -c commit.gpgsign=false commit --quiet -m "Bobine $version"
  echo "Commit « Bobine $version » dans $clone :"
  git -C "$clone" log -1 --format='  %h %an <%ae>'
  git -C "$clone" show --stat --format= HEAD | tail -n 1
fi

# --- 4. Publication (seulement sur demande) ----------------------------------------------------------------
if [ "$push" = true ]; then
  git -C "$clone" push origin main
  echo "Poussé sur $PUBLIC_REPO : la CI de release publie v$version dans ses releases."
else
  echo "Rien n'est poussé. Relire le clone, puis : git -C \"$clone\" push origin main (ou relancer avec --push)."
fi
