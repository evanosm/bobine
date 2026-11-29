//! Vitesse d'un clip : constante (V4), courbe de vitesse et arrêt sur image (E1), lecture
//! inverse (E1).
//!
//! Le temps reste en `Flicks` partout dans le modèle. Le calcul « combien de média a été lu
//! après `t` de timeline » multiplie le temps par la vitesse, lue comme une fraction exacte
//! (au millionième), en entiers ; son résultat est arrondi au flick : c'est un calcul dérivé,
//! jamais stocké. Une courbe de vitesse suit la même règle : son intégrale est une somme de
//! trapèzes en entiers (voir `Piece`), la même pour le lecteur, l'export et la durée du clip.
//!
//! Vocabulaire :
//! - `local` : temps de timeline relatif au début du clip (comme les keyframes) ;
//! - `offset` : média lu depuis le début du clip, dans le sens de lecture ;
//! - `span` : média couvert par tout le clip = `offset(duration)`.
//!
//! Lecture inverse : `source_in` est alors la FIN de la matière (l'image montrée au début du
//! clip), et le clip recule dans son média. Ainsi un rognage de la fin ne touche jamais
//! `source_in`, dans les deux sens.

use crate::animation::ease;
use crate::model::{Clip, Easing, Keyframe};
use crate::time::{FLICKS_PER_SECOND, Flicks, div_round};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Slowest and fastest speed: 10 % to 1000 %.
pub const MIN_RATE: f32 = 0.1;
pub const MAX_RATE: f32 = 10.0;

/// Most keyframes in a speed curve.
pub const MAX_CURVE_KEYFRAMES: usize = 64;

/// Playback speed of a media clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Speed {
    /// Constant speed: 1.0 = normal, 2.0 = twice as fast, 0.5 = slow motion (0.1 to 10).
    /// The sound keeps its pitch.
    Constant { rate: f32 },
    /// Speed curve (speed ramp): the speed is animated by keyframes like any property (times
    /// relative to the clip start, values from 0.1 to 10, same easings). 2 to 64 keyframes,
    /// sorted by time. Before the first keyframe the speed is the first value, after the last
    /// one the last value. The clip duration is the time it takes to read its media along the
    /// curve. Frames are repeated in slow parts.
    Curve {
        keyframes: Vec<Keyframe<f32>>,
        /// Pinned keyframes (0.6.5): times of keyframes whose frame stays at that instant when
        /// another frame is pinned (`PinSpeedFrame`). Each one is the time of a keyframe.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        pins: Vec<Flicks>,
    },
    /// Freeze frame: the frame at `source_in` for the whole clip, without sound.
    Freeze,
}

impl Default for Speed {
    fn default() -> Self {
        Speed::Constant { rate: 1.0 }
    }
}

/// What the sound of a clip does while its speed is not normal (ramp, slow motion).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum SpeedSound {
    /// The sound follows the speed and keeps its pitch.
    #[default]
    Follow,
    /// The sound is cut wherever the speed is not 100 % (speed-ramp edits: the music is on
    /// another track).
    Mute,
}

impl SpeedSound {
    pub fn is_follow(&self) -> bool {
        *self == SpeedSound::Follow
    }
}

/// How the frames of a media clip are shown while its speed is not 100 % (0.6.5, like the
/// "retime process" of an editing app). Media clips only, app only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum RetimeMode {
    /// Each source frame is repeated as long as it is due.
    #[default]
    Repeat,
    /// Frame blending: the current source frame is mixed with the next one, weighted by the
    /// position of the instant between them.
    Blend,
}

impl RetimeMode {
    pub fn is_repeat(&self) -> bool {
        *self == RetimeMode::Repeat
    }
}

/// Speed curve presets, shapes over the clip from its start to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum SpeedPreset {
    /// Slow, then faster and faster (40 % to 250 %). Sound cut.
    RampUp,
    /// Fast, then slower and slower (250 % to 40 %). Sound cut.
    RampDown,
    /// Fast, very slow in the middle, fast again (300 %, 30 %, 300 %). Sound cut.
    Impact,
    /// Normal, slow motion in the middle (30 %), normal again. Sound follows.
    SlowMiddle,
}

impl SpeedPreset {
    pub const ALL: [SpeedPreset; 4] = [
        SpeedPreset::RampUp,
        SpeedPreset::RampDown,
        SpeedPreset::Impact,
        SpeedPreset::SlowMiddle,
    ];

