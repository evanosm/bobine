//! Texte sur un tracé (0.3) : le tracé de Bézier est aplati en une ligne brisée, mesurée une
//! fois ; chaque lettre est ensuite posée à sa distance le long du tracé, tournée selon la
//! tangente. Calcul simple et déterministe (mêmes points → mêmes positions).

use editor_core::text_animators::BezierPoint;
use vello_cpu::kurbo::{BezPath, PathEl, Point};

/// Tolérance d'aplatissement, en pixels de rastérisation.
const TOLERANCE: f64 = 0.2;

/// Ligne brisée qui suit le tracé, avec la longueur cumulée à chaque sommet.
pub(crate) struct Polyline {
    points: Vec<Point>,
    lengths: Vec<f64>,
    closed: bool,
}

impl Polyline {
    /// Tracé des points (pixels du calque × `scale`, origine au centre du clip).
    pub(crate) fn new(points: &[BezierPoint], closed: bool, scale: f32) -> Polyline {
        let s = f64::from(scale);
        let px = |x: f32, y: f32| Point::new(f64::from(x) * s, f64::from(y) * s);
        let mut path = BezPath::new();
        if let Some(first) = points.first() {
            path.move_to(px(first.position.x, first.position.y));
            let count = if closed {
                points.len()
            } else {
                points.len() - 1
            };
            for i in 0..count {
                let p = &points[i];
                let next = &points[(i + 1) % points.len()];
                path.curve_to(
                    px(p.position.x + p.out_handle.x, p.position.y + p.out_handle.y),
                    px(
                        next.position.x + next.in_handle.x,
                        next.position.y + next.in_handle.y,
                    ),
                    px(next.position.x, next.position.y),
                );
            }
        }
        let mut out: Vec<Point> = Vec::new();
        vello_cpu::kurbo::flatten(&path, TOLERANCE, |el| match el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) => out.push(p),
            _ => {}
        });
        let mut lengths = Vec::with_capacity(out.len());
        let mut total = 0.0;
        for (i, p) in out.iter().enumerate() {
            if i > 0 {
                total += (*p - out[i - 1]).hypot();
            }
            lengths.push(total);
        }
        Polyline {
            points: out,
            lengths,
            closed,
        }
    }

    pub(crate) fn length(&self) -> f64 {
        self.lengths.last().copied().unwrap_or(0.0)
    }

    /// Boîte englobante (x0, y0, x1, y1), en pixels de rastérisation.
    pub(crate) fn bounds(&self) -> (f64, f64, f64, f64) {
        self.points.iter().fold(
            (f64::MAX, f64::MAX, f64::MIN, f64::MIN),
            |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
        )
    }

    /// Point et angle de la tangente (radians) à la distance `d` le long du tracé. Un tracé
    /// fermé fait le tour ; un tracé ouvert est prolongé en ligne droite à ses deux bouts.
    pub(crate) fn at(&self, d: f64) -> (Point, f64) {
        let n = self.points.len();
        if n < 2 {
            let p = self.points.first().copied().unwrap_or(Point::ORIGIN);
            return (p, 0.0);
        }
        let total = self.length();
        let d = if self.closed && total > 0.0 {
            d.rem_euclid(total)
        } else {
            d
        };
        // Segment qui contient `d` (recherche dichotomique sur les longueurs cumulées).
        let i = self.lengths.partition_point(|&l| l <= d).clamp(1, n - 1);
        let (a, b) = (self.points[i - 1], self.points[i]);
        let (la, lb) = (self.lengths[i - 1], self.lengths[i]);
        let t = if lb > la { (d - la) / (lb - la) } else { 0.0 };
        let angle = (b.y - a.y).atan2(b.x - a.x);
        (a.lerp(b, t), angle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::model::Vec2;

    fn corner(x: f32, y: f32) -> BezierPoint {
        BezierPoint {
            position: Vec2 { x, y },
            in_handle: Vec2::ZERO,
            out_handle: Vec2::ZERO,
        }
    }

    #[test]
    fn a_straight_path_is_measured_and_extended_past_its_ends() {
        let line = Polyline::new(&[corner(0.0, 0.0), corner(100.0, 0.0)], false, 2.0);
        assert!((line.length() - 200.0).abs() < 1e-6);
        let (p, angle) = line.at(50.0);
        assert!((p.x - 50.0).abs() < 1e-6 && angle.abs() < 1e-9);
        let (past, _) = line.at(250.0);
        assert!((past.x - 250.0).abs() < 1e-6);
    }

    #[test]
    fn a_closed_path_wraps_around() {
        let square = Polyline::new(
            &[
                corner(0.0, 0.0),
                corner(10.0, 0.0),
                corner(10.0, 10.0),
                corner(0.0, 10.0),
            ],
            true,
            1.0,
        );
        assert!((square.length() - 40.0).abs() < 1e-6);
        let (p, angle) = square.at(45.0);
        assert!((p.x - 5.0).abs() < 1e-6 && p.y.abs() < 1e-6);
        assert!(angle.abs() < 1e-9);
    }
}
