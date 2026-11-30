//! Masques (0.6) : les masques évalués d'un calque (`editor_core::masks::MaskFrame`) deviennent
//! une image d'alpha 8 bits qui couvre le calque, multipliée à son alpha par le compositing
//! (`editor-render`). Le lecteur et l'export passent par le même `GraphicLayers` : mêmes pixels.
//!
//! Repris de `graphics/masks.rs` du tag `avant-refresh` (0.3), sans rayon : chaque forme est
//! remplie par Vello CPU (anticrénelée), agrandie ou rétrécie par un trait à joints ronds (somme
//! de Minkowski avec un disque), adoucie par trois flous de boîte (≈ gaussien), puis combinée
//! aux précédentes selon son mode. Un masque adouci se dessine en plus petit (`mask_scale`) :
//! un bord flou n'a pas besoin de tous ses pixels, la texture est agrandie au rendu.

use editor_core::masks::{MaskFrame, combine, start_value};
use editor_core::path::BezierPath;
use vello_cpu::kurbo::{Affine, BezPath, Join, Point, Stroke};
use vello_cpu::peniko::color::{AlphaColor, Srgb};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Plus grand côté de l'image d'un masque (pixels).
pub const MAX_MASK_SIDE: u32 = 4096;
/// Largeur d'un bord adouci, en pixels de l'image du masque, au-delà de laquelle on dessine plus
/// petit : le bord garde au moins ce nombre de pixels, lissé par l'échantillonnage du GPU.
const FEATHER_PIXELS: f32 = 3.0;

/// Image d'alpha des masques d'un calque.
#[derive(Debug, Clone, PartialEq)]
pub struct MaskRaster {
    pub width: u32,
    pub height: u32,
    /// Un octet par pixel (0 = calque caché, 255 = visible), lignes compactes.
    pub alpha: Vec<u8>,
}

/// Pixels d'image par pixel de séquence pour dessiner `masks` sur un calque de `base` pixels de
/// séquence affiché à l'échelle `wanted` : moins si tous les masques sont adoucis, plus grand
/// côté borné à `MAX_MASK_SIDE`. Même calcul au lecteur et à l'export.
pub fn mask_scale(masks: &[MaskFrame], base: (f32, f32), wanted: f32) -> f32 {
    let mut scale = if wanted.is_finite() {
        wanted.clamp(0.05, 2.0)
    } else {
        1.0
    };
    let softest_needed = masks
        .iter()
        .map(|m| m.feather)
        .fold(f32::INFINITY, f32::min);
    if softest_needed.is_finite() && softest_needed * scale > FEATHER_PIXELS {
        scale = FEATHER_PIXELS / softest_needed;
    }
    let longest = base.0.max(base.1).max(1.0);
    scale.min(MAX_MASK_SIDE as f32 / longest)
}

/// Tracé du masque en pixels de l'image (`to_px` : pixels du calque → image).
fn bez_path(path: &BezierPath, to_px: impl Fn(f32, f32) -> Point) -> BezPath {
    let mut out = BezPath::new();
    let segments = path.segments();
    let Some(first) = segments.first() else {
        return out;
    };
    out.move_to(to_px(first.from.x, first.from.y));
    for s in &segments {
        out.curve_to(
            to_px(s.control1.x, s.control1.y),
            to_px(s.control2.x, s.control2.y),
            to_px(s.to.x, s.to.y),
        );
    }
    out.close_path();
    out
}

/// Moteur des masques : tampons de Vello gardés d'une image à l'autre.
#[derive(Default)]
pub struct MaskRenderer {
    context: Option<RenderContext>,
    resources: Resources,
}

impl MaskRenderer {
    pub fn new() -> MaskRenderer {
        MaskRenderer::default()
    }