    /// Points de la forme : (position dans le clip en millièmes, vitesse). Même liste en TS
    /// (`ui/src/project/speedCurves.ts`) pour les vignettes.
    pub fn shape(self) -> &'static [(i64, f32)] {
        match self {
            SpeedPreset::RampUp => &[(0, 0.4), (1000, 2.5)],
            SpeedPreset::RampDown => &[(0, 2.5), (1000, 0.4)],
            SpeedPreset::Impact => &[(0, 3.0), (400, 0.3), (600, 0.3), (1000, 3.0)],
            SpeedPreset::SlowMiddle => &[(0, 1.0), (350, 0.3), (650, 0.3), (1000, 1.0)],
        }
    }

    /// Le son par défaut du préréglage (décision du 2026-11-27) : coupé pour les rampes des
    /// edits rapides (la musique est ailleurs), suivi pour le ralenti.
    pub fn sound(self) -> SpeedSound {
        match self {
            SpeedPreset::SlowMiddle => SpeedSound::Follow,
            _ => SpeedSound::Mute,
        }
    }

    /// La courbe du préréglage pour un clip qui lit `span` de média : ses keyframes sont posés
    /// aux positions de la forme sur la durée qu'elle donnera (pas sur les images : la dernière
    /// tombe ainsi sur la fin exacte, la durée du clip va ensuite sur l'image la plus proche).
    pub fn curve(self, span: Flicks) -> Speed {
        let shape = self.shape();
        let keys_over = |length: i128| -> Vec<Keyframe<f32>> {
            let mut keys: Vec<Keyframe<f32>> = Vec::new();
            for &(permille, rate) in shape {
                let time = Flicks((length * i128::from(permille) / 1000) as i64);
                // Deux points sur la même image (clip très court) : on garde le premier.
                if keys.last().is_none_or(|k| k.time < time) {
                    keys.push(Keyframe {
                        tangents: None,
                        time,
                        value: rate,
                        easing: Easing::EaseInOut,
                    });
                }
            }
            keys
        };
        // La matière lue est proportionnelle à la longueur de la forme : un essai sur `span`
        // donne la vitesse moyenne, donc la longueur qui lit exactement `span`.
        let span_i = i128::from(span.0.max(1));
        let trial = Speed::Curve {
            pins: Vec::new(),
            keyframes: keys_over(span_i),
        };
        let read = i128::from(trial.offset(span).0.max(1));
        let keyframes = keys_over(span_i * span_i / read);
        if keyframes.len() < 2 {
            // Clip d'une image : la vitesse moyenne, constante.
            let mean = read as f64 / span_i as f64;
            return Speed::Constant {
                rate: (mean as f32).clamp(MIN_RATE, MAX_RATE),
            };
        }
        Speed::Curve {
            keyframes,
            pins: Vec::new(),
        }
    }
}

/// La vitesse se lit au millionième près : `rate / RATE_DENOMINATOR`, une fraction exacte.
/// Elle est stockée en `f32`, où 0,33 vaut 0,330000013 : diviser par ce nombre donnait une
/// durée un peu trop courte, que l'alignement sur l'image faisait tomber à l'image d'avant
/// (0.5-C). La fraction 330 000 / 1 000 000 garde ce que l'utilisateur a tapé.
const RATE_DENOMINATOR: i128 = 1_000_000;

/// Un temps « sans limite » (matière d'un arrêt sur image) : 18 jours, loin de tout
/// dépassement quand on l'ajoute à une position.
const FAR: Flicks = Flicks(1 << 50);

/// Pas d'intégration d'un segment de courbe adouci (easing autre que linéaire ou maintien).
/// Entre deux pas, la vitesse va en ligne droite : 64 pas par segment suffisent pour que la
/// matière lue s'écarte de moins d'un millième de seconde de la courbe exacte.
const SUBSTEPS: i128 = 64;

/// Plus grand écart entre la première et la dernière keyframe d'une courbe : 48 h.
const MAX_CURVE_TIME: i64 = 48 * 3600 * FLICKS_PER_SECOND;

/// Une vitesse en numérateur sur `RATE_DENOMINATOR`. Au moins 1 : un projet reçu avec une
/// vitesse nulle ou négative ne fait jamais diviser par zéro.
fn rate_numerator(rate: f32) -> i128 {
    ((f64::from(rate) * RATE_DENOMINATOR as f64).round() as i128).max(1)
}

/// Division entière arrondie vers le haut (`denominator` > 0).
fn div_ceil(numerator: i128, denominator: i128) -> i128 {
    -((-numerator).div_euclid(denominator))
}

/// Morceau de courbe où la vitesse va en ligne droite de `from` à `to` (numérateurs) entre
/// `start` et `end` (flicks locaux). Une courbe est une suite de morceaux contigus.
struct Piece {
    start: i128,
    end: i128,
    from: i128,
    to: i128,
}

impl Piece {
    /// Double de l'aire sous le morceau entre son début et `start + dt` (0 ≤ dt ≤ durée), en
    /// flicks × numérateur. Le double évite les demis : aire d'un trapèze = h × (a + b) / 2.
    fn area2(&self, dt: i128) -> i128 {
        let h = self.end - self.start;
        if dt >= h {
            return (self.from + self.to) * h;
        }
        // Vitesse en `dt` : from + (to − from) × dt / h ; aire × 2 = dt × (from + vitesse).
        (2 * self.from * dt * h + (self.to - self.from) * dt * dt).div_euclid(h)
    }
}

/// Une courbe de vitesse prête au calcul : vitesses extrêmes et morceaux entre la première
/// et la dernière keyframe.
struct Curve {
    first_time: i128,
    first_rate: i128,
    last_time: i128,
    last_rate: i128,
    pieces: Vec<Piece>,
}

