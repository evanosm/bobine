# Extensions maison

Thèmes (et plus tard skills) faits par Genez, distribués comme n'importe quelle extension : un dossier par extension
avec son `bobine.json`, installé dans Bobine par « Installer depuis un fichier… » ou, plus tard, la marketplace
(plan : [docs/plugins/plan-v1.md](../docs/plugins/plan-v1.md)). Rien d'ici n'est compilé dans l'app.

| Dossier | Contenu |
| --- | --- |
| `themes/genez.rose` | Rose : accent rose, gris rosés, clair et sombre |
| `themes/genez.sauge` | Sauge : vert sauge, gris verdis, clair et sombre |
| `themes/genez.minuit` | Minuit : indigo, gris froids, clair et sombre |

- Régler un thème : `themes/generate.py` (couleurs en OKLCH, contrastes AA vérifiés), jamais le JSON à la main.
- Vérifier : `cargo run -p editor-extensions --example check -- extensions/themes/genez.rose`.
- Fabriquer les fichiers à installer : `just pack-extensions` (dans `dist/extensions/`, hors git).
- Plugins avec du code (Scaline, Trackine) : chacun dans son propre dépôt et sa CI, pas ici.
