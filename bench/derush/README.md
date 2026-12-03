# Banc du dérush

Mesure `editor_ai::derush::run` sur trois genres (`scenarios.json`) : rushes parlés Wesur (`assur-1` à `assur-3`),
podcast filmé, live gaming. Médias : ceux du banc en duel (`bench/duel/prepare.sh`, hors git).
Objectif : rappel des moments marqués **>= 95 %** (ne jamais perdre un bon moment), indispensables comptés à part.

## Marquer (une seule fois par genre)

1. Dans Bobine, importer les fichiers de `bench/duel/media/` du genre (liens suivis : C0006.MP4, podcast-live.mp4, gaming-vod.mp4).
2. Dans le moniteur source, poser une plage **favori** (touche F) sur chaque moment qu'un humain garderait. Une
   étiquette qui commence par `!` marque un moment **indispensable** (ex. `! le chiffre clé`).
3. Enregistrer le projet, puis :
   ```sh
   DERUSH_MARKS_PROJECT=~/montage.bobine just bench-derush-marks    # gratuit
   ```
   Écrit `bench/derush/marks/<scénario>.json` (n'écrase pas un fichier existant sans `DERUSH_MARKS_OVERWRITE=1`).
4. Facultatif : dans le fichier, mettre `"take": true` sur un moment choisi parmi plusieurs prises : le banc vérifie
   alors que le dérush garde CETTE prise.

Format : `[{"media": "assur-1", "from_s": 12.4, "to_s": 18.9, "label": "...", "must": false, "take": false}]`.
Sans fichier de marques, le rapport n'a pas de rappel mais liste les moments trouvés pour aider à marquer.

## Lancer

```sh
cargo test -p bobine --test derush          # gratuit : mesures, scénarios, marques
ANTHROPIC_API_KEY=... just bench-derush     # payant ; just bench-derush gaming,podcast
```

Variables : `DERUSH_ONLY`, `DERUSH_MAX_USD` (2), `DERUSH_REPEATS` (1), `DERUSH_WATCH=1` (modèle vidéo, clé Gemini,
plafond `DERUSH_VIDEO_MAX_USD` 1), `BOBINE_LIVE_MODEL`.

## Mesures

Rappel (marque couverte à >= 50 % par une plage gardée ou à voir), surplus (durée gardée ou à voir / durée marquée),
bonne prise, écart médian des bornes en images, moments par état, coût (et par heure de rush), temps.
Rapport : `out/<date>-<heure>-<commit>.md` et `.json` (hors git) ; une ligne par banc dans `HISTORY.md`.