impl Curve {
    fn new(keys: &[Keyframe<f32>]) -> Curve {
        let clamped = |v: f32| rate_numerator(v.clamp(MIN_RATE, MAX_RATE));
        let mut pieces = Vec::new();
        for pair in keys.windows(2) {
            let (a, b) = (&pair[0], &pair[1]);
            let (ta, tb) = (i128::from(a.time.0), i128::from(b.time.0));
            match a.easing {
                Easing::Hold => pieces.push(Piece {
                    start: ta,
                    end: tb,
                    from: clamped(a.value),
                    to: clamped(a.value),
                }),
                Easing::Linear => pieces.push(Piece {
                    start: ta,
                    end: tb,
                    from: clamped(a.value),
                    to: clamped(b.value),
                }),
                easing => {
                    let value = |k: i128| {
                        let progress = ease(easing, k as f32 / SUBSTEPS as f32);
                        clamped(a.value + (b.value - a.value) * progress)
                    };
                    for k in 0..SUBSTEPS {
                        let start = ta + (tb - ta) * k / SUBSTEPS;
                        let end = ta + (tb - ta) * (k + 1) / SUBSTEPS;
                        if end > start {
                            pieces.push(Piece {
                                start,
                                end,
                                from: value(k),
                                to: value(k + 1),
                            });
                        }
                    }
                }
            }
        }
        let (first, last) = (&keys[0], &keys[keys.len() - 1]);
        Curve {
            first_time: i128::from(first.time.0),
            first_rate: clamped(first.value),
            last_time: i128::from(last.time.0),
            last_rate: clamped(last.value),
            pieces,
        }
    }

    /// Double de l'aire sous la courbe de la première keyframe jusqu'à `t` (négative avant).
    fn area2(&self, t: i128) -> i128 {
        if t <= self.first_time {
            return 2 * (t - self.first_time) * self.first_rate;
        }
        let mut total = 0;
        for piece in &self.pieces {
            if t < piece.end {
                return total + piece.area2(t - piece.start);
            }
            total += piece.area2(piece.end - piece.start);
        }
        total + 2 * (t - self.last_time) * self.last_rate
    }

    /// Le plus petit instant `t` où `area2(t) ≥ goal` (la courbe est strictement croissante :
    /// toute vitesse vaut au moins 0,1).
    fn time_for(&self, goal: i128) -> i128 {
        if goal <= 0 {
            return self.first_time + div_ceil(goal, 2 * self.first_rate);
        }
        let mut total = 0;
        for piece in &self.pieces {
            let whole = piece.area2(piece.end - piece.start);
            if total + whole >= goal {
                // Dans ce morceau : recherche par dichotomie (l'aire croît avec `dt`).
                let (mut low, mut high) = (0, piece.end - piece.start);
                while low < high {
                    let mid = (low + high) / 2;
                    if total + piece.area2(mid) >= goal {
                        high = mid;
                    } else {
                        low = mid + 1;
                    }
                }
                return piece.start + low;
            }
            total += whole;
        }
        self.last_time + div_ceil(goal - total, 2 * self.last_rate)
    }
}

impl Speed {
    /// Numérateur d'une vitesse constante sur `RATE_DENOMINATOR` (1 000 000 = normale).
    fn numerator(&self) -> i128 {
        match self {
            Speed::Constant { rate } => rate_numerator(*rate),
            _ => RATE_DENOMINATOR,
        }
    }

    /// La vitesse constante, 1.0 = normale (au millionième près, comme les calculs de temps).
    /// Pour une courbe : la vitesse au début du clip ; 0 pour un arrêt sur image.
    pub fn rate(&self) -> f64 {
        self.rate_at(Flicks::ZERO)
    }

    /// La vitesse à l'instant `local` du clip (bornée à 0,1 .. 10), 0 pour un arrêt sur image.
    /// Pour l'affichage et le son : jamais pour calculer un temps (`offset` le fait).
    pub fn rate_at(&self, local: Flicks) -> f64 {
        match self {
            Speed::Constant { .. } => self.numerator() as f64 / RATE_DENOMINATOR as f64,
            Speed::Curve { keyframes, .. } => {
                let value = crate::model::Animatable::Keyframed(keyframes.clone()).value_at(local);
                f64::from(value.clamp(MIN_RATE, MAX_RATE))
            }
            Speed::Freeze => 0.0,
        }
    }

    /// Vitesse normale (1.0 constante) : le cas de presque tous les clips.
    pub fn is_normal(&self) -> bool {
        matches!(self, Speed::Constant { .. }) && self.numerator() == RATE_DENOMINATOR
    }

    /// Média lu entre le début du clip et `local` (négatif avant le début), arrondi au flick.
    /// Calcul en entiers (`i128` : aucun dépassement même sur des heures de média).
    pub fn offset(&self, local: Flicks) -> Flicks {
        match self {
            Speed::Constant { .. } => {
                Flicks(div_round(local.0 as i128 * self.numerator(), RATE_DENOMINATOR) as i64)
            }
            Speed::Curve { keyframes, .. } => {
                let curve = Curve::new(keyframes);
                let area = curve.area2(i128::from(local.0)) - curve.area2(0);
                Flicks(div_round(area, 2 * RATE_DENOMINATOR) as i64)
            }
            Speed::Freeze => Flicks::ZERO,
        }
    }

