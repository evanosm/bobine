//! Tangentes spatiales de la position (0.6) : le chemin d'une keyframe à la suivante est une
//! courbe de Bézier cubique (points de contrôle = poignées des deux keyframes) au lieu d'une
//! ligne droite. L'easing donne la part du CHEMIN parcourue (longueur d'arc), pas le paramètre
//! de la courbe : la vitesse le long du chemin suit l'easing comme sur une ligne droite.
//!
//! Même calcul en TS (`ui/src/project/spatial.ts`), valeurs de référence communes dans les deux
//! tests : le chemin de mouvement du viewer et le rendu doivent tomber au même pixel.

use crate::model::{Tangents, Vec2};

/// Nombre de morceaux de la table des longueurs (même valeur en TS).
const SAMPLES: usize = 32;

/// Le segment d'une keyframe `a` à la suivante `b` : extrémités et points de contrôle absolus.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub p0: Vec2,
    pub p1: Vec2,
    pub p2: Vec2,
    pub p3: Vec2,
}

fn add(a: Vec2, b: Vec2) -> Vec2 {
    Vec2 {
        x: a.x + b.x,
        y: a.y + b.y,
    }
}

fn sub(a: Vec2, b: Vec2) -> Vec2 {
    Vec2 {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}

fn mix(a: Vec2, b: Vec2, t: f32) -> Vec2 {
    Vec2 {
        x: a.x + (b.x - a.x) * t,
        y: a.y + (b.y - a.y) * t,
    }
}

fn length(v: Vec2) -> f32 {
    (v.x * v.x + v.y * v.y).sqrt()
}

/// Une poignée lue d'un projet : non finie, elle compte pour nulle (un projet reçu est hostile).
fn handle(v: Option<Vec2>) -> Vec2 {
    match v {
        Some(v) if v.x.is_finite() && v.y.is_finite() => v,
        _ => Vec2::ZERO,
    }
}

impl Segment {
    /// Le segment de `a` (poignée de sortie) à `b` (poignée d'entrée), `None` si les deux
    /// poignées sont nulles : ligne droite, interpolée comme avant la 0.6.
    pub fn new(
        a: Vec2,
        a_tangents: Option<Tangents>,
        b: Vec2,
        b_tangents: Option<Tangents>,
    ) -> Option<Segment> {
        let out = handle(a_tangents.map(|t| t.out_handle));
        let into = handle(b_tangents.map(|t| t.in_handle));
        if out == Vec2::ZERO && into == Vec2::ZERO {
            return None;
        }
        Some(Segment {
            p0: a,
            p1: add(a, out),
            p2: add(b, into),
            p3: b,
        })
    }

    /// Point de la courbe au paramètre `u` (0 à 1).
    pub fn point(&self, u: f32) -> Vec2 {
        let a = mix(self.p0, self.p1, u);
        let b = mix(self.p1, self.p2, u);
        let c = mix(self.p2, self.p3, u);
        mix(mix(a, b, u), mix(b, c, u), u)
    }

    /// Longueurs cumulées aux paramètres `i / SAMPLES` (la courbe approchée par 32 cordes).
    fn lengths(&self) -> [f32; SAMPLES + 1] {
        let mut table = [0.0; SAMPLES + 1];
        let mut previous = self.p0;
        for i in 1..=SAMPLES {
            let p = self.point(i as f32 / SAMPLES as f32);
            table[i] = table[i - 1] + length(sub(p, previous));
            previous = p;
        }
        table
    }

    /// Longueur du chemin (en pixels).
    pub fn arc_length(&self) -> f32 {
        self.lengths()[SAMPLES]
    }

    /// Le paramètre `u` où la part `progress` (0 à 1) de la longueur est parcourue.
    pub fn param_at(&self, progress: f32) -> f32 {
        let table = self.lengths();
        let total = table[SAMPLES];
        if total <= 1e-6 {
            return progress.clamp(0.0, 1.0);
        }
        let target = progress.clamp(0.0, 1.0) * total;
        for i in 0..SAMPLES {
            let (from, to) = (table[i], table[i + 1]);
            if target <= to {
                let part = if to - from > 1e-9 {
                    (target - from) / (to - from)
                } else {
                    0.0
                };
                return (i as f32 + part) / SAMPLES as f32;
            }
        }
        1.0
    }

    /// Point atteint quand l'easing vaut `progress`. Hors de [0, 1] (dépassement d'une Bézier
    /// ou d'un ressort), le point continue en ligne droite dans l'axe du bout de la courbe.
    pub fn at_progress(&self, progress: f32) -> Vec2 {
        if (0.0..=1.0).contains(&progress) {
            return self.point(self.param_at(progress));
        }
        let total = self.arc_length();
        if progress < 0.0 {
            let dir = direction(&[
                sub(self.p0, self.p1),
                sub(self.p0, self.p2),
                sub(self.p0, self.p3),
            ]);
            mix(self.p0, add(self.p0, dir), -progress * total)
        } else {
            let dir = direction(&[
                sub(self.p3, self.p2),
                sub(self.p3, self.p1),
                sub(self.p3, self.p0),
            ]);
            mix(self.p3, add(self.p3, dir), (progress - 1.0) * total)
        }
    }

    /// Coupe la courbe à la part `progress` de sa longueur (De Casteljau) : les deux moitiés,
    /// bout à bout, refont le même chemin. Renvoie (gauche, droite).
    pub fn split(&self, progress: f32) -> (Segment, Segment) {
        let u = self.param_at(progress);
        let a = mix(self.p0, self.p1, u);
        let b = mix(self.p1, self.p2, u);
        let c = mix(self.p2, self.p3, u);
        let ab = mix(a, b, u);
        let bc = mix(b, c, u);
        let m = mix(ab, bc, u);
        (
            Segment {
                p0: self.p0,
                p1: a,
                p2: ab,
                p3: m,
            },
            Segment {
                p0: m,
                p1: bc,
                p2: c,
                p3: self.p3,
            },
        )
    }
}

/// Le premier vecteur non nul de la liste, de longueur 1 (zéro si tous sont nuls).
fn direction(candidates: &[Vec2]) -> Vec2 {
    for v in candidates {
        let len = length(*v);
        if len > 1e-6 {
            return Vec2 {
                x: v.x / len,
                y: v.y / len,
            };
        }
    }
    Vec2::ZERO
}

/// Position entre deux keyframes quand l'easing vaut `progress` : la courbe s'il y a des
/// tangentes, sinon la ligne droite (identique à avant la 0.6).
pub fn interpolate(
    a: Vec2,
    a_tangents: Option<Tangents>,
    b: Vec2,
    b_tangents: Option<Tangents>,
    progress: f32,
) -> Vec2 {
    match Segment::new(a, a_tangents, b, b_tangents) {
        Some(segment) => segment.at_progress(progress),
        None => mix(a, b, progress),
    }
}

/// Longueur du chemin d'une keyframe à la suivante (graphe de vitesse : px/s le long du chemin).
pub fn path_length(
    a: Vec2,
    a_tangents: Option<Tangents>,
    b: Vec2,
    b_tangents: Option<Tangents>,
) -> f32 {
    match Segment::new(a, a_tangents, b, b_tangents) {
        Some(segment) => segment.arc_length(),
        None => length(sub(b, a)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(x: f32, y: f32) -> Vec2 {
        Vec2 { x, y }
    }

    /// Le segment de référence, le même dans `spatial.test.ts` : de (0, 0) à (100, 100), sortie
    /// vers la droite, entrée par le haut.
    fn reference() -> (Vec2, Option<Tangents>, Vec2, Option<Tangents>) {
        let out = Tangents {
            in_handle: Vec2::ZERO,
            out_handle: v(60.0, 0.0),
        };
        let into = Tangents {
            in_handle: v(0.0, -60.0),
            out_handle: Vec2::ZERO,
        };
        (v(0.0, 0.0), Some(out), v(100.0, 100.0), Some(into))
    }

    fn close(a: Vec2, b: Vec2) -> bool {
        (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01
    }

    #[test]
    fn without_tangents_the_path_is_the_straight_line_of_before() {
        let (a, b) = (v(10.0, -20.0), v(110.0, 40.0));
        for p in [-0.2, 0.0, 0.3, 1.0, 1.4] {
            let expected = v(10.0 + 100.0 * p, -20.0 + 60.0 * p);
            assert!(close(interpolate(a, None, b, None, p), expected));
        }
        let zero = Some(Tangents::default());
        assert!(close(interpolate(a, zero, b, zero, 0.3), v(40.0, -2.0)));
    }

    #[test]
    fn curved_path_values_match_the_typescript_overlay() {
        let (a, at, b, bt) = reference();
        assert!((path_length(a, at, b, bt) - 159.2026).abs() < 0.01);
        let expected = [
            (0.0, v(0.0, 0.0)),
            (0.25, v(39.0766, 6.4932)),
            (0.5, v(72.5, 27.5)),
            (0.8, v(95.9199, 68.5159)),
            (1.0, v(100.0, 100.0)),
            (-0.1, v(-15.9203, 0.0)),
            (1.2, v(100.0, 131.8405)),
        ];
        for (progress, point) in expected {
            assert!(
                close(interpolate(a, at, b, bt, progress), point),
                "{progress}"
            );
        }
    }

    #[test]
    fn equal_easing_steps_cover_equal_distances_along_the_curve() {
        let (a, at, b, bt) = reference();
        let points: Vec<Vec2> = (0..=10)
            .map(|i| interpolate(a, at, b, bt, i as f32 / 10.0))
            .collect();
        let steps: Vec<f32> = points.windows(2).map(|w| length(sub(w[1], w[0]))).collect();
        let mean = steps.iter().sum::<f32>() / steps.len() as f32;
        assert!(
            steps.iter().all(|s| (s - mean).abs() < mean * 0.02),
            "{steps:?}"
        );
    }

    #[test]
    fn splitting_a_curve_keeps_the_same_path_on_both_halves() {
        let (a, at, b, bt) = reference();
        let whole = Segment::new(a, at, b, bt).expect("tangentes");
        let (left, right) = whole.split(0.4);
        for p in [0.1, 0.25, 0.4] {
            assert!(
                close(left.at_progress(p / 0.4), whole.at_progress(p)),
                "{p}"
            );
        }
        for p in [0.4, 0.7, 0.95] {
            assert!(
                close(right.at_progress((p - 0.4) / 0.6), whole.at_progress(p)),
                "{p}"
            );
        }
    }

    #[test]
    fn non_finite_handles_from_a_received_project_count_as_straight() {
        let bad = Some(Tangents {
            in_handle: v(f32::NAN, 0.0),
            out_handle: v(f32::INFINITY, 1.0),
        });
        let p = interpolate(v(0.0, 0.0), bad, v(10.0, 0.0), bad, 0.5);
        assert!(p.x.is_finite() && p.y.is_finite());
    }
}
