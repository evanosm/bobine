//! Représentation du temps. Jamais de flottants pour le temps (voir knowledge/02).
//!
//! Unité interne : le **flick**, 1/705 600 000 de seconde. Ce nombre est divisible
//! exactement par toutes les cadences courantes (24, 25, 30, 50, 60, et leurs
//! variantes NTSC x/1.001) et par 44 100 et 48 000 Hz. Une frame ou un sample
//! tombe donc toujours sur un nombre entier de flicks.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::ops::{Add, Neg, Sub};

/// Nombre de flicks dans une seconde.
pub const FLICKS_PER_SECOND: i64 = 705_600_000;

/// A point in time or a duration, in flicks (1 flick = 1/705,600,000 second).
/// Example: 1 second = 705600000, one frame at 25 fps = 28224000.
// `#[derive(...)]` génère automatiquement du code pour ces traits :
// copie, comparaison, sérialisation JSON, schéma JSON (pour l'IA) et type TS (specta).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    Default,
    Serialize,
    Deserialize,
    JsonSchema,
    Type,
)]
// `transparent` : sérialisé comme un simple nombre, pas comme `{ "0": 123 }`.
#[serde(transparent)]
pub struct Flicks(pub i64);

impl Flicks {
    pub const ZERO: Flicks = Flicks(0);

    pub const fn from_seconds(seconds: i64) -> Flicks {
        Flicks(seconds * FLICKS_PER_SECOND)
    }

    /// Convertit un timestamp exprimé dans une base de temps rationnelle
    /// (typiquement le `time_base` d'un flux FFmpeg) en flicks, arrondi au plus proche.
    pub fn from_time_base(ticks: i64, base: Rational) -> Flicks {
        // i128 pour éviter tout dépassement sur les grands timestamps.
        let numerator = ticks as i128 * base.num as i128 * FLICKS_PER_SECOND as i128;
        Flicks(div_round(numerator, base.den as i128) as i64)
    }

    /// Inverse de `from_time_base` : nombre de « ticks » d'une base de temps (arrondi vers
    /// le bas), pour demander un seek à FFmpeg dans l'unité d'un flux.
    pub fn to_time_base(self, base: Rational) -> i64 {
        // ticks = secondes / (num/den) = flicks × den / (num × FLICKS_PER_SECOND)
        let numerator = self.0 as i128 * base.den as i128;
        let denominator = base.num.max(1) as i128 * FLICKS_PER_SECOND as i128;
        numerator.div_euclid(denominator) as i64
    }

    /// Début de la frame numéro `frame` à la cadence `fps`.
    pub fn from_frame(frame: i64, fps: Rational) -> Flicks {
        // Une frame dure den/num secondes.
        Flicks::from_time_base(frame, fps.inverse())
    }

    /// Numéro de la frame qui contient cet instant (arrondi vers le bas).
    pub fn to_frame_floor(self, fps: Rational) -> i64 {
        let numerator = self.0 as i128 * fps.num as i128;
        let denominator = FLICKS_PER_SECOND as i128 * fps.den as i128;
        numerator.div_euclid(denominator) as i64
    }

    /// Numéro de la frame la plus proche de cet instant.
    pub fn to_frame_nearest(self, fps: Rational) -> i64 {
        let numerator = self.0 as i128 * fps.num as i128;
        let denominator = FLICKS_PER_SECOND as i128 * fps.den as i128;
        div_round(numerator, denominator) as i64
    }

    /// Instant du sample numéro `sample` à la fréquence `sample_rate` (Hz).
    pub fn from_samples(sample: i64, sample_rate: u32) -> Flicks {
        Flicks::from_time_base(sample, Rational::new_unchecked(1, sample_rate))
    }

    /// Pour l'affichage et les logs uniquement. Ne jamais refaire de calcul avec le résultat.
    pub fn as_seconds_f64(self) -> f64 {
        self.0 as f64 / FLICKS_PER_SECOND as f64
    }
}

impl Add for Flicks {
    type Output = Flicks;
    fn add(self, rhs: Flicks) -> Flicks {
        Flicks(self.0 + rhs.0)
    }
}

impl Sub for Flicks {
    type Output = Flicks;
    fn sub(self, rhs: Flicks) -> Flicks {
        Flicks(self.0 - rhs.0)
    }
}

impl Neg for Flicks {
    type Output = Flicks;
    fn neg(self) -> Flicks {
        Flicks(-self.0)
    }
}

/// A rational number, used for frame rates and time bases.
/// Example: 29.97 fps is `{ "num": 30000, "den": 1001 }`, 25 fps is `{ "num": 25, "den": 1 }`.
// `Deserialize` est écrit à la main plus bas : un dénominateur nul est refusé dès la lecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, JsonSchema, Type)]
pub struct Rational {
    pub num: u32,
    pub den: u32,
}

/// Lecture JSON d'un `Rational` : `{ "den": 0 }` (fichier piégé, IA) ferait diviser par zéro
/// plus loin, donc paniquer l'app. On le refuse avec une erreur de lecture normale.
impl<'de> Deserialize<'de> for Rational {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Même forme que `Rational`, lue telle quelle, puis vérifiée.
        #[derive(Deserialize)]
        struct Raw {
            num: u32,
            den: u32,
        }
        let raw = Raw::deserialize(deserializer)?;
        if raw.den == 0 {
            return Err(serde::de::Error::custom("rational with a zero denominator"));
        }
        Ok(Rational {
            num: raw.num,
            den: raw.den,
        })
    }
}