    /// Inverse de `offset` : l'instant local où `offset` de média a été lu (pour une courbe, le
    /// premier instant où il l'est). Arrêt sur image : 0 pour la matière montrée, « loin »
    /// après (aucune autre image n'est jamais montrée).
    pub fn local_for_offset(&self, offset: Flicks) -> Flicks {
        match self {
            Speed::Constant { .. } => {
                Flicks(div_round(offset.0 as i128 * RATE_DENOMINATOR, self.numerator()) as i64)
            }
            Speed::Curve { keyframes, .. } => {
                let curve = Curve::new(keyframes);
                let goal = curve.area2(0) + 2 * RATE_DENOMINATOR * i128::from(offset.0);
                Flicks(curve.time_for(goal) as i64)
            }
            Speed::Freeze if offset > Flicks::ZERO => FAR,
            Speed::Freeze => Flicks::ZERO,
        }
    }

    /// Comme `local_for_offset`, arrondi vers le bas : le temps qu'il faut pour lire au plus
    /// `offset` de média (matière disponible pour une transition).
    pub fn local_for_offset_floor(&self, offset: Flicks) -> Flicks {
        match self {
            Speed::Constant { .. } => {
                Flicks((offset.0 as i128 * RATE_DENOMINATOR).div_euclid(self.numerator()) as i64)
            }
            Speed::Curve { keyframes, .. } => {
                let curve = Curve::new(keyframes);
                let goal = curve.area2(0) + 2 * RATE_DENOMINATOR * i128::from(offset.0);
                Flicks((curve.time_for(goal + 1) - 1) as i64)
            }
            Speed::Freeze => FAR,
        }
    }

    /// Décale les keyframes et les épingles d'une courbe (le début du clip a été rogné).
    pub fn shifted(&self, delta: Flicks) -> Speed {
        match self {
            Speed::Curve { keyframes, pins } => Speed::Curve {
                keyframes: keyframes
                    .iter()
                    .map(|k| Keyframe {
                        time: k.time + delta,
                        ..k.clone()
                    })
                    .collect(),
                pins: pins.iter().map(|&p| p + delta).collect(),
            },
            other => other.clone(),
        }
    }

    /// Les épingles d'une courbe (aucune pour une vitesse constante).
    pub fn pins(&self) -> &[Flicks] {
        match self {
            Speed::Curve { pins, .. } => pins,
            _ => &[],
        }
    }

    /// La même vitesse étirée d'une durée `from` à `to` (0.6.5, « étirer » un clip) : temps des
    /// keyframes × to/from, vitesses × from/to. Même matière lue, même forme de rampe.
    pub fn stretched(&self, from: Flicks, to: Flicks) -> Speed {
        let (from_i, to_i) = (i128::from(from.0.max(1)), i128::from(to.0.max(1)));
        let time = |t: Flicks| Flicks(div_round(i128::from(t.0) * to_i, from_i) as i64);
        let moved = match self {
            Speed::Curve { keyframes, pins } => Speed::Curve {
                keyframes: keyframes
                    .iter()
                    .map(|k| Keyframe {
                        time: time(k.time),
                        ..k.clone()
                    })
                    .collect(),
                pins: pins.iter().map(|&p| time(p)).collect(),
            },
            other => other.clone(),
        };
        moved.rates_scaled(from_i as f64 / to_i as f64)
    }

    /// Toutes les vitesses multipliées par `factor` (les temps ne bougent pas).
    pub fn rates_scaled(&self, factor: f64) -> Speed {
        let rate = |r: f32| (f64::from(r) * factor) as f32;
        match self {
            Speed::Constant { rate: r } => Speed::Constant { rate: rate(*r) },
            Speed::Curve { keyframes, pins } => Speed::Curve {
                keyframes: keyframes
                    .iter()
                    .map(|k| Keyframe {
                        value: rate(k.value),
                        ..k.clone()
                    })
                    .collect(),
                pins: pins.clone(),
            },
            Speed::Freeze => Speed::Freeze,
        }
    }

