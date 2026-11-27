# Extensions maison

Thèmes et skills de Bob faits par Genez, distribués comme n'importe quelle extension : un dossier par extension
avec son `bobine.json`, installé dans Bobine par « Installer depuis un fichier… » ou la marketplace. Rien d'ici n'est compilé dans l'app.

| Dossier | Contenu |
| --- | --- |
| `themes/genez.rose` | Rose : accent rose, gris rosés, clair et sombre |
| `themes/genez.sauge` | Sauge : vert sauge, gris verdis, clair et sombre |
| `themes/genez.minuit` | Minuit : indigo, gris froids, clair et sombre |
| `skills/genez.podcast` | Podcast filmé : blancs coupés sans hacher la parole, voix nettoyées, noms des invités, chapitres |
| `skills/genez.tiktok` | Rythme TikTok : accroche, coupes serrées, zooms, mots-clés animés mot par mot |
| `skills/genez.gaming` | YouTube gaming : temps morts retirés, passages calmes accélérés, réactions, chapitres |
| `skills/genez.titres` | Titres animés : durées, courbes et style constant d'un titre à l'autre |
| `skills/genez.motion` | Motion design (0.6) : entrées, sorties, caméra, formes dessinées et groupes par les préréglages (`apply_preset`) |

Un skill = des consignes en anglais pour Bob (`skill.md`, 16 Ko au plus), qui ne citent que ce que Bob sait faire
(commandes et outils de `crates/ai/src/agent.rs`). Bob ne voit pas l'image : ses repères viennent de la transcription.

- Régler un thème : `themes/generate.py` (couleurs en OKLCH, contrastes AA vérifiés), jamais le JSON à la main.
- Vérifier : `cargo run -p editor-extensions --example check -- extensions/themes/genez.rose`.
- Fabriquer les fichiers à installer : `just pack-extensions` (dans `dist/extensions/`, hors git).
- Plugins avec du code (Scaline, Trackine) : chacun dans son propre dépôt et sa CI, pas ici.
