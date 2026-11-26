//! Évaluation des propriétés animées (keyframes + easing).
//!
//! Utilisé par `core` pour couper un clip sans changer son animation, et par le rendu (M2)
//! pour connaître la valeur d'une propriété à un instant donné.

use crate::model::{Animatable, Easing, Keyframe, Vec2};
use crate::time::Flicks;

/// Une valeur qu'on sait interpoler linéairement entre `a` et `b` (t dans [0, 1]).
// Un « trait » est une interface : on l'implémente pour f32 et pour Vec2, et le code
// d'interpolation fonctionne pour les deux.
pub trait Lerp: Copy {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(a: Vec2, b: Vec2, t: f32) -> Vec2 {
        Vec2 {
            x: f32::lerp(a.x, b.x, t),
            y: f32::lerp(a.y, b.y, t),
        }
    }
}

impl<T: Lerp> Animatable<T> {
    /// Valeur à l'instant `time` (relatif au début du clip). Avant le premier keyframe :
    /// sa valeur ; après le dernier : la valeur du dernier.
    pub fn value_at(&self, time: Flicks) -> T {
        match self {
            Animatable::Static(value) => *value,
            Animatable::Keyframed(keys) => value_at(keys, time),
        }
    }

    /// Coupe l'animation en deux à `offset` : la partie gauche couvre [0, offset], la droite
    /// repart de 0. Des keyframes sont ajoutés au point de coupe pour que chaque moitié
    /// garde exactement la même valeur à cet instant.
    pub fn split_at(&self, offset: Flicks) -> (Animatable<T>, Animatable<T>) {
        let Animatable::Keyframed(keys) = self else {
            return (self.clone(), self.clone());
        };
        let at_cut = value_at(keys, offset);
        let easing_at_cut = keys
            .iter()
            .rev()
            .find(|k| k.time <= offset)
            .map_or(Easing::Linear, |k| k.easing);

        let mut left: Vec<Keyframe<T>> = keys.iter().filter(|k| k.time < offset).cloned().collect();
        left.push(Keyframe {
            time: offset,
            value: at_cut,
            easing: easing_at_cut,
        });

        let mut right = vec![Keyframe {
            time: Flicks::ZERO,
            value: at_cut,
            easing: easing_at_cut,
        }];
        right.extend(keys.iter().filter(|k| k.time > offset).map(|k| Keyframe {
            time: k.time - offset,
            ..k.clone()
        }));
        (Animatable::Keyframed(left), Animatable::Keyframed(right))
    }

    /// Même animation, chaque valeur passée dans `f` (changement de format, V1). `impl Fn(T) -> T`
    /// : une fonction qu'on peut appeler plusieurs fois, comme `(v) => …` en TS.
    pub fn mapped(&self, f: impl Fn(T) -> T) -> Animatable<T> {
        match self {
            Animatable::Static(value) => Animatable::Static(f(*value)),
            Animatable::Keyframed(keys) => Animatable::Keyframed(
                keys.iter()
                    .map(|k| Keyframe {
                        value: f(k.value),
                        ..k.clone()
                    })
                    .collect(),
            ),
        }
    }

    /// Décale tous les keyframes de `delta` (utile quand le début d'un clip est rogné).
    pub fn shifted(&self, delta: Flicks) -> Animatable<T> {
        match self {
            Animatable::Static(_) => self.clone(),
            Animatable::Keyframed(keys) => Animatable::Keyframed(
                keys.iter()
                    .map(|k| Keyframe {
                        time: k.time + delta,
                        ..k.clone()
                    })
                    .collect(),
            ),
        }
    }
}

fn value_at<T: Lerp>(keys: &[Keyframe<T>], time: Flicks) -> T {
    // `position` trouve l'index du premier keyframe strictement après `time`.
    let next = keys.iter().position(|k| k.time > time);
    match next {
        // Le modèle garantit au moins un keyframe (vérifié par les invariants) : une liste
        // vide serait un bug, on s'arrête net plutôt que d'inventer une valeur.
        None => keys
            .last()
            .map(|k| k.value)
            .expect("Keyframed sans keyframe"),
        Some(0) => keys[0].value,
        Some(i) => {
            let (a, b) = (&keys[i - 1], &keys[i]);
            let span = (b.time - a.time).0 as f64;
            let t = ((time - a.time).0 as f64 / span) as f32;
            T::lerp(a.value, b.value, ease(a.easing, t))
        }
    }
}

