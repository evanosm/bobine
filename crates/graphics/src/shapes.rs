//! Formes (0.6-B) : dessin d'une `ShapeFrame` (tracé de Bézier évalué, remplissage, contour,
//! trim path) en une image RGBA prémultipliée, comme le texte. Repris de `graphics/shapes.rs`
//! du tag `avant-refresh` (V3) : ici le moteur ne connaît plus le type de forme, il ne dessine
//! que des tracés (`editor_core::shapes::shape_at` a tout ramené à un `BezierPath`).
//!
//! L'image est CENTRÉE sur l'origine de la forme (le centre du clip) : la composition pose le
//! centre du calque sur la position du clip, sans rien savoir de la géométrie.

use crate::Raster;
use crate::text::{context_of, rgba};
use editor_core::graphics::parse_color;
use editor_core::path::BezierPath;
use editor_core::shapes::{LineCap, LineJoin, ShapeFrame, ShapePaint, StrokeFrame};
use vello_cpu::kurbo::{Affine, BezPath, Cap, Join, PathEl, Point, Stroke};
use vello_cpu::peniko::{ColorStop, Gradient};
use vello_cpu::{Pixmap, RenderContext, Resources};

/// Tolérance d'aplatissement du trim path, en pixels de rastérisation.
const TOLERANCE: f64 = 0.2;
/// Plus grand côté d'une image de forme (limite des textures wgpu) : au-delà, la forme est
/// dessinée moins finement, jamais coupée.
const MAX_PIXELS: f32 = 8192.0;
/// Limite d'un angle en pointe (celle de kurbo par défaut) : la pointe dépasse au plus de
/// `MITER_LIMIT × épaisseur / 2`.
const MITER_LIMIT: f64 = 4.0;

/// Moteur des formes : sans police (un projet sans texte ne les charge pas), tampons gardés
/// d'une image à l'autre.
#[derive(Default)]
pub struct ShapeRenderer {
    context: Option<RenderContext>,
    resources: Resources,
}

/// Ce que le contour ajoute autour des points, en pixels de séquence.
fn stroke_reach(stroke: Option<&StrokeFrame>) -> f32 {
    let Some(stroke) = stroke.filter(|s| s.width > 0.0) else {
        return 0.0;
    };
    let half = stroke.width / 2.0;
    match (stroke.join, stroke.cap) {
        (LineJoin::Miter, _) => half * MITER_LIMIT as f32,
        // Un bout carré dépasse en diagonale de √2 fois la demi-épaisseur.
        (_, LineCap::Square) => half * std::f32::consts::SQRT_2,
        _ => half,
    }
}

/// Demi-taille du calque d'une forme (pixels de séquence), autour de son origine : points ET
/// poignées (un tracé de Bézier reste dans l'enveloppe de ses points de contrôle), plus le
/// contour et un pixel d'anticrénelage.
pub fn shape_half_extent(frame: &ShapeFrame) -> (f32, f32) {
    let (mut hx, mut hy) = (0.0f32, 0.0f32);
    for segment in frame.path.segments() {
        for p in [segment.from, segment.control1, segment.control2, segment.to] {
            hx = hx.max(p.x.abs());
            hy = hy.max(p.y.abs());
        }
    }
    let reach = stroke_reach(frame.stroke.as_ref()) + 1.0;
    (hx + reach, hy + reach)
}

/// Le tracé en courbes de kurbo, en pixels de séquence.
fn bez_path(path: &BezierPath) -> BezPath {
    let mut out = BezPath::new();
    let point = |v: editor_core::model::Vec2| Point::new(f64::from(v.x), f64::from(v.y));
    let segments = path.segments();
    if let Some(first) = segments.first() {
        out.move_to(point(first.from));
    } else if let Some(only) = path.points.first() {
        out.move_to(point(only.position));
    }
    for s in &segments {
        out.curve_to(point(s.control1), point(s.control2), point(s.to));
    }
    if path.closed {
        out.close_path();
    }
    out
}