    /// Épingle (0.6.5) : la courbe qui montre à `at` (instant du clip) l'image lue à `offset`
    /// depuis le début du clip. Rien ne bouge avant l'épingle précédente, ni après la suivante
    /// (à défaut : la fin du clip, `duration`, garde son image). Les vitesses entre l'épingle
    /// précédente et `at` sont multipliées par un même facteur, celles entre `at` et la
    /// suivante par un autre. `moving` : l'épingle déplacée (son point part avec elle).
    pub fn pinned(
        &self,
        duration: Flicks,
        offset: Flicks,
        at: Flicks,
        moving: Option<Flicks>,
    ) -> Result<Speed, String> {
        let flat = |rate: f32, time: Flicks| Keyframe {
            tangents: None,
            time,
            value: rate,
            easing: Easing::EaseInOut,
        };
        let (mut keys, mut pins) = match self {
            Speed::Constant { rate } => (
                vec![flat(*rate, Flicks::ZERO), flat(*rate, duration)],
                Vec::new(),
            ),
            Speed::Curve { keyframes, pins } => (keyframes.clone(), pins.clone()),
            Speed::Freeze => return Err("a freeze frame has no speed to pin".into()),
        };
        if at <= Flicks::ZERO || at >= duration {
            return Err("a pin must be inside the clip".into());
        }
        if let Some(old) = moving {
            pins.retain(|&p| p != old);
        }
        pins.retain(|&p| p != at);
        let previous = pins.iter().copied().filter(|&p| p < at).max();
        let next = pins.iter().copied().filter(|&p| p > at).min();
        let end = next.unwrap_or(duration);
        if let Some(old) = moving {
            if previous.is_some_and(|p| old <= p) || old >= end {
                return Err("a pin cannot pass another pin".into());
            }
            // Le point de l'ancienne épingle part avec elle : la rampe se refait autour de `at`.
            if old != at && keys.len() > 2 {
                keys.retain(|k| k.time != old);
            }
        }
        // Les images à garder se lisent sur la courbe d'ORIGINE (avant tout changement).
        let low = previous.map_or(Flicks::ZERO, |p| self.offset(p));
        let end_offset = self.offset(end);
        if offset <= low || offset >= end_offset {
            return Err("the pinned frame must stay between its neighbours".into());
        }
        // Vitesse à l'épingle : entre la vitesse moyenne qu'il faut avant et celle d'après.
        let start = previous.unwrap_or(Flicks::ZERO);
        let mean = |media: Flicks, time: Flicks| media.0 as f64 / time.0.max(1) as f64;
        let before = mean(offset - low, at - start);
        let after = mean(end_offset - offset, end - at);
        let pin_rate = ((before * after).sqrt() as f32).clamp(MIN_RATE, MAX_RATE);
        insert_key(&mut keys, at);
        if let Some(key) = keys.iter_mut().find(|k| k.time == at) {
            key.value = pin_rate;
        }
        // De chaque côté, au moins un point libre (au milieu s'il n'y en a pas).
        let in_left = |t: Flicks| t < at && previous.is_none_or(|p| t > p);
        let in_right = |t: Flicks| t > at && next.is_none_or(|q| t < q);
        if !keys.iter().any(|k| in_left(k.time)) {
            insert_key(&mut keys, Flicks((start.0 + at.0) / 2));
        }
        if !keys.iter().any(|k| in_right(k.time)) {
            insert_key(&mut keys, Flicks((at.0 + end.0) / 2));
        }
        let left: Vec<usize> = (0..keys.len()).filter(|&i| in_left(keys[i].time)).collect();
        let right: Vec<usize> = (0..keys.len())
            .filter(|&i| in_right(keys[i].time))
            .collect();
        // Une épingle montre au moins son image (jamais celle d'avant) ; la fin du clip ne lit
        // jamais plus de matière qu'avant (elle ne sort pas du média).
        let keys = scaled_to(keys, &left, at, offset, true)?;
        let keys = scaled_to(keys, &right, end, end_offset, next.is_some())?;
        pins.push(at);
        pins.sort();
        let speed = Speed::Curve {
            keyframes: keys,
            pins,
        };
        speed.validate()?;
        Ok(speed)
    }

    /// Coupe une courbe à `local` sans en changer la forme : chaque moitié garde les keyframes
    /// qui la touchent (le segment coupé est gardé entier des deux côtés, même s'il dépasse),
    /// la droite repart de 0. Une moitié qui n'a plus qu'une keyframe devient constante.
    pub fn split_at(&self, local: Flicks) -> (Speed, Speed) {
        let Speed::Curve { keyframes, pins } = self else {
            return (self.clone(), self.clone());
        };
        let left_pins = pins.iter().copied().filter(|&p| p < local).collect();
        let right_pins = pins
            .iter()
            .filter(|&&p| p >= local)
            .map(|&p| p - local)
            .collect();
        let after = keyframes.iter().position(|k| k.time >= local);
        let left_end = after.map_or(keyframes.len(), |i| i + 1);
        let left = keyframes[..left_end].to_vec();
        let before = keyframes.iter().rposition(|k| k.time <= local).unwrap_or(0);
        let right = keyframes[before..]
            .iter()
            .map(|k| Keyframe {
                time: k.time - local,
                ..k.clone()
            })
            .collect();
        (
            Speed::curve_or_constant(left, left_pins),
            Speed::curve_or_constant(right, right_pins),
        )
    }

    /// Une courbe, ou la vitesse constante de son unique keyframe.
    fn curve_or_constant(keyframes: Vec<Keyframe<f32>>, pins: Vec<Flicks>) -> Speed {
        match keyframes.as_slice() {
            [only] => Speed::Constant { rate: only.value },
            _ => Speed::Curve { keyframes, pins },
        }
    }

    /// Vérifie les bornes (10 % à 1 000 %) et, pour une courbe, ses keyframes.
    pub fn validate(&self) -> Result<(), String> {
        let rate_ok = |r: f32| r.is_finite() && (MIN_RATE - 1e-4..=MAX_RATE + 1e-4).contains(&r);
        match self {
            Speed::Constant { rate } if rate_ok(*rate) => Ok(()),
            Speed::Constant { .. } => Err("speed must be between 0.1 and 10".into()),
            Speed::Freeze => Ok(()),
            Speed::Curve { keyframes, pins } => {
                if !pins.windows(2).all(|w| w[0] < w[1])
                    || !pins.iter().all(|p| keyframes.iter().any(|k| k.time == *p))
                {
                    return Err("speed pins must be sorted times of keyframes".into());
                }
                if !(2..=MAX_CURVE_KEYFRAMES).contains(&keyframes.len()) {
                    return Err("a speed curve needs 2 to 64 keyframes".into());
                }
                if !keyframes.iter().all(|k| rate_ok(k.value)) {
                    return Err("curve speeds must be between 0.1 and 10".into());
                }
                if !keyframes.windows(2).all(|w| w[0].time < w[1].time) {
                    return Err("speed keyframes must be sorted by time, one per instant".into());
                }
                let (first, last) = (keyframes[0].time, keyframes[keyframes.len() - 1].time);
                if first.0.abs() > MAX_CURVE_TIME || last.0.abs() > MAX_CURVE_TIME {
                    return Err("speed keyframes must stay within 48 hours".into());
                }
                if let Some(problem) = keyframes
                    .iter()
                    .find_map(|k| crate::animation::easing_problem(k.easing))
                {
                    return Err(problem.into());
                }
                Ok(())
            }
        }
    }
}