    /// Alpha (0 à 255) de ce que dessine `draw` dans une image `w × h`.
    fn alpha(&mut self, w: u16, h: u16, draw: impl Fn(&mut RenderContext)) -> Vec<u8> {
        let context = crate::text::context_of(&mut self.context, w, h);
        context.set_transform(Affine::IDENTITY);
        context.set_paint(AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255));
        draw(context);
        let mut pixmap = Pixmap::new(w, h);
        context.flush();
        context.render(&mut pixmap, &mut self.resources);
        pixmap
            .data_as_u8_slice()
            // `as_chunks::<4>()` : des tableaux de 4 octets (RGBA), l'alpha est le dernier.
            .as_chunks::<4>()
            .0
            .iter()
            .map(|px| px[3])
            .collect()
    }

    /// Alpha (0 à 1) de ce que dessine `draw` dans une image `w × h`.
    fn coverage(&mut self, w: u16, h: u16, draw: impl Fn(&mut RenderContext)) -> Vec<f32> {
        let alpha = self.alpha(w, h, draw);
        alpha.iter().map(|a| f32::from(*a) / 255.0).collect()
    }

    /// Image d'alpha des masques sur un calque de `base` pixels de séquence (repère des masques :
    /// pixels du calque depuis son centre), à `scale` pixels d'image par pixel (`mask_scale`).
    pub fn render(&mut self, masks: &[MaskFrame], base: (f32, f32), scale: f32) -> MaskRaster {
        let side = |v: f32| ((v * scale).round() as u32).clamp(1, MAX_MASK_SIDE);
        let (width, height) = (side(base.0), side(base.1));
        let (w, h) = (width as u16, height as u16);
        let (wu, hu) = (width as usize, height as usize);
        // Échelle réelle par axe (les côtés sont arrondis au pixel).
        let (sx, sy) = (
            width as f32 / base.0.max(1e-3),
            height as f32 / base.1.max(1e-3),
        );
        let (half_w, half_h) = (base.0 / 2.0, base.1 / 2.0);
        let to_px =
            |x: f32, y: f32| Point::new(f64::from((x + half_w) * sx), f64::from((y + half_h) * sy));
        let px_scale = sx.min(sy);
        // Cas courant : un seul masque net, ajouté, ni inversé ni atténué. Son alpha est l'image.
        if let [only] = masks
            && only.mode == editor_core::masks::MaskMode::Add
            && !only.inverted
            && only.opacity >= 1.0
            && only.feather <= 0.0
            && only.expansion == 0.0
        {
            let path = bez_path(&only.path, to_px);
            let alpha = self.alpha(w, h, |c| c.fill_path(&path));
            return MaskRaster {
                width,
                height,
                alpha,
            };
        }
        let mut acc = vec![start_value(masks); wu * hu];
        for mask in masks {
            let path = bez_path(&mask.path, to_px);
            let grow = f64::from(mask.expansion.abs() * px_scale * 2.0);
            let ring = Stroke::new(grow).with_join(Join::Round);
            let mut shape = if mask.expansion > 0.0 && grow > 0.0 {
                // Agrandie : la forme et un trait autour, dessinés ensemble (union).
                self.coverage(w, h, |c| {
                    c.fill_path(&path);
                    c.set_stroke(ring.clone());
                    c.stroke_path(&path);
                })
            } else if mask.expansion < 0.0 && grow > 0.0 {
                // Rétrécie : la forme moins le trait qui longe son bord.
                let inside = self.coverage(w, h, |c| c.fill_path(&path));
                let edge = self.coverage(w, h, |c| {
                    c.set_stroke(ring.clone());
                    c.stroke_path(&path);
                });
                inside
                    .iter()
                    .zip(&edge)
                    .map(|(a, b)| a * (1.0 - b))
                    .collect()
            } else {
                self.coverage(w, h, |c| c.fill_path(&path))
            };
            if mask.feather > 0.0 {
                shape = feathered(shape, wu, hu, mask.feather * px_scale);
            }
            for (a, c) in acc.iter_mut().zip(&shape) {
                *a = combine(*a, mask.value(*c), mask.mode);
            }
        }
        MaskRaster {
            width,
            height,
            alpha: acc
                .iter()
                // `+ 0.5` puis troncature : l'arrondi sans `round()`, qui ne se vectorise pas.
                .map(|a| (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
                .collect(),
        }
    }
}

/// Flou horizontal d'une passe, de rayon `r` pixels ; zéro hors de l'image (une forme ne couvre
/// rien au-delà du calque). Somme directe des `2r + 1` voisins, décalage par décalage : le
/// rayon reste petit (`mask_scale`) et ces additions de tranches se vectorisent, alors qu'une
/// somme glissante enchaîne chaque pixel au précédent.
fn box_pass_horizontal(src: &[f32], w: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0; src.len()];
    let norm = 1.0 / (2 * r + 1) as f32;
    for (out_row, row) in out.chunks_mut(w).zip(src.chunks(w)) {
        for k in 0..=2 * r {
            // Voisin à `k - r` : out[i] += row[i + k - r] là où l'indice est dans la ligne.
            let (o, s) = if k >= r {
                let d = (k - r).min(w);
                (&mut out_row[..w - d], &row[d..])
            } else {
                let d = (r - k).min(w);
                (&mut out_row[d..], &row[..w - d])
            };
            for (a, b) in o.iter_mut().zip(s) {
                *a += b;
            }
        }
        for a in out_row.iter_mut() {
            *a *= norm;
        }
    }
    out
}