/// Ligne brisée de `path` (aplati à `tolerance`), avec la longueur cumulée à chaque sommet.
fn flattened(path: &BezPath, tolerance: f64) -> (Vec<Point>, Vec<f64>) {
    let mut points: Vec<Point> = Vec::new();
    let mut start = None;
    vello_cpu::kurbo::flatten(path, tolerance, |el| match el {
        PathEl::MoveTo(p) => {
            start = Some(p);
            points.push(p);
        }
        PathEl::LineTo(p) => points.push(p),
        // La fermeture revient au départ : le trim mesure aussi ce dernier côté.
        PathEl::ClosePath => points.extend(start),
        _ => {}
    });
    let mut lengths = Vec::with_capacity(points.len());
    let mut total = 0.0;
    for (i, p) in points.iter().enumerate() {
        if i > 0 {
            total += (*p - points[i - 1]).hypot();
        }
        lengths.push(total);
    }
    (points, lengths)
}

/// Point à la distance `d` (0 ≤ d ≤ longueur) le long de la ligne brisée.
fn point_at(points: &[Point], lengths: &[f64], d: f64) -> Point {
    let i = lengths
        .partition_point(|&l| l < d)
        .clamp(1, points.len() - 1);
    let (la, lb) = (lengths[i - 1], lengths[i]);
    let t = if lb > la { (d - la) / (lb - la) } else { 0.0 };
    points[i - 1].lerp(points[i], t)
}

/// Morceau de la ligne brisée entre les distances `a` et `b` (0 ≤ a ≤ b ≤ longueur).
fn piece(points: &[Point], lengths: &[f64], a: f64, b: f64, out: &mut Vec<Point>) {
    out.push(point_at(points, lengths, a));
    for (p, &l) in points.iter().zip(lengths) {
        if l > a && l < b {
            out.push(*p);
        }
    }
    out.push(point_at(points, lengths, b));
}

/// Les morceaux du contour gardés par le trim path : `start..end` (parts de la longueur),
/// décalés de `offset` tours, qui reviennent au début une fois passé la fin. Sur un tracé
/// fermé, un morceau qui passe par le point de départ reste d'un seul tenant.
fn trimmed(path: &BezPath, closed: bool, frame: &ShapeFrame, tolerance: f64) -> Vec<BezPath> {
    let (points, lengths) = flattened(path, tolerance);
    let total = lengths.last().copied().unwrap_or(0.0);
    if points.len() < 2 || total <= 0.0 {
        return Vec::new();
    }
    let span = f64::from(frame.trim_end - frame.trim_start);
    if span <= 0.0 {
        return Vec::new();
    }
    let a = (f64::from(frame.trim_start) + f64::from(frame.trim_offset)).rem_euclid(1.0) * total;
    let b = a + span * total;
    let mut pieces: Vec<Vec<Point>> = Vec::new();
    if b <= total {
        let mut one = Vec::new();
        piece(&points, &lengths, a, b, &mut one);
        pieces.push(one);
    } else {
        let mut head = Vec::new();
        piece(&points, &lengths, a, total, &mut head);
        let mut tail = Vec::new();
        piece(&points, &lengths, 0.0, (b - total).min(total), &mut tail);
        if closed {
            head.extend(tail.into_iter().skip(1));
            pieces.push(head);
        } else {
            pieces.push(head);
            pieces.push(tail);
        }
    }
    pieces
        .into_iter()
        .map(|line| {
            let mut out = BezPath::new();
            for (i, p) in line.into_iter().enumerate() {
                if i == 0 {
                    out.move_to(p);
                } else {
                    out.line_to(p);
                }
            }
            out
        })
        .collect()
}

fn color(hex: &str) -> vello_cpu::color::AlphaColor<vello_cpu::color::Srgb> {
    rgba(parse_color(hex).unwrap_or([255; 4]), 1.0)
}

fn point(v: editor_core::model::Vec2) -> Point {
    Point::new(f64::from(v.x), f64::from(v.y))
}

/// Peinture d'une couleur ou d'un dégradé (points en pixels de séquence depuis l'origine de la
/// forme, transformés comme la géométrie).
fn set_paint(ctx: &mut RenderContext, paint: &ShapePaint) {
    let stops = |stops: &[editor_core::shapes::GradientStop]| -> Vec<ColorStop> {
        stops
            .iter()
            .map(|s| ColorStop::from((s.offset, color(&s.color))))
            .collect()
    };
    match paint {
        ShapePaint::Solid { color: c } => ctx.set_paint(color(c)),
        ShapePaint::LinearGradient {
            start,
            end,
            stops: s,
        } => ctx.set_paint(
            Gradient::new_linear(point(*start), point(*end)).with_stops(stops(s).as_slice()),
        ),
        ShapePaint::RadialGradient {
            center,
            radius,
            stops: s,
        } => ctx.set_paint(
            Gradient::new_radial(point(*center), *radius).with_stops(stops(s).as_slice()),
        ),
    }
}

