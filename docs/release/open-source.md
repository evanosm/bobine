# Publication open source

Décision : `knowledge/15-open-source-et-licence.md` (AGPL-3.0-or-later, exception des plugins, CLA, marque).

## Deux dépôts, un export par version

| Dépôt | Rôle | CI |
| :-- | :-- | :-- |
| `evanosm/bobine-dev` (privé) | travail quotidien, historique complet, fichiers privés | CI de push (Ubuntu) ; release seulement à la main |
| `evanosm/bobine` (public) | un commit `Bobine <version>` par version, sans historique privé ; releases (installeurs, `latest.json`, canal `beta-channel`, tag `v<version>`) et issues `retour` | CI de push (Ubuntu) ; release à chaque push sur `main` (minutes gratuites sur les 3 OS) |

Le dépôt public est protégé par des rulesets : ni force push ni suppression, aucune branche hors de `main` ; seul un
administrateur pousse sur `main` (l'export), pas le jeton de la CI ; seuls les tags `v*` et `beta-channel` se créent, et
aucun tag ne se déplace ni ne se supprime.
Le tag de version est créé par la release, sur le commit compilé.

`evanosm/bobine-releases` (2026-11-19 au 2026-11-26) : ancien dépôt des téléchargements, abandonné quand le code est
devenu public (un seul utilisateur, l'auteur). Les versions 0.1.0 à 0.3.4 y restent ; elles cherchent leurs mises à jour
là, donc plus aucune : réinstaller une fois depuis le site. À archiver après la première release de `evanosm/bobine`.

## Publier une version

1. Monter la version dans `crates/app/tauri.conf.json`, `Cargo.toml` (workspace) et `ui/package.json`, commiter sur la
   branche de la version.
2. Déployer le site (genez-suite-web) avec les notes de la version (`nouveautes.json`) : la release les lit.
3. Exporter, sans pousser :

   ```sh
   gh repo clone evanosm/bobine ../bobine-public   # une seule fois
   scripts/export-public.sh dev-0.3.0 ../bobine-public
   ```

   Le script archive la ref sans les fichiers privés (liste `EXCLUDES`, chaque ligne dit pourquoi), lance gitleaks
   (exceptions commentées dans `scripts/export-public.gitleaksignore`), cherche les adresses e-mail et les valeurs
   privées connues (`.env.app`, dossier personnel, e-mail git), puis commite `Bobine <version>` dans le clone avec
   l'adresse noreply de GitHub. Il s'arrête au moindre résultat non justifié.
4. Relire le commit du clone (`git -C ../bobine-public show --stat HEAD`), puis pousser :
   `git -C ../bobine-public push origin main` (ou relancer le script avec `--push`).
5. La release du dépôt public compile les 3 OS et publie `v<version>` dans ses releases. Un push qui ne change pas
   la version ne republie rien.

Secours depuis le dépôt privé (payant) : `gh workflow run release.yml --repo evanosm/bobine-dev --ref main -f
ref=dev-0.3.0 -f publish=true`. Sans `publish`, le lancement préchauffe seulement le cache.

## Secrets à poser sur `evanosm/bobine`

`gh secret set <NOM> --repo evanosm/bobine` (la valeur est demandée, ou lue sur l'entrée standard).

| Secret | Rôle | Obligatoire |
| :-- | :-- | :-- |
| `TAURI_SIGNING_PRIVATE_KEY` | clé privée de l'updater (copie locale dans `~/.tauri/`) : la perdre coupe les mises à jour de toutes les versions installées | oui |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | son mot de passe (vide aujourd'hui) | si la clé en a un |
| `RELEASES_TOKEN` | inutile ici (la release publie avec le jeton du dépôt) ; sur `bobine-dev` seulement, pour le secours : jeton fine-grained limité à `evanosm/bobine`, Contents en lecture et écriture | non |
| `SATOSHI_WOFF2_B64_1`, `SATOSHI_WOFF2_B64_2` | police Satoshi en base64 coupé en deux : `scripts/satoshi-secrets.sh` les pose | oui (la release refuse de publier sans) |
| `APPLE_CERTIFICATE` | `.p12` « Developer ID Application » en base64 | non (sinon signature ad hoc) |
| `APPLE_CERTIFICATE_PASSWORD` | mot de passe du `.p12` | avec le certificat |
| `APPLE_SIGNING_IDENTITY` | nom du certificat | avec le certificat |
| `APPLE_ID`, `APPLE_PASSWORD`, `APPLE_TEAM_ID` | notarisation (mot de passe d'app) | avec le certificat |
| `WINDOWS_CERTIFICATE` | `.pfx` en base64 | non (sinon installeur non signé) |
| `WINDOWS_CERTIFICATE_PASSWORD` | mot de passe du `.pfx` | avec le certificat |

Variables (pas secrètes, compilées dans l'app) à recopier depuis le dépôt privé : `BOBINE_API_URL`, `BOBINE_SITE_URL`,
`BOBINE_SUPABASE_URL`, `BOBINE_SUPABASE_ANON_KEY`, `BOBINE_ENTITLEMENT_PUBLIC_KEY`, `BOBINE_POSTHOG_KEY`,
`BOBINE_POSTHOG_HOST`, et `BOBINE_FEEDBACK_URL` si elle existe. Sans elles, l'app publiée n'a ni compte ni Bob.

```sh
gh variable list --repo evanosm/bobine-dev --json name,value \
  | jq -r '.[] | [.name, .value] | @tsv' \
  | while IFS=$'\t' read -r name value; do gh variable set "$name" --repo evanosm/bobine --body "$value"; done
```

## Sécurité du dépôt public

- Aucun workflow sur `pull_request_target`. La release ne tourne que sur un push sur `main` ou à la main : le code d'une
  pull request ne voit jamais un secret. La CI (`ci.yml`) tourne sur `pull_request` sans aucun secret, avec
  `contents: read`.
- `permissions: contents: read` par défaut dans les deux workflows ; seuls les jobs de release qui publient (`build`,
  `beta-channel`, `page`) ont `contents: write`, sans garder le jeton dans git (`persist-credentials: false`). Ce jeton ne
  peut ni pousser sur `main` ni toucher à un tag existant (rulesets).
- Réglages GitHub à vérifier : Settings > Actions > General > « Require approval for all external contributors » et
  « Workflow permissions : Read repository contents » ; Settings > Security > « Private vulnerability reporting » activé
  (`CONTRIBUTING.md` y renvoie).

## Ce qui n'est pas dans le dépôt public

- La police Satoshi (licence ITF FFL) : un build depuis les sources retombe sur `--font-sans` ; la CI de release la
  reconstitue depuis les deux secrets et vérifie son empreinte (`SATOSHI_SHA256` dans `release.yml`).
- Les fichiers listés dans `EXCLUDES` de `scripts/export-public.sh`. Un nouveau document qui cite des comptes, des
  clés ou des chiffres privés s'y ajoute avant l'export suivant.
- Les services en ligne (genez-suite-web) : API, comptes, Bob hébergé, marketplace.

## Reste à faire avant la première publication

- Marque déposée à l'INPI (classes 9 et 42), `TRADEMARKS.md` en place.
- CLA relu par un avocat et branché (CLA Assistant) ; d'ici là, `CONTRIBUTING.md` refuse les pull requests extérieures.
- `cargo deny` dans la CI (knowledge/15 §9, point 5).