impl Clip {
    /// Média couvert par le clip, selon sa vitesse (0 pour un arrêt sur image).
    pub fn source_span(&self) -> Flicks {
        self.props.speed.offset(self.duration)
    }

    /// Début et fin (exclue) de la matière lue, dans le sens du média.
    pub fn material_range(&self) -> (Flicks, Flicks) {
        let span = self.source_span();
        if self.props.reversed {
            (self.source_in - span, self.source_in)
        } else {
            (self.source_in, self.source_in + span)
        }
    }

    /// Instant du média montré à `local` (relatif au début du clip). Prolongé au-delà des
    /// bords (transitions) à la vitesse du bord. Clip inversé : on part de la fin de sa matière
    /// (un flick avant, pour rester dedans) et on recule.
    pub fn source_time_at(&self, local: Flicks) -> Flicks {
        let offset = self.props.speed.offset(local);
        if self.props.reversed {
            (self.source_in - Flicks(1) - offset).max(Flicks::ZERO)
        } else {
            self.source_in + offset
        }
    }

    /// Inverse de `source_time_at` : l'instant local où l'instant `source` du média est
    /// montré (pour horodater les frames décodées en temps de timeline).
    pub fn local_at_source(&self, source: Flicks) -> Flicks {
        let offset = if self.props.reversed {
            self.source_in - Flicks(1) - source
        } else {
            source - self.source_in
        };
        self.props.speed.local_for_offset(offset)
    }

    /// Vrai si la vitesse ou le sens changent la lecture (sinon, lecture 1:1 classique).
    pub fn is_retimed(&self) -> bool {
        self.props.reversed || !self.props.speed.is_normal()
    }

    /// Mélange d'images (0.6.5) : réglé sur `Blend`, vitesse autre que 100 % et ni arrêt sur
    /// image ni lecture inverse (le mélange prend l'image suivante dans le sens du média ; à
    /// l'envers, ce serait la précédente, que ni le lecteur ni l'export ne gardent).
    pub fn blends_frames(&self) -> bool {
        self.props.retime == RetimeMode::Blend
            && !self.props.reversed
            && !self.props.speed.is_normal()
            && !matches!(self.props.speed, Speed::Freeze)
    }

    /// Média lisible depuis le début du clip, dans son sens de lecture, dans un média de durée
    /// `media`.
    pub fn room_ahead(&self, media: Flicks) -> Flicks {
        if self.props.reversed {
            self.source_in
        } else {
            media - self.source_in
        }
    }

    /// Matière du média hors du clip : (avant son début, après sa fin), dans son sens de
    /// lecture. Jamais négative.
    fn spare_material(&self, media: Flicks) -> (Flicks, Flicks) {
        let (start, end) = self.material_range();
        let (head, tail) = if self.props.reversed {
            (media - end, start)
        } else {
            (start, media - end)
        };
        (head.max(Flicks::ZERO), tail.max(Flicks::ZERO))
    }

    /// Temps de timeline (arrondi vers le bas) qu'il faut pour lire `media` AVANT le début du
    /// clip, à la vitesse de son bord.
    fn time_before_start(&self, media: Flicks) -> Flicks {
        let speed = &self.props.speed;
        let time = match speed {
            Speed::Curve { .. } => Flicks::ZERO - speed.local_for_offset(Flicks::ZERO - media),
            _ => speed.local_for_offset_floor(media),
        };
        time.max(Flicks::ZERO)
    }

    /// Temps de timeline (arrondi vers le bas) qu'il faut pour lire `media` APRÈS la fin du
    /// clip, à la vitesse de son bord.
    fn time_after_end(&self, media: Flicks) -> Flicks {
        let speed = &self.props.speed;
        let time = match speed {
            Speed::Curve { .. } => {
                speed.local_for_offset_floor(self.source_span() + media) - self.duration
            }
            _ => speed.local_for_offset_floor(media),
        };
        time.max(Flicks::ZERO)
    }

    /// Matière disponible en temps de timeline (avant le début, après la fin) dans un média de
    /// durée `media`. Arrêt sur image : sans limite.
    pub fn spare_time(&self, media: Flicks) -> (Flicks, Flicks) {
        if self.props.speed == Speed::Freeze {
            return (FAR, FAR);
        }
        let (head, tail) = self.spare_material(media);
        (self.time_before_start(head), self.time_after_end(tail))
    }

    /// Gain du son selon la vitesse (`SpeedSound::Mute`) : 0 là où la vitesse n'est pas 100 %
    /// (ou si le clip est inversé), 1 ailleurs, avec une rampe de 10 ms (pas de clic).
    pub fn speed_sound_gain(&self, local: Flicks) -> f32 {
        if self.props.speed_sound == SpeedSound::Follow || !self.is_retimed() {
            return 1.0;
        }
        if self.props.reversed {
            return 0.0;
        }
        // Cinq mesures sur 10 ms autour de l'instant : la part où la vitesse est normale.
        let step = FLICKS_PER_SECOND / 400;
        let normal = (-2..=2)
            .filter(|k| {
                let rate = self.props.speed.rate_at(local + Flicks(k * step));
                (rate - 1.0).abs() < 0.01
            })
            .count();
        normal as f32 / 5.0
    }
}

