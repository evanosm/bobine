//! Tracé de Bézier (0.6-0) : UN seul type de tracé pour tout Bobine. Les formes (tracé libre),
//! les chemins de mouvement, les tracés importés d'un SVG et les masques (0.5) l'utilisent ;
//! le texte sur un tracé (0.3) garde ses points animés un par un mais s'évalue en ces mêmes
//! `BezierPoint` (`text_animators::PathFrame`), ce que dessine `editor-graphics`.
//!
//! Repère : pixels, origine au CENTRE du calque, x vers la droite, y vers le bas. Les poignées
//! sont des DÉCALAGES depuis le point (`{0, 0}` = coin net).
//!
//! Un tracé s'anime en entier (`Animatable<BezierPath>`, keyframes posées par `SetShapePath`) :
//! toutes ses keyframes ont le même nombre de points et la même fermeture, sinon le projet est
//! refusé (`animated_path_problem`). L'interpolation va point à point.

use crate::animation::{Lerp, keys_problem};
use crate::model::{Animatable, Vec2};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Points d'un tracé, au plus (un projet reçu avec plus est refusé).
pub const MAX_PATH_POINTS: usize = 1024;
/// Plus grande coordonnée (point ou poignée), en pixels, en valeur absolue.
pub const MAX_PATH_COORD: f32 = 100_000.0;

/// A point of a Bézier path, in pixels from the layer center (+y down). Handles are offsets
/// from `position` ({0, 0} = sharp corner): `in_handle` shapes the curve arriving at the
/// point, `out_handle` the curve leaving it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct BezierPoint {
    pub position: Vec2,
    #[serde(default)]
    pub in_handle: Vec2,
    #[serde(default)]
    pub out_handle: Vec2,
}

impl BezierPoint {
    /// Un coin net (sans poignée).
    pub fn corner(x: f32, y: f32) -> BezierPoint {
        BezierPoint {
            position: Vec2 { x, y },
            in_handle: Vec2::ZERO,
            out_handle: Vec2::ZERO,
        }
    }
}

/// A Bézier path (0.6): 2 to 1024 points, open or closed. Animated as a whole: every keyframe
/// of a path has the same number of points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct BezierPath {
    pub points: Vec<BezierPoint>,
    /// The last point joins the first.
    #[serde(default)]
    pub closed: bool,
}

/// Un segment cubique : départ, deux points de contrôle (absolus), arrivée.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cubic {
    pub from: Vec2,
    pub control1: Vec2,
    pub control2: Vec2,
    pub to: Vec2,
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2 {
        x: a.x + b.x,
        y: a.y + b.y,
    }
}

impl BezierPath {
    /// Les segments cubiques du tracé, dans l'ordre (le segment de fermeture en dernier) :
    /// ce que le rendu dessine, sans avoir à connaître les poignées relatives.
    pub fn segments(&self) -> Vec<Cubic> {
        let n = self.points.len();
        let count = if self.closed { n } else { n.saturating_sub(1) };
        (0..count)
            .map(|i| {
                let a = self.points[i];
                let b = self.points[(i + 1) % n];
                Cubic {
                    from: a.position,
                    control1: add(a.position, a.out_handle),
                    control2: add(b.position, b.in_handle),
                    to: b.position,
                }
            })
            .collect()
    }
}

impl Lerp for BezierPoint {
    fn lerp(a: &BezierPoint, b: &BezierPoint, t: f32) -> BezierPoint {
        BezierPoint {
            position: Vec2::lerp(&a.position, &b.position, t),
            in_handle: Vec2::lerp(&a.in_handle, &b.in_handle, t),
            out_handle: Vec2::lerp(&a.out_handle, &b.out_handle, t),
        }
    }
}

impl Lerp for BezierPath {
    /// Point à point. Deux tracés incompatibles (nombre de points, fermeture) ne passent pas
    /// les invariants ; s'il en arrivait un, la valeur saute d'une keyframe à l'autre.
    fn lerp(a: &BezierPath, b: &BezierPath, t: f32) -> BezierPath {
        if !same_shape(a, b) {
            return if t < 1.0 { a.clone() } else { b.clone() };
        }
        BezierPath {
            points: a
                .points
                .iter()
                .zip(&b.points)
                .map(|(p, q)| BezierPoint::lerp(p, q, t))
                .collect(),
            closed: a.closed,
        }
    }
}

/// Même nombre de points et même fermeture : les deux tracés s'interpolent.
pub fn same_shape(a: &BezierPath, b: &BezierPath) -> bool {
    a.points.len() == b.points.len() && a.closed == b.closed
}

fn coord_ok(v: Vec2) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.x.abs() <= MAX_PATH_COORD && v.y.abs() <= MAX_PATH_COORD
}

/// Problème d'un tracé reçu (projet, Bob, MCP, SVG), `None` s'il est sain.
pub fn path_problem(path: &BezierPath) -> Option<String> {
    if !(2..=MAX_PATH_POINTS).contains(&path.points.len()) {
        return Some(format!("a path needs 2 to {MAX_PATH_POINTS} points"));
    }
    let bad = path
        .points
        .iter()
        .any(|p| !coord_ok(p.position) || !coord_ok(p.in_handle) || !coord_ok(p.out_handle));
    if bad {
        return Some(format!(
            "path points and handles must be finite, within ±{MAX_PATH_COORD}"
        ));
    }
    None
}

