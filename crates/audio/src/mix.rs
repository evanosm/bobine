//! Mixage : calculs purs, sans carte son ni fichier (testables partout).
//!
//! Le lecteur mixe la séquence par blocs de quelques millisecondes. Pour chaque clip audible
//! qui recouvre le bloc, il demande au décodeur les échantillons de la partie couverte
//! (`span_in_block`), puis les ajoute au bloc avec leur gain (`add_with_gain`).

use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;

/// Partie d'un bloc couverte par un clip, en frames depuis le début du bloc : `[début, fin[`.
/// `None` si le clip ne recouvre pas le bloc. Arrondi à la frame audio la plus proche, pour
/// que deux clips bout à bout ne laissent ni trou ni chevauchement.
pub fn span_in_block(
    block_start: Flicks,
    frames: usize,
    sample_rate: u32,
    clip_start: Flicks,
    clip_end: Flicks,
) -> Option<(usize, usize)> {
    let to_frame = |t: Flicks| -> i64 {
        let flicks = i128::from((t - block_start).0);
        let rate = i128::from(sample_rate);
        let per_second = i128::from(FLICKS_PER_SECOND);
        // Division arrondie au plus proche (les valeurs peuvent être négatives).
        let scaled = flicks * rate;
        let rounded = if scaled >= 0 {
            (scaled + per_second / 2) / per_second
        } else {
            (scaled - per_second / 2) / per_second
        };
        rounded as i64
    };
    let start = to_frame(clip_start).clamp(0, frames as i64) as usize;
    let end = to_frame(clip_end).clamp(0, frames as i64) as usize;
    (start < end).then_some((start, end))
}

/// Ajoute `source` (entrelacé, `channels` canaux) dans `mix` à partir de la frame `offset`,
/// avec un gain qui passe linéairement de `gain_from` à `gain_to` sur la durée de `source`
/// (pas de « marches » audibles quand le volume est animé).
pub fn add_with_gain(
    mix: &mut [f32],
    offset: usize,
    source: &[f32],
    channels: usize,
    gain_from: f32,
    gain_to: f32,
) {
    let channels = channels.max(1);
    let frames = source.len() / channels;
    let step = if frames > 1 {
        (gain_to - gain_from) / (frames - 1) as f32
    } else {
        0.0
    };
    // `chunks_exact(n)` découpe en tranches de n éléments : ici, une frame (tous les canaux).
    for (i, frame) in source.chunks_exact(channels).enumerate() {
        let gain = gain_from + step * i as f32;
        let base = (offset + i) * channels;
        for (c, sample) in frame.iter().enumerate() {
            if let Some(out) = mix.get_mut(base + c) {
                *out += sample * gain;
            }
        }
    }
}

/// Comme `add_with_gain`, avec un gain évalué toutes les `step` frames (rampes linéaires
/// entre deux points) : assez fin pour les micro-fondus de 3 ms et les fondus (V4).
/// `gain_at(i)` : gain à la frame `i` de `source`.
pub fn add_with_envelope(
    mix: &mut [f32],
    offset: usize,
    source: &[f32],
    channels: usize,
    step: usize,
    gain_at: impl Fn(usize) -> f32,
) {
    let channels = channels.max(1);
    let step = step.max(1);
    let frames = source.len() / channels;
    let mut start = 0;
    while start < frames {
        let end = (start + step).min(frames);
        add_with_gain(
            mix,
            offset + start,
            &source[start * channels..end * channels],
            channels,
            gain_at(start),
            gain_at(end - 1),
        );
        start = end;
    }
}