/// Matière disponible pour un rognage, en temps de timeline : (recul possible du début,
/// allongement possible de la fin) avant de sortir d'un média de durée `media`. Selon la
/// vitesse et le sens du clip ; jamais négatif.
pub(crate) fn trim_room(clip: &Clip, media: Flicks) -> (Flicks, Flicks) {
    clip.spare_time(media)
}

/// `source_in` après un rognage du début de `delta` (temps de timeline, < 0 = rallonge) : le
/// clip avance dans son média selon sa vitesse (recule pour un clip inversé). À appeler AVANT
/// de décaler les keyframes de la courbe.
pub(crate) fn source_in_after_head_trim(clip: &Clip, delta: Flicks) -> Flicks {
    let offset = clip.props.speed.offset(delta);
    if clip.props.reversed {
        clip.source_in - offset
    } else {
        clip.source_in + offset
    }
}

/// Ajoute un point à `time` sur la courbe telle qu'elle est (valeur interpolée, easing du
/// segment coupé), sauf s'il y en a déjà un.
fn insert_key(keys: &mut Vec<Keyframe<f32>>, time: Flicks) {
    if keys.iter().any(|k| k.time == time) {
        return;
    }
    let value = crate::model::Animatable::Keyframed(keys.clone()).value_at(time);
    let at = keys
        .iter()
        .position(|k| k.time > time)
        .unwrap_or(keys.len());
    let easing = at
        .checked_sub(1)
        .map_or(Easing::EaseInOut, |before| keys[before].easing);
    keys.insert(
        at,
        Keyframe {
            tangents: None,
            time,
            value,
            easing,
        },
    );
}

