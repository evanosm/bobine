# Banc en duel : Bob v2 contre Atelier

Compare Bob v2 (`editor_ai::agent::run`, comme dans l'app) et Atelier (`crates/atelier`, l'agent à étages de
`docs/ia/atelier.md`) sur les mêmes demandes. Seule compte la note du juge qui REGARDE la vidéo.

Pour chaque scénario de `scenarios.json` :

1. Même projet de départ, même hôte (`crates/app/tests/duel/host.rs`), mêmes skills cochés.
2. Même perception : les dossiers du modèle vidéo sont faits une fois AVANT les deux agents (gardés à côté des médias).
3. Chaque proposition passe par l'export réduit de l'app (`bobine::bench_render::export_small`, 540 px, 90 s au plus).
4. Le juge Gemini (Flash seulement) note chaque vidéo sur 100 sans savoir qui l'a montée (`judge.rs`, boîte à outils
   neutre `CAPACITES.md`).
5. Duel à l'aveugle : les deux vidéos dans un ordre tiré du scénario et de l'heure, « laquelle publierais-tu ? ».

## Lancer

```sh
bench/duel/prepare.sh                     # rushes Wesur liés depuis ~/Downloads, transcripts et dossiers copiés du cache de l'app
cargo test -p bobine --test duel duel_media_are_ready -- --ignored --nocapture   # gratuit : transcrit le gaming en local, vérifie tout
ANTHROPIC_API_KEY=… just bench-duel        # payant ; ou just bench-duel wesur-pub
```

Variables : `DUEL_ONLY`, `DUEL_AGENTS` (`bob,atelier`), `DUEL_MAX_USD` (Claude, 6 $), `DUEL_VIDEO_MAX_USD` (modèle
vidéo des agents, 1,5 $), `DUEL_JUDGE_MAX_USD` (1,5 $), `DUEL_JUDGE_RUNS` (1), `DUEL_VIDEO=0` (agents sans modèle
vidéo), `DUEL_ROUNDS` (retouches d'Atelier, 2), `DUEL_REPEATS` (3 ; les plafonds par défaut sont multipliés d'autant),
`DUEL_DOSSIER_MAX_USD` (dossiers partagés, 4 $), `BOBINE_LIVE_MODEL`. Clé Gemini : `GEMINI_API_KEY` ou trousseau
macOS (service `gemini-api`).

Coût prévu d'une répétition complète (4 scénarios) : Claude environ 5 $ (Bob ~0,70 $, Atelier ~0,50 $ par scénario), modèle
vidéo des agents < 1 $, juge environ 1 $ (une note par vidéo et un duel par scénario).

Trois répétitions par défaut : environ trois fois ce coût. Pour un essai rapide : `DUEL_REPEATS=1`.

## Montage de référence

Monter le scénario à la main dans Bobine (mêmes rushes), enregistrer le projet, puis :

```sh
DUEL_REF_PROJECT=~/chemin/projet.bobine cargo test -p bobine --test duel duel_reference -- --ignored --nocapture
```

Coller la sortie (`"reference": [...]`) dans le scénario de `scenarios.json`. Le rapport donne alors pour chaque
agent le recouvrement de ses sélections avec la référence et l'écart médian de ses coupes, en images.

## Lire

- `out/<date>-<heure>-<commit>.md` : tableau (note Bob, note Atelier, duel, coûts), puis par scénario la grille du juge,
  ses problèmes datés, la réponse de chaque agent.
- `out/…-<scénario>-<agent>.mp4` : l'aperçu jugé ; `.json` : la transaction ; `-atelier.trace.json` : brief, plan,
  défauts du critique (les futures données de préférence).
- `HISTORY.md` : une ligne par banc.

Médias hors git (`media/`, `out/`). Rien ici n'est compilé dans Bobine.