/// Problème d'un tracé animé : chaque keyframe saine, triées, et TOUTES de la même forme que
/// la première (même nombre de points, même fermeture).
pub fn animated_path_problem(anim: &Animatable<BezierPath>) -> Option<String> {
    if let Some(problem) = keys_problem(anim) {
        return Some(format!("path: {problem}"));
    }
    match anim {
        Animatable::Static(path) => path_problem(path),
        Animatable::Keyframed(keys) => {
            let first = &keys.first()?.value;
            for key in keys {
                if let Some(problem) = path_problem(&key.value) {
                    return Some(problem);
                }
                if !same_shape(first, &key.value) {
                    return Some(format!(
                        "every keyframe of a path must have the same number of points and the \
                         same closing ({} points, closed: {}); the keyframe at {} has {} points, \
                         closed: {}",
                        first.points.len(),
                        first.closed,
                        key.time.0,
                        key.value.points.len(),
                        key.value.closed
                    ));
                }
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Easing, Keyframe};
    use crate::time::Flicks;

    fn square(side: f32) -> BezierPath {
        let h = side / 2.0;
        BezierPath {
            points: vec![
                BezierPoint::corner(-h, -h),
                BezierPoint::corner(h, -h),
                BezierPoint::corner(h, h),
                BezierPoint::corner(-h, h),
            ],
            closed: true,
        }
    }

    fn key(seconds: i64, path: BezierPath) -> Keyframe<BezierPath> {
        Keyframe {
            tangents: None,
            time: Flicks::from_seconds(seconds),
            value: path,
            easing: Easing::Linear,
        }
    }

    #[test]
    fn a_path_is_interpolated_point_by_point() {
        let anim = Animatable::Keyframed(vec![key(0, square(100.0)), key(2, square(200.0))]);
        let half = anim.value_at(Flicks::from_seconds(1));
        assert_eq!(half, square(150.0));
    }

    /// Mêmes valeurs dans `ui/src/project/shapes.test.ts` (« un tracé animé suit le morphing ») :
    /// la boîte de l'overlay suit le tracé interpolé, easing compris.
    #[test]
    fn a_morph_gives_the_reference_values_shared_with_the_viewer_overlay() {
        let from = BezierPath {
            points: vec![
                BezierPoint::corner(-100.0, 0.0),
                BezierPoint {
                    position: Vec2 { x: 100.0, y: 0.0 },
                    in_handle: Vec2 { x: -40.0, y: 0.0 },
                    out_handle: Vec2::ZERO,
                },
            ],
            closed: false,
        };
        let to = BezierPath {
            points: vec![
                BezierPoint::corner(-200.0, 50.0),
                BezierPoint {
                    position: Vec2 {
                        x: 300.0,
                        y: -100.0,
                    },
                    in_handle: Vec2 { x: 0.0, y: 80.0 },
                    out_handle: Vec2::ZERO,
                },
            ],
            closed: false,
        };
        let mut start = key(0, from);
        start.easing = Easing::EaseIn;
        let anim = Animatable::Keyframed(vec![start, key(2, to)]);
        let p = anim.value_at(Flicks::from_seconds(1)).points[1];
        assert!((p.position.x - 163.071).abs() < 0.01, "{p:?}");
        assert!((p.position.y + 31.536).abs() < 0.01, "{p:?}");
        assert!((p.in_handle.x + 27.386).abs() < 0.01, "{p:?}");
        assert!((p.in_handle.y - 25.229).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn an_animated_path_whose_point_count_changes_is_refused() {
        let mut triangle = square(100.0);
        triangle.points.pop();
        let anim = Animatable::Keyframed(vec![key(0, square(100.0)), key(1, triangle)]);
        let problem = animated_path_problem(&anim).unwrap_or_default();
        assert!(problem.contains("same number of points"), "{problem}");
    }

    #[test]
    fn an_animated_path_that_opens_is_refused() {
        let mut open = square(100.0);
        open.closed = false;
        let anim = Animatable::Keyframed(vec![key(0, square(100.0)), key(1, open)]);
        assert!(animated_path_problem(&anim).is_some());
    }

    #[test]
    fn a_path_with_infinite_or_huge_coordinates_is_refused() {
        let mut path = square(100.0);
        path.points[1].out_handle.x = f32::INFINITY;
        assert!(path_problem(&path).is_some());
        let mut far = square(100.0);
        far.points[0].position.y = 1e9;
        assert!(path_problem(&far).is_some());
        assert!(path_problem(&square(100.0)).is_none());
    }

    #[test]
    fn a_path_needs_at_least_two_points_and_at_most_the_cap() {
        let one = BezierPath {
            points: vec![BezierPoint::corner(0.0, 0.0)],
            closed: false,
        };
        assert!(path_problem(&one).is_some());
        let many = BezierPath {
            points: vec![BezierPoint::corner(0.0, 0.0); MAX_PATH_POINTS + 1],
            closed: false,
        };
        assert!(path_problem(&many).is_some());
    }

    #[test]
    fn a_closed_path_has_one_segment_per_point() {
        assert_eq!(square(10.0).segments().len(), 4);
        let mut open = square(10.0);
        open.closed = false;
        assert_eq!(open.segments().len(), 3);
    }
}
