# Projet de référence au format 4

`projet-v4-complet.json` (`format_version` 4, état de la 0.3 avant la suppression) sert à tester la migration vers le
format 5 : un projet 4 doit s'ouvrir, les éléments supprimés être retirés, un message dire lesquels.

Ce fichier est FIGÉ : il ne se régénère plus (la Command API ne sait plus construire les éléments supprimés). Les
tests de `crates/core/tests/reference_project.rs` vérifient qu'il s'ouvre au format courant, que chaque lot de
suppression y retire ses éléments en le disant, et que ce qui reste est intact.

Contenu (ids entre parenthèses) :
- À supprimer : sous-titres (piste `cap`, page `p1`) ; effets GPU (`blur`), LUT (`lut`, chemin `/media/look.cube`), clé
  chroma (`key`) sur `c1` ; masque `face` et effet limité à ce masque ; parentage (`title` fils de `nul`), pivot
  (`anchor` de `c2`), piste caméra (`cam`) et préréglage dolly ; stabilisation (`stab`) et coins (`nul`) ; rampe de
  vitesse (`c3`), lecture inverse (`c4`), arrêt sur image (`freeze`) ; égaliseur (`eq` sur `m1`) et réglages de mixage
  de la piste `a2` ; forme (`shape`), SVG (`vector`), GIF (`anim`), sticker emoji (`sticker`) ; composition imbriquée
  (`nest`, séquence `inner`) et calque de réglage (`adj`).
- À garder : clips vidéo et audio liés (`c1` et `c1.a1`, `c2`...), transition fondu `t1`, texte animé `title` avec
  l'animateur `a1`, keyframes d'échelle (`c1`), volume et fondu d'entrée audio (`c1.a1`), vitesse constante (`c6`),
  musique `m1`.

Limites :
- Données de suivi Trackine (supprimé de la v1, retiré à l'ouverture) : le projet ne stockait que les coins (`corners` d'un null) et le comportement de
  stabilisation. Les analyses (points suivis, mouvement) vivent hors du projet, dans le cache
  `<cache>/tracking/*.json` de l'app, et ne sont pas constructibles par la Command API : absentes d'ici.
- SVG et GIF : de simples médias image dont le chemin finit par `.svg` / `.gif` (fichiers inexistants, le projet se
  charge sans les ouvrir). Le sticker est un clip texte en police `emoji`.
- Les chemins de médias (`/media/...`) ne pointent vers aucun fichier réel.