/// Multiplie les vitesses des points `indices` par le facteur qui fait lire `goal` de média
/// à l'instant `time` : le plus petit qui l'atteint (`at_least`) ou le plus grand qui ne le
/// dépasse pas. La matière lue croît avec le facteur : recherche par dichotomie.
fn scaled_to(
    keys: Vec<Keyframe<f32>>,
    indices: &[usize],
    time: Flicks,
    goal: Flicks,
    at_least: bool,
) -> Result<Vec<Keyframe<f32>>, String> {
    let with = |factor: f64| -> Vec<Keyframe<f32>> {
        let mut out = keys.clone();
        for &i in indices {
            let value = (f64::from(keys[i].value) * factor) as f32;
            out[i].value = value.clamp(MIN_RATE, MAX_RATE);
        }
        out
    };
    let read = |factor: f64| {
        Speed::Curve {
            keyframes: with(factor),
            pins: Vec::new(),
        }
        .offset(time)
    };
    let values = indices
        .iter()
        .map(|&i| f64::from(keys[i].value.max(MIN_RATE)));
    let slowest = values.clone().fold(f64::INFINITY, f64::min);
    let fastest = values.fold(0.0, f64::max);
    let (mut low, mut high) = (f64::from(MIN_RATE) / slowest, f64::from(MAX_RATE) / fastest);
    if read(high) < goal {
        return Err("the pin would need a speed above 1000 %".into());
    }
    if read(low) > goal {
        return Err("the pin would need a speed below 10 %".into());
    }
    for _ in 0..64 {
        let mid = (low + high) / 2.0;
        let enough = if at_least {
            read(mid) >= goal
        } else {
            read(mid) > goal
        };
        if enough {
            high = mid;
        } else {
            low = mid;
        }
    }
    Ok(with(if at_least { high } else { low }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(s: f64) -> Flicks {
        Flicks((s * crate::time::FLICKS_PER_SECOND as f64).round() as i64)
    }

    fn key(time: f64, value: f32, easing: Easing) -> Keyframe<f32> {
        Keyframe {
            tangents: None,
            time: seconds(time),
            value,
            easing,
        }
    }

    #[test]
    fn normal_speed_maps_time_one_to_one_without_rounding() {
        let speed = Speed::default();
        assert_eq!(speed.offset(Flicks(12_345)), Flicks(12_345));
        assert_eq!(speed.local_for_offset(Flicks(-7)), Flicks(-7));
    }

    #[test]
    fn double_speed_reads_twice_as_much_media() {
        let speed = Speed::Constant { rate: 2.0 };
        assert_eq!(speed.offset(seconds(1.0)), seconds(2.0));
        assert_eq!(speed.local_for_offset(seconds(2.0)), seconds(1.0));
    }

    #[test]
    fn a_rate_typed_as_0_33_is_read_as_exactly_33_hundredths() {
        // En f32, 0.33 vaut 0.330000013 : 33 s de média en donnaient un peu moins de 100.
        let speed = Speed::Constant { rate: 0.33 };
        assert_eq!(speed.local_for_offset(seconds(33.0)), seconds(100.0));
        assert_eq!(speed.offset(seconds(100.0)), seconds(33.0));
    }

    #[test]
    fn a_zero_or_negative_rate_from_a_received_project_never_divides_by_zero() {
        for rate in [0.0, -2.0] {
            let speed = Speed::Constant { rate };
            assert!(speed.local_for_offset(seconds(1.0)).0 > 0);
        }
    }

    #[test]
    fn a_linear_curve_reads_exactly_the_area_under_it() {
        // 1× → 3× sur 2 s : moyenne 2×, donc exactement 4 s de média, puis 3× constant.
        let speed = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![key(0.0, 1.0, Easing::Linear), key(2.0, 3.0, Easing::Linear)],
        };
        assert_eq!(speed.offset(seconds(2.0)), seconds(4.0));
        assert_eq!(speed.offset(seconds(3.0)), seconds(7.0));
        assert_eq!(speed.local_for_offset(seconds(4.0)), seconds(2.0));
        // Avant la première keyframe : sa vitesse.
        assert_eq!(speed.offset(seconds(-1.0)), seconds(-1.0));
    }

    #[test]
    fn a_held_curve_is_a_staircase_of_constant_speeds() {
        let speed = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![key(0.0, 0.5, Easing::Hold), key(2.0, 2.0, Easing::Hold)],
        };
        assert_eq!(speed.offset(seconds(2.0)), seconds(1.0));
        assert_eq!(speed.offset(seconds(3.0)), seconds(3.0));
    }

    #[test]
    fn an_eased_curve_is_symmetric_and_its_inverse_comes_back() {
        // 1× → 3× en douceur sur 2 s : la courbe est symétrique, la moyenne reste 2×.
        let speed = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![
                key(0.0, 1.0, Easing::EaseInOut),
                key(2.0, 3.0, Easing::Linear),
            ],
        };
        let read = speed.offset(seconds(2.0));
        assert!((read - seconds(4.0)).0.abs() < seconds(0.001).0, "{read:?}");
        for t in [0.3, 1.0, 1.7, 2.5] {
            let local = seconds(t);
            let back = speed.local_for_offset(speed.offset(local));
            assert!((back - local).0.abs() <= 1, "{t}");
        }
    }

    #[test]
    fn the_floor_inverse_never_reads_more_than_asked() {
        let speed = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![
                key(0.0, 0.3, Easing::EaseOut),
                key(1.0, 2.7, Easing::Linear),
            ],
        };
        for media in [seconds(0.1), seconds(0.77), seconds(3.0)] {
            let t = speed.local_for_offset_floor(media);
            assert!(speed.offset(t) <= media);
            assert!(speed.offset(t + Flicks(2)) >= media);
        }
    }

    #[test]
    fn splitting_a_curve_keeps_the_media_read_on_each_side() {
        let speed = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![
                key(0.0, 0.5, Easing::EaseInOut),
                key(4.0, 2.5, Easing::Linear),
            ],
        };
        let cut = seconds(1.5);
        let (left, right) = speed.split_at(cut);
        let whole = speed.offset(seconds(4.0));
        let parts = left.offset(cut) + right.offset(seconds(2.5));
        assert!((whole - parts).0.abs() <= 1);
    }

    #[test]
    fn every_preset_keeps_the_media_it_was_given() {
        let fps = crate::time::Rational::new_unchecked(30, 1);
        for preset in SpeedPreset::ALL {
            let span = seconds(5.0);
            let curve = preset.curve(span);
            assert!(curve.validate().is_ok(), "{preset:?}");
            let duration = curve.local_for_offset(span);
            // La dernière keyframe tombe à moins d'une image de la fin.
            let Speed::Curve { keyframes, .. } = &curve else {
                panic!("{preset:?}");
            };
            let last = keyframes.last().map(|k| k.time).unwrap_or_default();
            assert!(
                (last - duration).0.abs() <= Flicks::from_frame(1, fps).0,
                "{preset:?} {} {}",
                last.as_seconds_f64(),
                duration.as_seconds_f64()
            );
        }
    }

    #[test]
    fn a_freeze_frame_shows_one_frame_whatever_the_time() {
        let speed = Speed::Freeze;
        assert_eq!(speed.offset(seconds(3.0)), Flicks::ZERO);
        assert_eq!(speed.local_for_offset(Flicks::ZERO), Flicks::ZERO);
        assert!(speed.local_for_offset(Flicks(1)) > seconds(3600.0));
    }

    #[test]
    fn hostile_curves_are_refused() {
        let zero = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![key(0.0, 0.0, Easing::Linear), key(1.0, 1.0, Easing::Linear)],
        };
        assert!(zero.validate().is_err());
        let unsorted = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![key(1.0, 1.0, Easing::Linear), key(0.0, 1.0, Easing::Linear)],
        };
        assert!(unsorted.validate().is_err());
        let single = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![key(0.0, 1.0, Easing::Linear)],
        };
        assert!(single.validate().is_err());
        let nan = Speed::Curve {
            pins: Vec::new(),
            keyframes: vec![
                key(0.0, f32::NAN, Easing::Linear),
                key(1.0, 1.0, Easing::Linear),
            ],
        };
        assert!(nan.validate().is_err());
        let too_many = Speed::Curve {
            pins: Vec::new(),
            keyframes: (0..65)
                .map(|i| key(f64::from(i), 1.0, Easing::Linear))
                .collect(),
        };
        assert!(too_many.validate().is_err());
    }
}