/// Applique une courbe d'easing à une progression linéaire `t` dans [0, 1].
pub fn ease(easing: Easing, t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    match easing {
        Easing::Linear => t,
        Easing::Hold => 0.0,
        // Mêmes courbes que les mots-clés CSS `ease-in`, `ease-out`, `ease-in-out`.
        Easing::EaseIn => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
        Easing::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
        Easing::EaseInOut => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        Easing::Bezier { x1, y1, x2, y2 } => cubic_bezier(x1, y1, x2, y2, t),
        Easing::Spring { bounce } => spring(bounce, t),
    }
}

/// Ressort amorti (V5), ramené au segment : part de 0, se pose EXACTEMENT sur 1 à t = 1.
///
/// Oscillateur harmonique amorti : `bounce` règle l'amortissement (0 = critique, aucun
/// dépassement ; 1 = très peu amorti). La pulsation est choisie pour que l'oscillation soit
/// presque éteinte en fin de segment ; le reste est effacé par une fenêtre qui ne touche
/// presque pas le début de la courbe. Le même calcul existe en TS (`project/easings.ts`,
/// mêmes valeurs testées des deux côtés).
pub fn spring(bounce: f32, t: f32) -> f32 {
    let t = f64::from(t.clamp(0.0, 1.0));
    let damping = 1.0 - 0.9 * f64::from(bounce.clamp(0.0, 1.0));
    // Pulsation : au moins 14 rad par segment, plus si l'amortissement est faible (5 / ζ),
    // pour que l'enveloppe `e^(−ζωt)` soit à moins de 1 % en fin de segment.
    let omega = (5.0 / damping).max(14.0);
    let deviation = if damping >= 1.0 {
        // Amortissement critique : pas d'oscillation.
        (-omega * t).exp() * (1.0 + omega * t)
    } else {
        let damped = omega * (1.0 - damping * damping).sqrt();
        (-damping * omega * t).exp()
            * ((damped * t).cos() + damping * omega / damped * (damped * t).sin())
    };
    // Fenêtre 1 − t⁴ : vaut 1 au début, 0 à la fin, d'où une arrivée exacte sur 1.
    let window = 1.0 - t.powi(4);
    (1.0 - deviation * window) as f32
}

/// La même courbe parcourue à l'envers dans le temps (inverser des keyframes, V5) : un
/// « démarre lentement » devient un « freine ». Maintien et ressort n'ont pas d'inverse exact
/// dans le modèle : ils sont gardés tels quels.
pub fn reversed(easing: Easing) -> Easing {
    match easing {
        Easing::EaseIn => Easing::EaseOut,
        Easing::EaseOut => Easing::EaseIn,
        Easing::Bezier { x1, y1, x2, y2 } => Easing::Bezier {
            x1: 1.0 - x2,
            y1: 1.0 - y2,
            x2: 1.0 - x1,
            y2: 1.0 - y1,
        },
        other => other,
    }
}

/// Décrit pourquoi un easing est invalide (`None` s'il est valide).
pub fn easing_problem(easing: Easing) -> Option<&'static str> {
    match easing {
        Easing::Bezier { x1, y1, x2, y2 } => {
            if ![x1, y1, x2, y2].iter().all(|v| v.is_finite()) {
                Some("bezier control points must be finite numbers")
            } else if !(0.0..=1.0).contains(&x1) || !(0.0..=1.0).contains(&x2) {
                Some("bezier x1 and x2 must be between 0 and 1")
            } else {
                None
            }
        }
        Easing::Spring { bounce } if !(0.0..=1.0).contains(&bounce) => {
            Some("spring bounce must be between 0 and 1")
        }
        _ => None,
    }
}

