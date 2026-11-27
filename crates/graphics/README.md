# editor-graphics

**Rôle** : dessiner sur le CPU ce que Bobine crée lui-même : texte (V3) et formes (0.6-B). Mise en page
avec **Parley** (HarfRust pour la mise en forme des glyphes, polices système), rastérisation
vectorielle avec **Vello CPU**. Choix tranché par le spike de V3 ([docs/milestones/V3.md](../../docs/milestones/V3.md)).
Brief : [knowledge/12-milestones-v1.md](../../knowledge/12-milestones-v1.md), section V3.

**Entrées** : un texte et son `TextStyle` du modèle (`editor-core`),
l'apparence de chaque unité (mot ou lettre) à l'instant voulu, une échelle de rastérisation.
**Sorties** : une `Raster` : RGBA 8 bits **prémultiplié** + taille du calque en pixels de séquence.
L'app l'envoie au compositing partagé (`editor-render`) comme une image : viewer et export
composent les mêmes pixels.

**Ne doit pas** :
- connaître le temps ou le projet : l'appelant calcule l'apparence des unités (révélation d'un
  clip texte) et le moteur dessine. Même entrée → mêmes pixels ;
- toucher au GPU (c'est `editor-render`) ni lire des fichiers média (c'est `editor-media`) ;
- contenir de l'`unsafe`.


## API (pour les titres)

```rust
let mut renderer = Renderer::new();             // une instance par fil (lecteur, export)
let looks: Vec<UnitLook> = …;                   // une entrée par mot (ou lettre), voir unit_ranges
let raster = renderer.render_text(&TextRequest {
    text, style: &style, looks: &looks, scale: 1.0,
    animators: &[], extent: Default::default(), path: None, // 0.3, voir plus bas
});
```

- `unit_ranges(displayed_text(text, style), style.reveal_unit)` : les unités (mots = suites sans
  espace, ou lettres). L'index d'une unité est l'index dans `looks`.
- `UnitLook { opacity, scale, offset }` : opacité, échelle autour du centre de
  l'unité, décalage (pixels de séquence). `UnitLook::SHOWN` = posé.
- `effect_look(p, effect, font_size)` : apparence d'une unité à l'avancement `p` (0 → 1) d'un effet
  d'entrée (`Appear`, `Fade`, `Pop` 80 → 110 → 100 %, `Slide`) ; `reveal_looks(reveal, n, effect, size)`
  pour une révélation globale (clip texte) ; `pop_scale(p)`.
- La taille du calque ne dépend que du style (marge pour contour, ombre, halo, fond et mouvement) :
  une animation ne déplace pas le centre.
- `measure_text(text, style)` : taille du calque posé, en pixels de séquence.
- `raster_scale(clip_scale)` : échelle de rastérisation (≥ 1, par quarts, ≤ 4), même règle partout.

Ordre de dessin : fond (boîte ou pastille par ligne) → halo → ombres portées
(filtres `DropShadowOnly` de Vello ; les ombres supplémentaires sous la principale) → contours de
toutes les unités, du plus extérieur au plus intérieur → remplissages → lettres floues.
Un contour est un trait de deux fois son rayon extérieur cumulé, recouvert par le suivant ou le
remplissage (contours supplémentaires = anneaux autour du principal).

## Texte animé (0.3)

- `TextRequest.animators` : animateurs évalués (`editor_core::text_animators::AnimatorFrame`,
  par `active_animators`). Avec des animateurs ou un tracé, les glyphes sont rangés LETTRE par
  lettre et chaque lettre a sa transformation : part de sélection (`selection`) de sa lettre, de
  son mot ou de sa ligne, interlettrage (les lettres suivantes de la ligne poussées, ligne recalée
  selon l'alignement), puis décalage, rotation et échelle autour du centre de l'unité, opacité,
  flou, couleur mêlée par-dessus le remplissage. Les animateurs s'empilent dans l'ordre.
- Flou par lettre : un calque `GaussianBlur` limité au rectangle de la lettre (plus 3 σ) ; une
  lettre floue n'a pas d'ombre ni de halo.
- `TextRequest.extent` (`text_animators::extent`, maxima des keyframes sur tout le clip) donne une
  marge FIXE : le calque garde sa taille et son centre pendant l'animation.
  `measure_text_with(text, style, extent, path)` = taille exacte de l'image.
- `TextRequest.path` : texte sur un tracé (`PathFrame`). La ligne brisée (`text_path.rs`, tolérance
  0,2 px) est mesurée ; le centre de chaque lettre va à sa distance (alignement + décalage), tourné
  selon la tangente, la ligne de base de la 1re ligne sur le tracé ; tracé fermé = tour, ouvert =
  prolongé en ligne droite. Calque centré sur l'origine du tracé (centre du clip). Pas de fond sur
  un tracé.
- Planche à l'œil : `cargo run -p editor-graphics --release --example textanim -- <dossier>`.

## Formes (0.6-B)

`ShapeRenderer::new().render(&frame, scale)` dessine une `editor_core::shapes::ShapeFrame` (venue de
`shape_at` : tout est déjà un `BezierPath`, le moteur ne connaît pas le type de forme). Moteur à part,
sans police : un projet sans texte ne charge toujours pas les polices.

- Image CENTRÉE sur l'origine de la forme (le centre du clip), côtés pairs ; demi-taille =
  `shape_half_extent` (points ET poignées, plus ce que le contour ajoute : ×4 la demi-épaisseur en
  pointe, √2 en bout carré, plus 1 px). Au plus 8192 px de côté (l'échelle baisse, rien n'est coupé).
- Remplissage (couleur, dégradé linéaire ou radial, points en pixels de séquence depuis l'origine)
  puis contour (joints, bouts, limite de pointe 4).
- Trim path : sur le contour SEUL. Ligne brisée (tolérance 0,2 px de rastérisation), morceau
  `start..end` décalé de `offset` tours ; sur un tracé fermé, un morceau qui passe par le départ
  reste d'un tenant, sur un tracé ouvert il devient deux morceaux. Trim complet = courbes intactes.
- Mesure : `cargo run -p editor-graphics --release --example shapes_bench`.

## Polices

`fonts/` : jeu OFL embarqué (Montserrat, Anton, Bebas Neue, Archivo Black, Poppins, Inter, Bangers,
Rubik, Nunito, DM Serif Display), 3,6 Mo, fichiers et licences `OFL.txt` tels que publiés par
github.com/google/fonts (pas de sous-ensemble : le budget de 8 Mo est tenu sans). Plus les polices
du système (fontique) et celles importées dans le projet (`FontLibrary::register_file`).
`"emoji"` désigne la police emoji du système (emoji d'un texte, en couleur via COLR).

## Tester

```sh
cargo test -p editor-graphics
cargo run -p editor-graphics --release --example spike -- out.png   # critère du spike de V3
```