impl ShapeRenderer {
    pub fn new() -> ShapeRenderer {
        ShapeRenderer::default()
    }

    /// Dessine une forme à l'échelle de rastérisation `scale` (voir `raster_scale`), centrée
    /// sur son origine. Même entrée, mêmes pixels.
    pub fn render(&mut self, frame: &ShapeFrame, scale: f32) -> Raster {
        let (hx, hy) = shape_half_extent(frame);
        let (w, h) = (2.0 * hx, 2.0 * hy);
        // Une forme géante est dessinée moins finement plutôt que de dépasser 8192 px.
        let scale = scale
            .max(0.01)
            .min(MAX_PIXELS / w.max(1.0))
            .min(MAX_PIXELS / h.max(1.0));
        // Côtés pairs : l'origine tombe exactement au centre de l'image.
        let even = |side: f32| ((side * scale / 2.0).ceil().max(1.0) * 2.0) as u16;
        let (width, height) = (even(w), even(h));
        let ctx = context_of(&mut self.context, width, height);
        let s = f64::from(scale);
        ctx.set_transform(
            Affine::translate((f64::from(width) / 2.0, f64::from(height) / 2.0)) * Affine::scale(s),
        );
        let path = bez_path(&frame.path);
        if let Some(fill) = &frame.fill
            && frame.path.points.len() >= 2
        {
            set_paint(ctx, fill);
            ctx.fill_path(&path);
        }
        if let Some(stroke) = frame.stroke.as_ref().filter(|s| s.width > 0.0) {
            set_paint(ctx, &stroke.paint);
            ctx.set_stroke(
                Stroke::new(f64::from(stroke.width))
                    .with_join(match stroke.join {
                        LineJoin::Miter => Join::Miter,
                        LineJoin::Round => Join::Round,
                        LineJoin::Bevel => Join::Bevel,
                    })
                    .with_miter_limit(MITER_LIMIT)
                    .with_caps(match stroke.cap {
                        LineCap::Butt => Cap::Butt,
                        LineCap::Round => Cap::Round,
                        LineCap::Square => Cap::Square,
                    }),
            );
            let whole = frame.trim_start <= 0.0 && frame.trim_end >= 1.0;
            if whole {
                ctx.stroke_path(&path);
            } else {
                for part in trimmed(&path, frame.path.closed, frame, TOLERANCE / s) {
                    ctx.stroke_path(&part);
                }
            }
        }
        let mut pixmap = Pixmap::new(width, height);
        ctx.flush();
        ctx.render(&mut pixmap, &mut self.resources);
        Raster::from_pixmap(pixmap, scale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::Flicks;
    use editor_core::model::{Animatable, Vec2};
    use editor_core::shapes::{ShapeGeometry, ShapeSource, ShapeStroke, TrimPath, shape_at};

    fn square(fill: Option<&str>, stroke: Option<f32>, trim_end: f32) -> ShapeFrame {
        let shape = ShapeSource {
            geometry: ShapeGeometry::Rectangle {
                size: Animatable::Static(Vec2 { x: 100.0, y: 100.0 }),
                corner_radius: Animatable::Static(0.0),
            },
            fill: fill.map(|c| ShapePaint::Solid { color: c.into() }),
            stroke: stroke.map(|width| ShapeStroke {
                paint: ShapePaint::Solid {
                    color: "#00FF00".into(),
                },
                width: Animatable::Static(width),
                join: LineJoin::Round,
                cap: LineCap::Butt,
            }),
            trim: TrimPath {
                end: Animatable::Static(trim_end),
                ..TrimPath::default()
            },
        };
        shape_at(&shape, Flicks::ZERO)
    }

    /// Pixel (x, y) depuis le CENTRE de l'image : (r, g, b, a).
    fn at(raster: &Raster, x: i32, y: i32) -> [u8; 4] {
        let cx = raster.width as i32 / 2 + x;
        let cy = raster.height as i32 / 2 + y;
        let i = (cy as usize * raster.width as usize + cx as usize) * 4;
        [
            raster.pixels[i],
            raster.pixels[i + 1],
            raster.pixels[i + 2],
            raster.pixels[i + 3],
        ]
    }

    #[test]
    fn a_filled_square_is_centered_on_the_shape_origin() {
        let raster = ShapeRenderer::new().render(&square(Some("#FF0000"), None, 1.0), 1.0);
        // 100 px + 1 px d'anticrénelage de chaque côté.
        assert_eq!((raster.width, raster.height), (102, 102));
        assert_eq!(raster.size, (102.0, 102.0));
        assert_eq!(at(&raster, 0, 0), [255, 0, 0, 255]);
        assert_eq!(at(&raster, 45, -45), [255, 0, 0, 255]);
        assert_eq!(at(&raster, 51, 0)[3], 0, "outside");
    }

    #[test]
    fn the_raster_scale_draws_more_pixels_for_the_same_layer_size() {
        let raster = ShapeRenderer::new().render(&square(Some("#FF0000"), None, 1.0), 2.0);
        assert_eq!((raster.width, raster.height), (204, 204));
        assert_eq!(raster.size, (102.0, 102.0));
    }

    #[test]
    fn a_trimmed_outline_draws_only_its_part_starting_at_the_top() {
        // Le rectangle part de son coin haut-droit, sens horaire : la première moitié couvre
        // le côté droit et le bas, rien à gauche.
        let raster = ShapeRenderer::new().render(&square(None, Some(6.0), 0.5), 1.0);
        assert!(at(&raster, 50, -20)[1] > 200, "right side drawn");
        assert_eq!(at(&raster, -50, 20)[3], 0, "left side not drawn");
        assert_eq!(at(&raster, 0, 0)[3], 0, "no fill");
        let full = ShapeRenderer::new().render(&square(None, Some(6.0), 1.0), 1.0);
        assert!(at(&full, -50, 20)[1] > 200, "whole outline");
    }

    #[test]
    fn an_empty_trim_draws_no_outline() {
        let raster = ShapeRenderer::new().render(&square(None, Some(6.0), 0.0), 1.0);
        assert!(raster.pixels.iter().all(|&b| b == 0));
    }

    #[test]
    fn a_miter_stroke_gets_room_for_its_corners() {
        let mut frame = square(None, Some(10.0), 1.0);
        if let Some(stroke) = frame.stroke.as_mut() {
            stroke.join = LineJoin::Miter;
        }
        // 50 + 4 × 5 + 1.
        assert_eq!(shape_half_extent(&frame), (71.0, 71.0));
    }

    #[test]
    fn a_huge_shape_is_drawn_at_most_8192_pixels_wide() {
        let mut frame = square(Some("#FF0000"), None, 1.0);
        frame.path = editor_core::shapes::geometry_path(
            &ShapeGeometry::Ellipse {
                size: Animatable::Static(Vec2 {
                    x: 20_000.0,
                    y: 10.0,
                }),
            },
            Flicks::ZERO,
        );
        let raster = ShapeRenderer::new().render(&frame, 1.0);
        assert!(raster.width <= 8192, "{}", raster.width);
        assert!((raster.size.0 - 20_002.0).abs() < 4.0, "{:?}", raster.size);
    }

    #[test]
    fn a_linear_gradient_goes_from_its_first_to_its_last_color() {
        let mut frame = square(Some("#000000"), None, 1.0);
        frame.fill = Some(ShapePaint::LinearGradient {
            start: Vec2 { x: -50.0, y: 0.0 },
            end: Vec2 { x: 50.0, y: 0.0 },
            stops: vec![
                editor_core::shapes::GradientStop {
                    offset: 0.0,
                    color: "#FF0000".into(),
                },
                editor_core::shapes::GradientStop {
                    offset: 1.0,
                    color: "#0000FF".into(),
                },
            ],
        });
        let raster = ShapeRenderer::new().render(&frame, 1.0);
        let left = at(&raster, -48, 0);
        let right = at(&raster, 48, 0);
        assert!(left[0] > 200 && left[2] < 60, "{left:?}");
        assert!(right[2] > 200 && right[0] < 60, "{right:?}");
    }
}
