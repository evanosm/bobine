//! Évaluation des propriétés animées (keyframes + easing).
//!
//! Utilisé par `core` pour couper un clip sans changer son animation, et par le rendu (M2)
//! pour connaître la valeur d'une propriété à un instant donné.

use crate::model::{Animatable, Easing, Keyframe, Tangents, Vec2};
use crate::spatial;
use crate::time::Flicks;

/// Une valeur qu'on sait interpoler linéairement entre `a` et `b` (t dans [0, 1]).
// Un « trait » est une interface : on l'implémente pour f32 et pour Vec2, et le code
// d'interpolation fonctionne pour les deux.
pub trait Lerp: Clone {
    fn lerp(a: &Self, b: &Self, t: f32) -> Self;

    /// Valeur entre deux keyframes quand l'easing vaut `progress`. Par défaut la ligne droite ;
    /// une position suit ses tangentes spatiales (0.6, `spatial.rs`). Une méthode avec un corps
    /// dans un trait est une méthode par défaut : seul `Vec2` la remplace.
    fn between(a: &Keyframe<Self>, b: &Keyframe<Self>, progress: f32) -> Self {
        Self::lerp(&a.value, &b.value, progress)
    }

    /// Tangentes du segment coupé à `progress` (couper un clip) : sortie de `a`, tangentes du
    /// point de coupe, entrée de `b`. `None` : pas de tangentes, rien à couper.
    fn split_tangents(
        _a: &Keyframe<Self>,
        _b: &Keyframe<Self>,
        _progress: f32,
    ) -> Option<(Vec2, Tangents, Vec2)> {
        None
    }

    /// Tangentes d'une keyframe après `mapped` (changement de format, parent, groupe) : une
    /// poignée suit la transformation de son point. Par défaut gardées telles quelles.
    fn mapped_tangents(key: &Keyframe<Self>, _f: &dyn Fn(Self) -> Self) -> Option<Tangents> {
        key.tangents
    }
}

impl Lerp for f32 {
    fn lerp(a: &f32, b: &f32, t: f32) -> f32 {
        a + (b - a) * t
    }
}

impl Lerp for Vec2 {
    fn lerp(a: &Vec2, b: &Vec2, t: f32) -> Vec2 {
        Vec2 {
            x: f32::lerp(&a.x, &b.x, t),
            y: f32::lerp(&a.y, &b.y, t),
        }
    }

    fn between(a: &Keyframe<Vec2>, b: &Keyframe<Vec2>, progress: f32) -> Vec2 {
        spatial::interpolate(a.value, a.tangents, b.value, b.tangents, progress)
    }

    fn split_tangents(
        a: &Keyframe<Vec2>,
        b: &Keyframe<Vec2>,
        progress: f32,
    ) -> Option<(Vec2, Tangents, Vec2)> {
        let segment = spatial::Segment::new(a.value, a.tangents, b.value, b.tangents)?;
        let (left, right) = segment.split(progress);
        let cut = Tangents {
            in_handle: Vec2 {
                x: left.p2.x - left.p3.x,
                y: left.p2.y - left.p3.y,
            },
            out_handle: Vec2 {
                x: right.p1.x - right.p0.x,
                y: right.p1.y - right.p0.y,
            },
        };
        let a_out = Vec2 {
            x: left.p1.x - left.p0.x,
            y: left.p1.y - left.p0.y,
        };
        let b_in = Vec2 {
            x: right.p2.x - right.p3.x,
            y: right.p2.y - right.p3.y,
        };
        Some((a_out, cut, b_in))
    }

    fn mapped_tangents(key: &Keyframe<Vec2>, f: &dyn Fn(Vec2) -> Vec2) -> Option<Tangents> {
        let t = key.tangents?;
        let origin = f(key.value);
        // La poignée suit la transformation du point qu'elle désigne.
        let moved = |h: Vec2| {
            let end = f(Vec2 {
                x: key.value.x + h.x,
                y: key.value.y + h.y,
            });
            Vec2 {
                x: end.x - origin.x,
                y: end.y - origin.y,
            }
        };
        Some(Tangents {
            in_handle: moved(t.in_handle),
            out_handle: moved(t.out_handle),
        })
    }
}

