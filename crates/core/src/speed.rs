//! Vitesse constante d'un clip (V4).
//!
//! Le temps reste en `Flicks` partout dans le modèle. Seul le calcul « combien de média
//! a été lu après `t` de timeline » passe par un `f64` (le temps multiplié par la vitesse), et
//! son résultat est arrondi au flick : c'est un calcul dérivé, jamais stocké.
//!
//! Vocabulaire :
//! - `local` : temps de timeline relatif au début du clip (comme les keyframes) ;
//! - `offset` : média lu depuis `source_in` ;
//! - `span` : média couvert par tout le clip = `offset(duration)`.

use crate::model::Clip;
use crate::time::Flicks;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Slowest and fastest speed: 10 % to 1000 %.
pub const MIN_RATE: f32 = 0.1;
pub const MAX_RATE: f32 = 10.0;

/// Playback speed of a media clip.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Speed {
    /// Constant speed: 1.0 = normal, 2.0 = twice as fast, 0.5 = slow motion (0.1 to 10).
    /// The sound keeps its pitch.
    Constant { rate: f32 },
}

impl Default for Speed {
    fn default() -> Self {
        Speed::Constant { rate: 1.0 }
    }
}

impl Speed {
    /// La vitesse, 1.0 = normale.
    pub fn rate(&self) -> f64 {
        let Speed::Constant { rate } = self;
        f64::from(*rate)
    }

    /// Vitesse normale (1.0) : le cas de presque tous les clips, calculé sans arrondi pour
    /// que rien ne change pour eux.
    pub fn is_normal(&self) -> bool {
        self.rate() == 1.0
    }

    /// Média lu entre le début du clip et `local` (négatif avant le début).
    pub fn offset(&self, local: Flicks) -> Flicks {
        if self.is_normal() {
            local
        } else {
            Flicks((local.0 as f64 * self.rate()).round() as i64)
        }
    }

    /// Inverse de `offset` : l'instant local où `offset` de média a été lu.
    pub fn local_for_offset(&self, offset: Flicks) -> Flicks {
        if self.is_normal() {
            offset
        } else {
            Flicks((offset.0 as f64 / self.rate()).round() as i64)
        }
    }

    /// Vérifie les bornes (10 % à 1 000 %).
    pub fn validate(&self) -> Result<(), String> {
        let Speed::Constant { rate } = self;
        if rate.is_finite() && (MIN_RATE - 1e-4..=MAX_RATE + 1e-4).contains(rate) {
            Ok(())
        } else {
            Err("speed must be between 0.1 and 10".into())
        }
    }
}

impl Clip {
    /// Média couvert par le clip, selon sa vitesse.
    pub fn source_span(&self) -> Flicks {
        self.props.speed.offset(self.duration)
    }

    /// Instant du média montré à `local` (relatif au début du clip). Prolongé au-delà des
    /// bords (transitions) à la même vitesse.
    pub fn source_time_at(&self, local: Flicks) -> Flicks {
        self.source_in + self.props.speed.offset(local)
    }

    /// Inverse de `source_time_at` : l'instant local où l'instant `source` du média est
    /// montré (pour horodater les frames décodées en temps de timeline).
    pub fn local_at_source(&self, source: Flicks) -> Flicks {
        self.props.speed.local_for_offset(source - self.source_in)
    }

    /// Vrai si la vitesse change la lecture (sinon, lecture 1:1 classique).
    pub fn is_retimed(&self) -> bool {
        !self.props.speed.is_normal()
    }
}

/// Matière disponible pour un rognage, en temps de timeline : (recul possible du début,
/// allongement possible de la fin) avant de sortir d'un média de durée `media`. Selon la
/// vitesse du clip ; jamais négatif.
pub(crate) fn trim_room(clip: &Clip, media: Flicks) -> (Flicks, Flicks) {
    let span = clip.source_span();
    let end = clip.source_in + span;
    let speed = &clip.props.speed;
    let before =
        Flicks::ZERO - speed.local_for_offset(Flicks::ZERO - clip.source_in.max(Flicks::ZERO));
    let after = speed.local_for_offset(span + (media - end).max(Flicks::ZERO)) - clip.duration;
    (before.max(Flicks::ZERO), after.max(Flicks::ZERO))
}

/// `source_in` après un rognage du début de `delta` (temps de timeline, < 0 = rallonge) : le
/// clip avance dans son média selon sa vitesse.
pub(crate) fn source_in_after_head_trim(clip: &Clip, delta: Flicks) -> Flicks {
    clip.source_in + clip.props.speed.offset(delta)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(s: f64) -> Flicks {
        Flicks((s * crate::time::FLICKS_PER_SECOND as f64).round() as i64)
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
}