impl Rational {
    /// Renvoie `None` si le dénominateur ou le numérateur est nul
    /// (une cadence ou une base de temps nulle n'a pas de sens).
    pub fn new(num: u32, den: u32) -> Option<Rational> {
        if num == 0 || den == 0 {
            return None;
        }
        Some(Rational { num, den })
    }

    /// À réserver aux constantes connues valides.
    pub const fn new_unchecked(num: u32, den: u32) -> Rational {
        Rational { num, den }
    }

    pub const fn inverse(self) -> Rational {
        Rational {
            num: self.den,
            den: self.num,
        }
    }

    /// Pour l'affichage uniquement.
    pub fn as_f64(self) -> f64 {
        self.num as f64 / self.den as f64
    }
}

/// Division entière arrondie au plus proche (les demis s'éloignent de zéro,
/// comme `f64::round`). `denominator` doit être strictement positif.
pub(crate) fn div_round(numerator: i128, denominator: i128) -> i128 {
    debug_assert!(denominator > 0);
    let half = denominator / 2;
    if numerator >= 0 {
        (numerator + half) / denominator
    } else {
        -((-numerator + half) / denominator)
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn half_a_second_is_45000_ticks_of_a_90khz_stream() {
        let half = Flicks(Flicks::from_seconds(1).0 / 2);
        assert_eq!(
            half.to_time_base(Rational::new_unchecked(1, 90_000)),
            45_000
        );
        assert_eq!(
            Flicks::from_time_base(45_000, Rational::new_unchecked(1, 90_000)),
            half
        );
    }

    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_rational_with_a_zero_denominator_is_refused_when_read() {
        assert!(serde_json::from_str::<Rational>(r#"{"num":30,"den":0}"#).is_err());
        assert_eq!(
            serde_json::from_str::<Rational>(r#"{"num":30000,"den":1001}"#).ok(),
            Some(Rational::new_unchecked(30000, 1001))
        );
    }

    const COMMON_FPS: [(u32, u32); 9] = [
        (24000, 1001),
        (24, 1),
        (25, 1),
        (30000, 1001),
        (30, 1),
        (50, 1),
        (60000, 1001),
        (60, 1),
        (120, 1),
    ];

    #[test]
    fn one_second_is_705_600_000_flicks() {
        assert_eq!(Flicks::from_seconds(1), Flicks(705_600_000));
    }

    #[test]
    fn every_common_frame_rate_has_an_exact_frame_duration() {
        for (num, den) in COMMON_FPS {
            let total = FLICKS_PER_SECOND as i128 * den as i128;
            assert_eq!(total % num as i128, 0, "{num}/{den} ne tombe pas juste");
        }
    }

    #[test]
    fn common_sample_rates_are_exact() {
        for rate in [44_100, 48_000, 96_000] {
            assert_eq!(FLICKS_PER_SECOND % rate, 0);
            assert_eq!(
                Flicks::from_samples(rate, rate as u32),
                Flicks::from_seconds(1)
            );
        }
    }

    #[test]
    fn ntsc_frame_30_lasts_exactly_1001_thirtieths_of_a_second() {
        let fps = Rational::new(30000, 1001).unwrap();
        assert_eq!(
            Flicks::from_frame(30, fps),
            Flicks(705_600_000 * 1001 / 1000)
        );
    }

    #[test]
    fn ffmpeg_time_base_converts_to_flicks() {
        // time_base 1/90000 (MPEG-TS) : 90 000 ticks = 1 s.
        let tb = Rational::new(1, 90_000).unwrap();
        assert_eq!(Flicks::from_time_base(90_000, tb), Flicks::from_seconds(1));
        assert_eq!(
            Flicks::from_time_base(-90_000, tb),
            Flicks::from_seconds(-1)
        );
    }

    #[test]
    fn frame_floor_and_nearest_differ_in_the_middle_of_a_frame() {
        let fps = Rational::new(25, 1).unwrap();
        let frame = Flicks::from_frame(1, fps).0; // 28 224 000
        let t = Flicks(frame * 10 + frame * 3 / 4); // 3/4 de la frame 10
        assert_eq!(t.to_frame_floor(fps), 10);
        assert_eq!(t.to_frame_nearest(fps), 11);
    }

    #[test]
    fn negative_times_floor_towards_minus_infinity() {
        let fps = Rational::new(25, 1).unwrap();
        assert_eq!(Flicks(-1).to_frame_floor(fps), -1);
    }

    #[test]
    fn zero_rationals_are_rejected() {
        assert_eq!(Rational::new(0, 1), None);
        assert_eq!(Rational::new(1, 0), None);
    }

    #[test]
    fn flicks_serialize_as_a_plain_number() {
        assert_eq!(serde_json::to_string(&Flicks(42)).unwrap(), "42");
    }

    proptest! {
        #[test]
        fn frame_to_flicks_round_trips(frame in -1_000_000i64..10_000_000, idx in 0usize..COMMON_FPS.len()) {
            let (num, den) = COMMON_FPS[idx];
            let fps = Rational::new(num, den).unwrap();
            let t = Flicks::from_frame(frame, fps);
            prop_assert_eq!(t.to_frame_floor(fps), frame);
            prop_assert_eq!(t.to_frame_nearest(fps), frame);
        }

        #[test]
        fn div_round_matches_float_rounding(n in -1_000_000i128..1_000_000, d in 1i128..10_000) {
            let expected = (n as f64 / d as f64).round() as i128;
            prop_assert_eq!(div_round(n, d), expected);
        }
    }
}