impl<T: Lerp> Animatable<T> {
    /// Valeur à l'instant `time` (relatif au début du clip). Avant le premier keyframe :
    /// sa valeur ; après le dernier : la valeur du dernier.
    pub fn value_at(&self, time: Flicks) -> T {
        match self {
            Animatable::Static(value) => value.clone(),
            Animatable::Keyframed(keys) => value_at(keys, time),
        }
    }

    /// Coupe l'animation en deux à `offset` : la partie gauche couvre [0, offset], la droite
    /// repart de 0. Des keyframes sont ajoutés au point de coupe pour que chaque moitié
    /// garde exactement la même valeur à cet instant. La courbe du segment coupé est partagée
    /// en deux courbes qui, bout à bout, refont la même (0.6-A : avant, chaque moitié rejouait
    /// la courbe entière et le mouvement changeait de forme à la coupe).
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
        // Le segment coupé : de `pair[0]` (avant la coupe) à `pair[1]` (après).
        let cut_segment = keys
            .windows(2)
            .find(|pair| pair[0].time < offset && offset < pair[1].time);
        let (left_easing, right_easing) = match cut_segment {
            Some(pair) => {
                let span = (pair[1].time - pair[0].time).0 as f64;
                let t = ((offset - pair[0].time).0 as f64 / span) as f32;
                split_easing(pair[0].easing, t)
            }
            None => (easing_at_cut, easing_at_cut),
        };
        // Tangentes spatiales (0.6) : le chemin coupé garde sa forme sur les deux moitiés ; une
        // coupe pile sur une keyframe garde les siennes.
        let split_path = cut_segment.and_then(|pair| {
            let span = (pair[1].time - pair[0].time).0 as f64;
            let t = ((offset - pair[0].time).0 as f64 / span) as f32;
            T::split_tangents(&pair[0], &pair[1], ease(pair[0].easing, t))
        });
        let tangents_at_cut = match split_path {
            Some((_, cut, _)) => Some(cut),
            None => keys
                .iter()
                .find(|k| k.time == offset)
                .and_then(|k| k.tangents),
        };

        let mut left: Vec<Keyframe<T>> = keys.iter().filter(|k| k.time < offset).cloned().collect();
        if cut_segment.is_some()
            && let Some(last) = left.last_mut()
        {
            last.easing = left_easing;
            if let Some((a_out, _, _)) = split_path {
                last.tangents = Some(Tangents {
                    in_handle: last.tangents.unwrap_or_default().in_handle,
                    out_handle: a_out,
                });
            }
        }
        left.push(Keyframe {
            time: offset,
            value: at_cut.clone(),
            easing: easing_at_cut,
            tangents: tangents_at_cut,
        });

