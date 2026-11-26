//! Fondus d'entrée et de sortie d'un clip (V4), audio et vidéo.
//!
//! Un fondu est un multiplicateur appliqué PAR-DESSUS les keyframes : l'opacité (vidéo) ou le
//! gain (audio) évalués à l'instant t sont multipliés par la courbe du fondu.

use crate::model::{Clip, TrackKind};
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::f32::consts::FRAC_PI_2;

/// A fade at the start (`fade_in`) or end (`fade_out`) of a clip.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct Fade {
    /// Length of the fade, from the clip edge.
    pub duration: Flicks,
    pub curve: FadeCurve,
}

/// Shape of a fade. Audio default: `constant_power`; video default: `s_curve`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum FadeCurve {
    Linear,
    /// Audio: keeps the perceived loudness steady (-3 dB at mid-fade).
    ConstantPower,
    /// Slow at both ends.
    SCurve,
    /// Audio: linear in decibels (-60 dB to 0 dB).
    Exponential,
    /// Video: fast at first, then gentle.
    EaseOut,
}

impl FadeCurve {
    /// Courbe par défaut selon le type de piste (knowledge/12, V4).
    pub fn default_for(kind: TrackKind) -> FadeCurve {
        match kind {
            TrackKind::Audio => FadeCurve::ConstantPower,
            TrackKind::Video => FadeCurve::SCurve,
        }
    }

    /// Gain d'un fondu ENTRANT à la progression `x` (0 = début du fondu, 1 = fin). Un fondu
    /// sortant utilise la même courbe avec `x` = part restante.
    pub fn gain(self, x: f32) -> f32 {
        let x = x.clamp(0.0, 1.0);
        match self {
            FadeCurve::Linear => x,
            FadeCurve::ConstantPower => (x * FRAC_PI_2).sin(),
            FadeCurve::SCurve => x * x * (3.0 - 2.0 * x),
            FadeCurve::Exponential => {
                if x <= 0.0 {
                    0.0
                } else {
                    // −60 dB → 0 dB, linéaire en décibels.
                    10f32.powf(-3.0 * (1.0 - x))
                }
            }
            FadeCurve::EaseOut => 1.0 - (1.0 - x) * (1.0 - x),
        }
    }
}

impl Clip {
    /// Multiplicateur des fondus à `local` (1 hors des fondus). Hors du clip (poignées d'une
    /// transition), on prend la valeur au bord.
    pub fn fade_factor(&self, local: Flicks) -> f32 {
        let local = local.max(Flicks::ZERO).min(self.duration);
        let mut factor = 1.0;
        if let Some(fade) = self.props.fade_in
            && fade.duration > Flicks::ZERO
            && local < fade.duration
        {
            factor *= fade.curve.gain(ratio(local, fade.duration));
        }
        if let Some(fade) = self.props.fade_out
            && fade.duration > Flicks::ZERO
        {
            let remaining = self.duration - local;
            if remaining < fade.duration {
                factor *= fade.curve.gain(ratio(remaining, fade.duration));
            }
        }
        factor
    }

    /// Durées des fondus (0 si absent).
    pub fn fade_lengths(&self) -> (Flicks, Flicks) {
        let len = |f: Option<Fade>| f.map_or(Flicks::ZERO, |f| f.duration.max(Flicks::ZERO));
        (len(self.props.fade_in), len(self.props.fade_out))
    }
}

fn ratio(a: Flicks, b: Flicks) -> f32 {
    (a.0 as f64 / b.0.max(1) as f64) as f32
}

/// Raccourcit les fondus d'un clip devenu trop court (rognage, coupe) pour garder
/// l'invariant `fade_in + fade_out ≤ duration`, proportionnellement.
pub(crate) fn clamp_fades(clip: &mut Clip) {
    let (fade_in, fade_out) = clip.fade_lengths();
    let total = fade_in + fade_out;
    if total <= clip.duration || total <= Flicks::ZERO {
        return;
    }
    let k = clip.duration.0 as f64 / total.0 as f64;
    let shrink = |f: &mut Option<Fade>| {
        if let Some(fade) = f {
            fade.duration = Flicks((fade.duration.0 as f64 * k).floor() as i64);
            if fade.duration <= Flicks::ZERO {
                *f = None;
            }
        }
    };
    shrink(&mut clip.props.fade_in);
    shrink(&mut clip.props.fade_out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_power_is_minus_3_db_at_half() {
        let db = 20.0 * FadeCurve::ConstantPower.gain(0.5).log10();
        assert!((db + 3.0).abs() < 0.1, "{db}");
    }

    #[test]
    fn every_curve_goes_from_silence_to_full() {
        for curve in [
            FadeCurve::Linear,
            FadeCurve::ConstantPower,
            FadeCurve::SCurve,
            FadeCurve::Exponential,
            FadeCurve::EaseOut,
        ] {
            assert!(curve.gain(0.0).abs() < 1e-6, "{curve:?}");
            assert!((curve.gain(1.0) - 1.0).abs() < 1e-6, "{curve:?}");
        }
    }
}
