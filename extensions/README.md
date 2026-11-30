# Extensions maison

Thèmes et skills de Bob faits par Genez, distribués comme n'importe quelle extension : un dossier par extension
avec son `bobine.json`, installé dans Bobine par « Installer depuis un fichier… » ou la marketplace. Rien d'ici n'est compilé dans l'app.

| Dossier | Contenu |
| --- | --- |
| `themes/genez.rose` | Rose : accent rose, gris rosés, clair et sombre |
| `themes/genez.sauge` | Sauge : vert sauge, gris verdis, clair et sombre |
| `themes/genez.minuit` | Minuit : indigo, gris froids, clair et sombre |
| `skills/genez.podcast` | Podcast filmé : blancs coupés sans hacher la parole, voix nettoyées, noms des invités, chapitres |
| `skills/genez.tiktok` | TikTok (2.0.0, 2026-11-30) : règles communes mesurées sur 190 TikToks populaires ; à cocher avec un style ci-dessous |
| `skills/genez.tiktok-<style>` | Un style TikTok chacun : `gaming`, `stream`, `lifestyle`, `vlog`, `music`, `edits`, `comedy`, `ad`, `news`, `podcast`. Valeurs tirées de `docs/ia/fiches-style/` |
| `skills/genez.gaming` | YouTube gaming : temps morts retirés, passages calmes accélérés, réactions, chapitres |
| `skills/genez.titres` | Titres animés : durées, courbes et style constant d'un titre à l'autre |
| `skills/genez.motion` | Motion design (0.6) : entrées, sorties, caméra, formes dessinées et groupes par les préréglages (`apply_preset`) |

Un skill = des consignes en anglais pour Bob (`skill.md`, 16 Ko au plus), qui ne citent que ce que Bob sait faire
(commandes et outils de `crates/ai/src/agent.rs`). Bob voit l'image par `look_sequence` et, depuis le 2026-11-30, le rendu
de sa proposition pendant l'autocritique ; ses repères de temps viennent de la transcription.

- Régler un thème : `themes/generate.py` (couleurs en OKLCH, contrastes AA vérifiés), jamais le JSON à la main.
- Vérifier : `cargo run -p editor-extensions --example check -- extensions/themes/genez.rose`.
- Fabriquer les fichiers à installer : `just pack-extensions` (dans `dist/extensions/`, hors git).
- Plugins avec du code (Scaline, Trackine) : chacun dans son propre dépôt et sa CI, pas ici.

## Rendu cloud des plugins (`cloud.render.*`)

Contrat complet : [docs/plugins/cloud-gpu.md](../docs/plugins/cloud-gpu.md) §5.1. Permission `cloud:render` (« Envoie des
clips au rendu cloud de Bobine, payé en crédits »), réservée aux paquets publiés par un admin sur la marketplace (l'app
la refuse aussi à un paquet installé depuis un fichier). Un manifeste qui la demande ne se charge que dans une Bobine
qui la connaît. Le plugin ne voit jamais le jeton du compte : Bobine appelle l'API elle-même.

| Méthode | Paramètres | Réponse |
| --- | --- | --- |
| `cloud.render.estimate` | `{ clip, op, params }` | `{ available, reason?, credits, credits_left, eta_s, source: { width, height, fps, duration_ms } }` |
| `cloud.render.start` | `{ clip, op, params }` | `{ job }` : la plage utilisée du média du clip est recopiée sans réencodage, envoyée, puis suivie en fond |
| `cloud.render.cancel` | `{ job }` | `null` (puis `cloud.failed` avec le code `cancelled`) |

`reason` : `signed_out`, `no_credits`, `too_long` (10 min au plus), `too_large` (4096 px de large ou de haut, 2 Gio au plus),
`offline`, `plan` (rendu cloud réservé aux offres payantes, Starter ou plus : le serveur décide, Bobine relaie).

`op` et `params` (champs inconnus retirés avant l'envoi) : `scaline.upscale` `{ model: "photo" | "animation", width }`
(≤ 3840) ; `scaline.interpolate` `{ mode: "fps", target_fps }` ou `{ mode: "slowmo", factor: 2 | 4 | 8 }`, plus
`dedupe`, `cuts` (booléens) ; `smoothine.blur` `{ shutter_s, quality: "fast" | "fine" }`.

Événements (reçus par la logique du plugin même panneau fermé, tant qu'il est activé) :

- `cloud.progress` `{ job, phase: "upload" | "queued" | "render" | "download" | "import", progress (0 à 1), eta_s }` ;
- `cloud.done` `{ job, media, source_in, credits }` : le média est importé dans le projet, pas encore posé sur le clip.
  `source_in` (flicks) est le point d'entrée du résultat qui correspond au début du clip ; le plugin propose ensuite
  `ReplaceClipMedia` (plus `SetClipSpeed` pour un ralenti), comme après un rendu local ;
- `cloud.failed` `{ job, code, message, refunded }` : `refunded` vrai quand rien n'a été débité (échec du calcul, annulation
  avant le calcul) ; une annulation pendant le calcul débite au prorata (`refunded: false`).

`credits` de `cloud.done` = débit final lu sur le serveur. Le résultat est un MP4 HEVC 10 bits sans son, rangé dans le
dossier des rendus.

Erreurs d'appel courantes : `permission_denied`, `not_allowed`, `invalid_params`, `unknown_op`, `signed_out`,
`no_credits`, `busy` (une tâche à la fois au Starter), `too_long`, `too_large`, `offline`, `unknown_job`.