        let mut right = vec![Keyframe {
            time: Flicks::ZERO,
            value: at_cut.clone(),
            easing: right_easing,
            tangents: tangents_at_cut,
        }];
        right.extend(keys.iter().filter(|k| k.time > offset).map(|k| Keyframe {
            time: k.time - offset,
            ..k.clone()
        }));
        if let Some((_, _, b_in)) = split_path
            && let Some(next) = right.get_mut(1)
        {
            next.tangents = Some(Tangents {
                in_handle: b_in,
                out_handle: next.tangents.unwrap_or_default().out_handle,
            });
        }
        (Animatable::Keyframed(left), Animatable::Keyframed(right))
    }

    /// Même animation, chaque valeur passée dans `f` (changement de format, V1). `impl Fn(T) -> T`
    /// : une fonction qu'on peut appeler plusieurs fois, comme `(v) => …` en TS. Les tangentes
    /// spatiales suivent la transformation (0.6).
    pub fn mapped(&self, f: impl Fn(T) -> T) -> Animatable<T> {
        match self {
            Animatable::Static(value) => Animatable::Static(f(value.clone())),
            Animatable::Keyframed(keys) => Animatable::Keyframed(
                keys.iter()
                    .map(|k| Keyframe {
                        value: f(k.value.clone()),
                        tangents: T::mapped_tangents(k, &f),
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
            .map(|k| k.value.clone())
            .expect("Keyframed sans keyframe"),
        Some(0) => keys[0].value.clone(),
        Some(i) => {
            let (a, b) = (&keys[i - 1], &keys[i]);
            let span = (b.time - a.time).0 as f64;
            let t = ((time - a.time).0 as f64 / span) as f32;
            T::between(a, b, ease(a.easing, t))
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

/// Points de contrôle `(x1, y1, x2, y2)` d'un easing de Bézier (les mots-clés CSS compris),
/// `None` pour le maintien et le ressort. Même table que `asBezier` (`project/easings.ts`).
pub fn as_bezier(easing: Easing) -> Option<(f32, f32, f32, f32)> {
    match easing {
        Easing::Linear => Some((0.0, 0.0, 1.0, 1.0)),
        Easing::EaseIn => Some((0.42, 0.0, 1.0, 1.0)),
        Easing::EaseOut => Some((0.0, 0.0, 0.58, 1.0)),
        Easing::EaseInOut => Some((0.42, 0.0, 0.58, 1.0)),
        Easing::Bezier { x1, y1, x2, y2 } => Some((x1, y1, x2, y2)),
        Easing::Hold | Easing::Spring { .. } => None,
    }
}

/// Pente de la courbe à la progression `t` : vitesse relative (1 = la vitesse d'un
/// mouvement linéaire sur le même segment). Différence centrée sur ±0,001, bornée au segment :
/// même calcul que `easeSlope` en TS (graphe de vitesse, valeurs de référence communes).
pub fn ease_slope(easing: Easing, t: f32) -> f32 {
    if easing == Easing::Hold {
        return 0.0;
    }
    const H: f32 = 1e-3;
    let a = (t - H).max(0.0);
    let b = (t + H).min(1.0);
    (ease(easing, b) - ease(easing, a)) / (b - a)
}

/// Influence et pente aux deux bouts d'une courbe de Bézier (poignées du graphe de vitesse,
/// façon After Effects). Influence : part du segment couverte par la poignée (0 à 1). Pente :
/// vitesse relative au départ (`out_slope`) et à l'arrivée (`in_slope`), 1 = linéaire.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Influence {
    pub out_influence: f32,
    pub out_slope: f32,
    pub in_influence: f32,
    pub in_slope: f32,
}

/// Les poignées d'influence d'un easing, `None` s'il n'est pas une Bézier (maintien, ressort).
/// Une poignée de longueur nulle prend la pente réelle de la courbe à ce bout.
pub fn influence_of(easing: Easing) -> Option<Influence> {
    let (x1, y1, x2, y2) = as_bezier(easing)?;
    let out_slope = if x1 > 1e-4 {
        y1 / x1
    } else {
        ease_slope(easing, 0.0)
    };
    let in_slope = if 1.0 - x2 > 1e-4 {
        (1.0 - y2) / (1.0 - x2)
    } else {
        ease_slope(easing, 1.0)
    };
    Some(Influence {
        out_influence: x1,
        out_slope,
        in_influence: 1.0 - x2,
        in_slope,
    })
}

/// La courbe de Bézier qui a ces poignées (inverse d'`influence_of`). Les influences sont
/// ramenées dans [0, 1] : la courbe obtenue est toujours valide.
pub fn bezier_from_influence(i: Influence) -> Easing {
    let out_influence = i.out_influence.clamp(0.0, 1.0);
    let in_influence = i.in_influence.clamp(0.0, 1.0);
    Easing::Bezier {
        x1: out_influence,
        y1: i.out_slope * out_influence,
        x2: 1.0 - in_influence,
        y2: 1.0 - i.in_slope * in_influence,
    }
}

/// Partage la courbe d'un segment à la progression `t` (0 < t < 1) en deux courbes qui, mises
/// bout à bout sur [0, t] et [t, 1], refont exactement la même (couper un clip sans changer son
/// mouvement). Bézier : découpe de De Casteljau, chaque moitié ramenée au carré unité. Linéaire
/// et maintien se partagent tels quels ; le ressort n'a pas de découpe exacte dans le modèle :
/// il est gardé des deux côtés (approché, comme avant la 0.6).
pub fn split_easing(easing: Easing, t: f32) -> (Easing, Easing) {
    if t <= 0.0 || t >= 1.0 {
        return (easing, easing);
    }
    match easing {
        Easing::Linear | Easing::Hold | Easing::Spring { .. } => return (easing, easing),
        _ => {}
    }
    let Some((x1, y1, x2, y2)) = as_bezier(easing) else {
        return (easing, easing);
    };
    let s = bezier_param_at(x1, x2, t);
    let lerp = |a: (f32, f32), b: (f32, f32)| (a.0 + (b.0 - a.0) * s, a.1 + (b.1 - a.1) * s);
    let (p0, p1, p2, p3) = ((0.0, 0.0), (x1, y1), (x2, y2), (1.0, 1.0));
    let (p01, p12, p23) = (lerp(p0, p1), lerp(p1, p2), lerp(p2, p3));
    let (p012, p123) = (lerp(p01, p12), lerp(p12, p23));
    let mid = lerp(p012, p123);
    // Ramène une moitié (de `from` à `to`) au carré unité. Une moitié dont la valeur ne change
    // pas (`to.1 == from.1`) n'a pas de forme à garder : linéaire.
    let normalize = |from: (f32, f32), c1: (f32, f32), c2: (f32, f32), to: (f32, f32)| {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        if dx.abs() < 1e-6 || dy.abs() < 1e-6 {
            return Easing::Linear;
        }
        Easing::Bezier {
            x1: ((c1.0 - from.0) / dx).clamp(0.0, 1.0),
            y1: (c1.1 - from.1) / dy,
            x2: ((c2.0 - from.0) / dx).clamp(0.0, 1.0),
            y2: (c2.1 - from.1) / dy,
        }
    };
    (normalize(p0, p01, p012, mid), normalize(mid, p123, p23, p3))
}

/// Le paramètre `s` de la Bézier où x(s) = t (x croissante : dichotomie, comme `cubic_bezier`).
fn bezier_param_at(x1: f32, x2: f32, t: f32) -> f32 {
    let (mut low, mut high) = (0.0_f32, 1.0_f32);
    for _ in 0..30 {
        let mid = (low + high) / 2.0;
        if bezier_axis(x1, x2, mid) < t {
            low = mid;
        } else {
            high = mid;
        }
    }
    (low + high) / 2.0
}

/// Une coordonnée de la Bézier (de 0 à 1, points de contrôle `p1` et `p2`) au paramètre `s`.
fn bezier_axis(p1: f32, p2: f32, s: f32) -> f32 {
    let inv = 1.0 - s;
    3.0 * inv * inv * s * p1 + 3.0 * inv * s * s * p2 + s * s * s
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

/// Problème d'une animation reçue : liste de keyframes vide, instants non triés (strictement
/// croissants), easing invalide. Partagé par les domaines de la 0.6 (formes, comportements).
pub(crate) fn keys_problem<T>(anim: &Animatable<T>) -> Option<&'static str> {
    match anim {
        Animatable::Static(_) => None,
        Animatable::Keyframed(keys) if keys.is_empty() => Some("empty keyframe list"),
        Animatable::Keyframed(keys) => {
            if keys.windows(2).any(|pair| pair[0].time >= pair[1].time) {
                return Some("keyframes must be sorted by time");
            }
            keys.iter().find_map(|k| easing_problem(k.easing))
        }
    }
}

/// Toutes les valeurs d'une animation (la valeur constante, ou celle de chaque keyframe).
pub(crate) fn anim_values<T>(anim: &Animatable<T>) -> Vec<&T> {
    match anim {
        Animatable::Static(value) => vec![value],
        Animatable::Keyframed(keys) => keys.iter().map(|k| &k.value).collect(),
    }
}

/// Courbe de Bézier cubique de (0,0) à (1,1), comme `cubic-bezier()` en CSS : on cherche le
/// paramètre `s` tel que x(s) = t (par dichotomie, x est croissante), puis on renvoie y(s).
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    bezier_axis(y1, y2, bezier_param_at(x1, x2, t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(seconds: i64, value: f32) -> Keyframe<f32> {
        Keyframe {
            tangents: None,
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
    fn cutting_an_eased_move_keeps_its_shape_on_both_halves() {
        // Défaut corrigé en 0.6-A : chaque moitié rejouait la courbe entière.
        for easing in [
            Easing::EaseInOut,
            Easing::EaseOut,
            Easing::Bezier {
                x1: 0.34,
                y1: 1.56,
                x2: 0.64,
                y2: 1.0,
            },
        ] {
            let anim = Animatable::Keyframed(vec![
                Keyframe {
                    easing,
                    ..key(0, 0.0)
                },
                key(4, 100.0),
            ]);
            let cut = Flicks::from_seconds(1);
            let (left, right) = anim.split_at(cut);
            for i in 0..=40 {
                let t = Flicks(Flicks::from_seconds(4).0 * i / 40);
                let expected = anim.value_at(t);
                let got = if t <= cut {
                    left.value_at(t)
                } else {
                    right.value_at(t - cut)
                };
                assert!(
                    (got - expected).abs() < 0.05,
                    "{easing:?} {i}: {got} {expected}"
                );
            }
        }
    }

    #[test]
    fn speed_slope_values_match_the_typescript_graph() {
        // Mêmes valeurs dans `ui/src/project/easings.test.ts` (graphe de vitesse).
        for (easing, t, expected) in [
            (Easing::Linear, 0.5, 1.0),
            (Easing::EaseInOut, 0.5, 1.7241),
            (Easing::EaseIn, 0.25, 0.6746),
            (Easing::Spring { bounce: 0.5 }, 0.5, -0.1349),
        ] {
            let slope = ease_slope(easing, t);
            assert!((slope - expected).abs() < 2e-3, "{easing:?} {t}: {slope}");
        }
        assert_eq!(ease_slope(Easing::Hold, 0.5), 0.0);
    }

    #[test]
    fn influence_handles_rebuild_the_same_curve() {
        let back_out = Easing::Bezier {
            x1: 0.34,
            y1: 1.56,
            x2: 0.64,
            y2: 1.0,
        };
        let i = influence_of(back_out).unwrap();
        assert!((i.out_influence - 0.34).abs() < 1e-6);
        assert!((i.out_slope - 1.56 / 0.34).abs() < 1e-4);
        assert!((i.in_influence - 0.36).abs() < 1e-6);
        assert!(i.in_slope.abs() < 1e-6);
        let Easing::Bezier { x1, y1, x2, y2 } = bezier_from_influence(i) else {
            panic!("une Bézier");
        };
        assert!((x1 - 0.34).abs() < 1e-5 && (y1 - 1.56).abs() < 1e-5);
        assert!((x2 - 0.64).abs() < 1e-5 && (y2 - 1.0).abs() < 1e-5);
        assert_eq!(influence_of(Easing::Hold), None);
    }

    #[test]
    fn an_influence_past_the_segment_still_gives_a_valid_curve() {
        let e = bezier_from_influence(Influence {
            out_influence: 1.4,
            out_slope: 2.0,
            in_influence: -0.2,
            in_slope: 0.0,
        });
        assert_eq!(easing_problem(e), None);
    }

    #[test]
    fn splitting_a_static_value_keeps_it_static() {
        let (left, right) = Animatable::Static(0.5_f32).split_at(Flicks::from_seconds(1));
        assert_eq!(left, Animatable::Static(0.5));
        assert_eq!(right, Animatable::Static(0.5));
    }
}
