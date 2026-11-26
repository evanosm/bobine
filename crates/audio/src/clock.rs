//! Conversion « frames jouées par la carte » → « position dans le média ».

use editor_core::Flicks;

/// Horloge de lecture calée sur l'audio. `origin` est la position du média au moment où le
/// compteur de la carte valait 0 (ouverture ou seek).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AudioClock {
    pub origin: Flicks,
    pub sample_rate: u32,
    /// Latence de sortie : temps entre l'envoi d'un échantillon à la carte et le moment où on
    /// l'entend. Le son qu'on entend est donc « en retard » d'autant sur le compteur.
    pub output_latency: Flicks,
}

impl AudioClock {
    /// Position du média actuellement ENTENDUE, pour `played_frames` frames envoyées.
    pub fn position(&self, played_frames: u64) -> Flicks {
        let played = Flicks::from_samples(played_frames as i64, self.sample_rate);
        let heard = played - self.output_latency;
        self.origin
            + if heard < Flicks::ZERO {
                Flicks::ZERO
            } else {
                heard
            }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn position_advances_with_played_samples() {
        let clock = AudioClock {
            origin: Flicks::from_seconds(10),
            sample_rate: 48_000,
            output_latency: Flicks::ZERO,
        };
        assert_eq!(clock.position(48_000), Flicks::from_seconds(11));
    }

    #[test]
    fn output_latency_delays_the_heard_position() {
        let latency = Flicks::from_samples(480, 48_000); // 10 ms
        let clock = AudioClock {
            origin: Flicks::ZERO,
            sample_rate: 48_000,
            output_latency: latency,
        };
        assert_eq!(clock.position(4_800), Flicks::from_samples(4_320, 48_000));
    }

    #[test]
    fn position_never_goes_before_the_origin() {
        let clock = AudioClock {
            origin: Flicks::from_seconds(2),
            sample_rate: 48_000,
            output_latency: Flicks::from_seconds(1),
        };
        assert_eq!(clock.position(0), Flicks::from_seconds(2));
    }
}