/// Flou vertical d'une passe : mêmes sommes glissantes, une par colonne, calculées ligne par
/// ligne (accès contigus en mémoire, boucles vectorisables).
fn box_pass_vertical(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0; src.len()];
    let norm = 1.0 / (2 * r + 1) as f32;
    let row = |i: usize| &src[i * w..(i + 1) * w];
    let mut sums = vec![0.0f32; w];
    for i in 0..=r.min(h - 1) {
        for (s, v) in sums.iter_mut().zip(row(i)) {
            *s += v;
        }
    }
    for i in 0..h {
        for (o, s) in out[i * w..(i + 1) * w].iter_mut().zip(&sums) {
            *o = s * norm;
        }
        if i + r + 1 < h {
            for (s, v) in sums.iter_mut().zip(row(i + r + 1)) {
                *s += v;
            }
        }
        if i >= r {
            for (s, v) in sums.iter_mut().zip(row(i - r)) {
                *s -= v;
            }
        }
    }
    out
}

/// Bord adouci : trois flous de boîte (≈ gaussien) dont la transition totale fait environ
/// `width` pixels, centrée sur le bord de la forme.
fn feathered(src: Vec<f32>, w: usize, h: usize, width: f32) -> Vec<f32> {
    let r = (width / 3.0).round() as usize;
    if r == 0 {
        return src;
    }
    let mut data = src;
    for _ in 0..3 {
        data = box_pass_horizontal(&data, w, r);
        data = box_pass_vertical(&data, w, h, r);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::masks::MaskMode;
    use editor_core::path::BezierPoint;

    fn rect(cx: f32, cy: f32, w: f32, h: f32, mode: MaskMode) -> MaskFrame {
        let (hw, hh) = (w / 2.0, h / 2.0);
        MaskFrame {
            path: BezierPath {
                points: vec![
                    BezierPoint::corner(cx - hw, cy - hh),
                    BezierPoint::corner(cx + hw, cy - hh),
                    BezierPoint::corner(cx + hw, cy + hh),
                    BezierPoint::corner(cx - hw, cy + hh),
                ],
                closed: true,
            },
            mode,
            inverted: false,
            feather: 0.0,
            opacity: 1.0,
            expansion: 0.0,
            follow: None,
        }
    }

    fn at(r: &MaskRaster, x: u32, y: u32) -> u8 {
        r.alpha[(y * r.width + x) as usize]
    }

    fn render(masks: &[MaskFrame]) -> MaskRaster {
        MaskRenderer::new().render(masks, (100.0, 100.0), 1.0)
    }

    #[test]
    fn a_rectangle_masks_exactly_its_area() {
        // Calque 100 × 100, rectangle de 40 × 20 centré en (−10, 0) : pixels x 20..60, y 40..60.
        let r = render(&[rect(-10.0, 0.0, 40.0, 20.0, MaskMode::Add)]);
        assert_eq!((r.width, r.height), (100, 100));
        assert_eq!(r.alpha.iter().filter(|a| **a == 255).count(), 40 * 20);
        assert!(r.alpha.iter().all(|a| *a == 0 || *a == 255));
        assert_eq!(at(&r, 20, 40), 255);
        assert_eq!(at(&r, 19, 40), 0);
        assert_eq!(at(&r, 59, 59), 255);
        assert_eq!(at(&r, 60, 59), 0);
    }

    #[test]
    fn an_inverted_mask_keeps_the_outside() {
        let mut m = rect(0.0, 0.0, 20.0, 20.0, MaskMode::Add);
        m.inverted = true;
        let r = render(&[m]);
        assert_eq!(at(&r, 50, 50), 0);
        assert_eq!(at(&r, 5, 5), 255);
    }

    #[test]
    fn intersect_keeps_only_the_overlap_and_subtract_cuts_it_out() {
        let a = rect(-10.0, 0.0, 40.0, 40.0, MaskMode::Add);
        let b = rect(10.0, 0.0, 40.0, 40.0, MaskMode::Intersect);
        let r = render(&[a.clone(), b]);
        assert_eq!(r.alpha.iter().filter(|v| **v == 255).count(), 20 * 40);
        assert_eq!(at(&r, 50, 50), 255);
        assert_eq!(at(&r, 25, 50), 0);

        let c = rect(10.0, 0.0, 40.0, 40.0, MaskMode::Subtract);
        let r = render(&[a, c]);
        assert_eq!(at(&r, 25, 50), 255);
        assert_eq!(at(&r, 50, 50), 0);
    }

    #[test]
    fn difference_keeps_both_shapes_but_not_their_overlap() {
        // a : x 20..60, b : x 40..80 ; recouvrement x 40..60.
        let a = rect(-10.0, 0.0, 40.0, 40.0, MaskMode::Add);
        let b = rect(10.0, 0.0, 40.0, 40.0, MaskMode::Difference);
        let r = render(&[a, b]);
        assert_eq!(at(&r, 25, 50), 255);
        assert_eq!(at(&r, 75, 50), 255);
        assert_eq!(at(&r, 50, 50), 0);
    }

    #[test]
    fn a_none_mask_changes_nothing_and_lighten_adds_its_area() {
        let off = rect(-30.0, 0.0, 10.0, 10.0, MaskMode::None);
        let a = rect(10.0, 0.0, 40.0, 40.0, MaskMode::Lighten);
        let r = render(&[off, a]);
        assert_eq!(at(&r, 20, 50), 0);
        assert_eq!(at(&r, 75, 50), 255);
    }

    #[test]
    fn the_feather_falls_off_monotonically_across_the_edge() {
        let mut m = rect(0.0, 0.0, 60.0, 60.0, MaskMode::Add);
        m.feather = 12.0;
        let r = render(&[m]);
        let row: Vec<u8> = (50..100).map(|x| at(&r, x, 50)).collect();
        assert!(row.windows(2).all(|w| w[1] <= w[0]), "{row:?}");
        assert_eq!(row[0], 255);
        // Le bord (x = 80) est à mi-hauteur, la transition s'étale de part et d'autre.
        let edge = at(&r, 80, 50);
        assert!((100..=155).contains(&edge), "{edge}");
        assert!(at(&r, 86, 50) > 0 && at(&r, 74, 50) < 255);
    }

    #[test]
    fn expansion_grows_and_shrinks_the_shape() {
        let mut grown = rect(0.0, 0.0, 40.0, 40.0, MaskMode::Add);
        grown.expansion = 5.0;
        let r = render(&[grown]);
        assert_eq!(at(&r, 27, 50), 255); // 3 px hors du rectangle d'origine
        let mut shrunk = rect(0.0, 0.0, 40.0, 40.0, MaskMode::Add);
        shrunk.expansion = -5.0;
        let r = render(&[shrunk]);
        assert_eq!(at(&r, 32, 50), 0); // 2 px dans le rectangle d'origine
        assert_eq!(at(&r, 50, 50), 255);
    }

    #[test]
    fn a_soft_mask_is_drawn_smaller_and_a_sharp_one_at_full_size() {
        let mut soft = rect(0.0, 0.0, 400.0, 400.0, MaskMode::Add);
        soft.feather = 40.0;
        let sharp = rect(0.0, 0.0, 100.0, 100.0, MaskMode::Add);
        assert_eq!(mask_scale(&[soft.clone()], (1920.0, 1080.0), 1.0), 0.075);
        assert_eq!(mask_scale(&[soft, sharp], (1920.0, 1080.0), 1.0), 1.0);
        // Un calque géant reste sous le plafond de côté.
        let big = mask_scale(&[], (10_000.0, 100.0), 1.0);
        assert!((10_000.0 * big).round() as u32 <= MAX_MASK_SIDE);
    }

    /// Mesure (ignorée) : `cargo test -p editor-graphics --release a_feathered_1080p -- --ignored
    /// --nocapture`. Budget 0.6 : un masque adouci en 1080p ≤ 2 ms (`bench/RESULTS.md`).
    #[test]
    #[ignore]
    fn a_feathered_1080p_mask_fits_its_budget() {
        let mut renderer = MaskRenderer::new();
        for feather in [0.0, 4.0, 8.0, 12.0, 20.0, 60.0] {
            let mut m = MaskFrame {
                path: BezierPath {
                    points: (0..12)
                        .map(|i| {
                            let a = i as f32 / 12.0 * std::f32::consts::TAU;
                            BezierPoint::corner(700.0 * a.cos(), 400.0 * a.sin())
                        })
                        .collect(),
                    closed: true,
                },
                ..rect(0.0, 0.0, 1.0, 1.0, MaskMode::Add)
            };
            m.feather = feather;
            let masks = [m];
            let scale = mask_scale(&masks, (1920.0, 1080.0), 1.0);
            let runs = 20;
            let start = std::time::Instant::now();
            for _ in 0..runs {
                std::hint::black_box(renderer.render(&masks, (1920.0, 1080.0), scale));
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / f64::from(runs);
            println!("adoucissement {feather} px : {ms:.2} ms (échelle {scale})");
        }
    }
}