/// Fondu enchaîné au début de `block` : `old` (entrelacé, au plus la longueur du bloc) s'efface
/// pendant que le nouveau son monte, linéairement, sur la durée de `old`. Raccorde sans clic le
/// son remixé après une modification au son déjà parti vers la carte.
pub fn crossfade_into(block: &mut [f32], old: &[f32], channels: usize) {
    let channels = channels.max(1);
    let frames = (old.len() / channels).min(block.len() / channels);
    for i in 0..frames {
        let new_weight = (i + 1) as f32 / (frames + 1) as f32;
        for c in 0..channels {
            let k = i * channels + c;
            block[k] = block[k] * new_weight + old[k] * (1.0 - new_weight);
        }
    }
}

/// Évite la saturation numérique : au-delà de ±1, la carte son produirait un craquement
/// désagréable. (Un vrai limiteur arrivera avec la mesure de loudness.)
pub fn clamp_to_unit(mix: &mut [f32]) {
    for sample in mix {
        *sample = sample.clamp(-1.0, 1.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 48_000;

    fn at(frames: i64) -> Flicks {
        Flicks::from_samples(frames, RATE)
    }

    #[test]
    fn a_clip_covering_the_whole_block_fills_it() {
        assert_eq!(
            span_in_block(at(100), 64, RATE, at(0), at(1000)),
            Some((0, 64))
        );
    }

    #[test]
    fn a_clip_starting_inside_the_block_covers_its_end() {
        assert_eq!(
            span_in_block(at(100), 64, RATE, at(110), at(1000)),
            Some((10, 64))
        );
    }

    #[test]
    fn a_clip_ending_inside_the_block_covers_its_start() {
        assert_eq!(
            span_in_block(at(100), 64, RATE, at(0), at(150)),
            Some((0, 50))
        );
    }

    #[test]
    fn a_clip_outside_the_block_is_ignored() {
        assert_eq!(span_in_block(at(100), 64, RATE, at(164), at(200)), None);
        assert_eq!(span_in_block(at(100), 64, RATE, at(0), at(100)), None);
    }

    #[test]
    fn back_to_back_clips_share_the_block_without_gap_or_overlap() {
        // Coupe à 1/30 s : pas un nombre entier d'échantillons à 44,1 kHz.
        let cut = Flicks(FLICKS_PER_SECOND / 30);
        let block = Flicks::ZERO;
        let left = span_in_block(block, 2048, 44_100, Flicks::ZERO, cut).unwrap();
        let right = span_in_block(block, 2048, 44_100, cut, Flicks::from_seconds(1)).unwrap();
        assert_eq!(left.1, right.0);
    }

    #[test]
    fn sources_are_summed_with_their_gain() {
        let mut mix = vec![0.0; 4];
        add_with_gain(&mut mix, 0, &[1.0, 1.0, 1.0, 1.0], 2, 0.5, 0.5);
        add_with_gain(&mut mix, 1, &[0.2, 0.2], 2, 1.0, 1.0);
        assert_eq!(mix, vec![0.5, 0.5, 0.7, 0.7]);
    }

    #[test]
    fn an_animated_gain_ramps_smoothly_across_the_block() {
        let mut mix = vec![0.0; 3];
        add_with_gain(&mut mix, 0, &[1.0, 1.0, 1.0], 1, 0.0, 1.0);
        assert_eq!(mix, vec![0.0, 0.5, 1.0]);
    }

    #[test]
    fn a_crossfade_goes_from_the_old_sound_to_the_new_one_without_a_step() {
        let mut block = vec![1.0; 6];
        crossfade_into(&mut block, &[0.0; 4], 2);
        // Deux frames de fondu (1/3 puis 2/3 du nouveau son), puis le nouveau son seul.
        assert!((block[0] - 1.0 / 3.0).abs() < 1e-6 && (block[2] - 2.0 / 3.0).abs() < 1e-6);
        assert_eq!(&block[4..], &[1.0, 1.0]);
    }

    #[test]
    fn loud_mixes_are_clamped() {
        let mut mix = vec![1.5, -2.0, 0.3];
        clamp_to_unit(&mut mix);
        assert_eq!(mix, vec![1.0, -1.0, 0.3]);
    }
}
