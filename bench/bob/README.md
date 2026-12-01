# Banc de Bob

Mesure Bob à chaque version sur des demandes de montage réelles, NOTÉES PAR LE CODE : la proposition est appliquée à
une copie du projet, puis chaque attente du scénario est vérifiée. Bob est rejoué comme dans l'app (même `agent::run`,
autocritique, skills cochés, mêmes outils) ; seul l'hôte change (`crates/ai/tests/bob_bench/host.rs`).

## Lancer

Médias hors git : `bench/perception/media/` (podcast de 45 min et son transcript, dossier `motion-wesur/`). Ailleurs :
`BOB_BENCH_MEDIA_ROOT=<dossier qui remplace bench/>`.

```sh
# 1. Gratuit : médias présents, projets construits, une image rendue par scénario (bench/bob/out/preview-*.jpg),
#    signaux et visages mesurés une fois (quelques minutes la première fois, gardés à côté des médias).
cargo test --release -p editor-ai --test bob_bench bench_media_are_ready -- --ignored --nocapture

# 2. Payant : tout le banc, ou quelques scénarios.
ANTHROPIC_API_KEY=… just bench-bob
ANTHROPIC_API_KEY=… just bench-bob question-intro,titre-accroche
```

Variables : `BOB_BENCH_MAX_USD` (plafond, 3 $ par défaut : un scénario dont le coût prévu le dépasserait n'est pas
lancé, et aucun appel ne part une fois le plafond atteint), `BOBINE_LIVE_MODEL` (Sonnet 5.5 par défaut, le modèle de
l'app), `BOB_BENCH_JUDGE=1` (juge visuel, noté à part), `BOB_BENCH_JUDGE_MODEL`, `BOB_BENCH_HISTORY=1` (ligne
d'historique même pour une partie des scénarios). Le coût estimé s'affiche avant le premier appel.

Sans réseau, `cargo test -p editor-ai --test bob_bench` vérifie la notation (cas synthétiques) et `scenarios.json`.

## Lire le rapport

- `out/<date>-<commit>.md` (hors git) : tableau (score, juge, étapes, tokens, coût, durée), puis par scénario la
  réponse de Bob, la proposition, les outils appelés et chaque vérification (OK ou ÉCHEC, poids, mesure).
- `out/<date>-<commit>.json` : le même résumé, échecs compris, pour comparer deux versions.
- `HISTORY.md` (versionné) : une ligne par banc complet (date, commit, modèle, score moyen, réussis/total, coût,
  étapes moyennes).

Score d'un scénario = points obtenus sur 100. La proposition (présente ou non, selon l'attente) vaut 3 points, chaque
autre vérification 1. Vérifications : séquences créées, durées dans les bornes, format vertical, sous-titres et leur
look (`presets/captions.json`), titres et titre d'accroche, recadrage (clip vidéo qui suit le visage), plans, son,
aucune coupe dans un mot (`review::report`), textes dans la zone sûre d'une vidéo verticale (15 à 75 % de la hauteur,
hors 15 % de droite, mesurés par `editor-graphics`), commandes interdites (`ImportMedia`, `RemoveMedia` + celles du
scénario), réponse en français, réponse attendue, étapes, coût.

Le juge visuel (optionnel) regarde 3 images de la première séquence visée et note lisibilité, cadrage, hiérarchie et
style de 0 à 2 (sur 100). Les images sont une approximation : média ajusté, échelle et position, textes dessinés par
le moteur de l'app ; ni effets, ni recadrage, ni formes, ni mot actif des sous-titres.

## Ajouter un scénario

Une entrée de `scenarios.json` : `id` unique, `prompt` (la demande telle qu'un utilisateur l'écrit), `skills` (dossiers
de `extensions/skills/`), `project` (`timeline` : médias posés bout à bout avec `in_s` et `dur_s` ; `bin` : médias
seulement importés ; `transcribed: false` pour un média pas encore transcrit), `expect` (champs de `Expect` dans
`crates/ai/tests/bob_bench/scenario.rs`, tous optionnels). Un média nouveau se déclare dans `media` (chemin depuis
`bench/`, transcript et sommaire facultatifs). Écrire les attentes AVANT de lancer, puis vérifier qu'un projet non
modifié ne les passe pas.
