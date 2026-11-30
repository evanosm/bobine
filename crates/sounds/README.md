# editor-sounds

Banque de 20 bruitages CC0 (Opus mono, ~156 Ko) compilée dans le binaire.

- Entrées : un `id` (`find`), ou un dossier où extraire (`extract`, `extract_all`).
- Sorties : octets Opus, durée et instant du coup (`hit_ms`) de chaque son.
- Provenance et licences : [SOURCES.md](SOURCES.md). Un nouveau son : fichier CC0 dans `sounds/`, ligne dans `BANK`, ligne
  dans `SOURCES.md` (le test refuse un fichier hors `BANK`). `tools/` : scripts ffmpeg de préparation (dossier d'origine à fournir).
- Ne fait pas : décoder, lire ou importer dans un projet (c'est `crates/app` et l'outil `place_sound` de `crates/ai`).