/// Courbe de Bézier cubique de (0,0) à (1,1), comme `cubic-bezier()` en CSS : on cherche le
/// paramètre `s` tel que x(s) = t (par dichotomie, x est croissante), puis on renvoie y(s).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    let curve = |p1: f32, p2: f32, s: f32| {
        let inv = 1.0 - s;
        3.0 * inv * inv * s * p1 + 3.0 * inv * s * s * p2 + s * s * s
    };
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..30 {
        let mid = (low + high) / 2.0;
        if curve(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    curve(y1, y2, (low + high) / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seconds: i64, value: f32) -> Keyframe<f32> {
        Keyframe {
            time: Flicks::from_seconds(seconds),
            value,
            easing: Easing::Linear,
        }
    }

    fn zoom() -> Animatable<f32> {
        Animatable::Keyframed(vec![key(0, 1.0), key(4, 1.1)])
    }

    #[test]
    fn linear_interpolation_is_halfway_at_half_time() {
        let v = zoom().value_at(Flicks::from_seconds(2));
        assert!((v - 1.05).abs() < 1e-6);
    }

    #[test]
    fn value_is_clamped_outside_the_keyframes() {
        assert_eq!(zoom().value_at(Flicks::from_seconds(-1)), 1.0);
        assert_eq!(zoom().value_at(Flicks::from_seconds(10)), 1.1);
    }

    #[test]
    fn hold_keeps_the_value_until_the_next_keyframe() {
        let anim = Animatable::Keyframed(vec![
            Keyframe {
                easing: Easing::Hold,
                ..key(0, 0.0)
            },
            key(2, 1.0),
        ]);
        assert_eq!(anim.value_at(Flicks::from_seconds(1)), 0.0);
        assert_eq!(anim.value_at(Flicks::from_seconds(2)), 1.0);
    }

    #[test]
    fn easing_curves_start_at_0_and_end_at_1() {
        for easing in [
            Easing::Linear,
            Easing::EaseIn,
            Easing::EaseOut,
            Easing::EaseInOut,
        ] {
            assert!(ease(easing, 0.0).abs() < 1e-3, "{easing:?}");
            assert!((ease(easing, 1.0) - 1.0).abs() < 1e-3, "{easing:?}");
        }
    }

    #[test]
    fn a_spring_starts_at_0_and_lands_exactly_on_1() {
        for bounce in [0.0, 0.2, 0.5, 0.8, 1.0] {
            assert!(spring(bounce, 0.0).abs() < 1e-6, "{bounce}");
            assert!((spring(bounce, 1.0) - 1.0).abs() < 1e-6, "{bounce}");
        }
    }

    #[test]
    fn a_spring_overshoots_only_when_it_bounces() {
        let peak = |bounce: f32| {
            (0..=100)
                .map(|i| spring(bounce, i as f32 / 100.0))
                .fold(0.0, f32::max)
        };
        assert!(peak(0.0) <= 1.0 + 1e-4);
        assert!(peak(0.5) > 1.05);
        assert!(peak(0.8) > peak(0.5));
    }

    #[test]
    fn spring_values_match_the_typescript_preview() {
        // Mêmes valeurs dans `ui/src/project/easings.test.ts` : preview et export identiques.
        for (bounce, t, expected) in [(0.0, 0.25, 0.8646), (0.5, 0.25, 1.1211), (0.8, 0.5, 1.0337)]
        {
            assert!(
                (spring(bounce, t) - expected).abs() < 1e-3,
                "{bounce} {t} {}",
                spring(bounce, t)
            );
        }
    }

    #[test]
    fn reversing_an_ease_in_gives_an_ease_out() {
        assert_eq!(reversed(Easing::EaseIn), Easing::EaseOut);
        let back_out = Easing::Bezier {
            x1: 0.34,
            y1: 1.56,
            x2: 0.64,
            y2: 1.0,
        };
        for i in 0..=10 {
            let t = i as f32 / 10.0;
            let mirrored = 1.0 - ease(reversed(back_out), 1.0 - t);
            assert!((mirrored - ease(back_out, t)).abs() < 1e-3);
        }
    }

    #[test]
    fn overshooting_beziers_are_valid_but_x_must_stay_in_0_1() {
        assert_eq!(
            easing_problem(Easing::Bezier {
                x1: 0.34,
                y1: 1.56,
                x2: 0.64,
                y2: 1.0
            }),
            None
        );
        assert!(
            easing_problem(Easing::Bezier {
                x1: 1.2,
                y1: 0.0,
                x2: 0.5,
                y2: 1.0
            })
            .is_some()
        );
        assert!(easing_problem(Easing::Spring { bounce: 1.5 }).is_some());
    }

    #[test]
    fn ease_in_starts_slower_than_linear() {
        assert!(ease(Easing::EaseIn, 0.25) < 0.25);
        assert!(ease(Easing::EaseOut, 0.25) > 0.25);
    }

    #[test]
    fn splitting_preserves_the_value_on_both_sides_of_the_cut() {
        let (left, right) = zoom().split_at(Flicks::from_seconds(1));
        let original = zoom();
        assert_eq!(
            left.value_at(Flicks::from_seconds(1)),
            original.value_at(Flicks::from_seconds(1))
        );
        assert_eq!(
            right.value_at(Flicks::ZERO),
            original.value_at(Flicks::from_seconds(1))
        );
        assert_eq!(
            right.value_at(Flicks::from_seconds(3)),
            original.value_at(Flicks::from_seconds(4))
        );
    }

    #[test]
    fn splitting_a_static_value_keeps_it_static() {
        let (left, right) = Animatable::Static(0.5_f32).split_at(Flicks::from_seconds(1));
        assert_eq!(left, Animatable::Static(0.5));
        assert_eq!(right, Animatable::Static(0.5));
    }
}
