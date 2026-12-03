# Banc des effets

Mesure `editor_ai::effects::propose` sur 23 demandes de style en français (`scenarios.json` : parole Wesur,
podcast, gaming), chacune sur un projet de départ (extrait des médias du duel, 16:9 ou 9:16) et une sélection de clips.
Champs : `prompt`, `vertical`, `skills`, `target` (`left`, `right`, `speaker`, `any` : visage que l'effet doit suivre),
`select` (rangs des clips), `rushes` (dit au juge).

## Contrôles gratuits (`crates/app/tests/effects/checks.rs`)

Proposition applicable ; calques créés dans l'étendue de la sélection ; aucun texte sur un visage ; texte dans la zone
sûre (9:16 : 6 % de côté, 8 % en haut, 20 % en bas) ; corps minimal (2,8 % de la hauteur) ; si `target` : écart
entre le nul suivi et le visage visé (<= 10 % de la hauteur) ; « Autre version » donne un autre gabarit.
Les boîtes de texte sont estimées : un échec dit « regarde », pas « c'est faux ». Le suivi utilise `track::follow` de
l'app sur des images lues par ffmpeg.

## Lancer

```sh
cargo test -p bobine --test effects          # gratuit, dont un passage complet avec une réponse enregistrée
ANTHROPIC_API_KEY=... just bench-effects     # payant ; just bench-effects gaming-glitch
```

Variables : `EFFECTS_ONLY`, `EFFECTS_MAX_USD` (1), `EFFECTS_PREMIUM=1` (Opus), `EFFECTS_VARIANT=0` (sans « Autre
version »), `EFFECTS_PREVIEW=0` (sans export ni duel), `EFFECTS_JUDGE_MAX_USD` (0,5). Clé Gemini : `GEMINI_API_KEY` ou
trousseau. Chaque passage garde son aperçu dans `out/previews/` : le suivant le compare à l'aveugle au nouveau.
Rapport : `out/<date>-<heure>-<commit>.md`/`.json` ; une ligne par banc dans `HISTORY.md`.
