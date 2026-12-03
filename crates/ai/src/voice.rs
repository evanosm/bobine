//! Coupes calées sur la VOIX réelle (2026-12-03, essai « Claude seul » validé par l'utilisateur :
//! « le dérush est parfait »). Les fins de mots du transcript sont approximatives (mots de 0,05 s,
//! dernier mot étiré sur 2 s) : couper dessus laissait des blancs ou mangeait un mot. Ici, le
//! volume du son toutes les 10 ms ; dans un passage, est silence ce qui reste 8 dB sous le volume
//! moyen du passage pendant 0,15 s au moins (seuil RELATIF : le bruit de fond d'une pièce change
//! d'un tournage à l'autre). On garde la parole, avec une attaque et une respiration.

/// Pas de la mesure (secondes).
pub const STEP_S: f64 = 0.01;
/// Sous le volume moyen du passage, de combien un silence (dB).
const BELOW_MEAN_DB: f32 = 8.0;
/// Durée d'un silence retiré (secondes).
const MIN_SILENCE_S: f64 = 0.15;
/// Un bout de parole plus court est un bruit (secondes).
const MIN_SPEECH_S: f64 = 0.12;
/// Gardé avant la voix (attaque) et après (fin du souffle), en secondes.
pub const LEAD_S: f64 = 0.05;
pub const TAIL_S: f64 = 0.08;

/// Volume d'un média en dB, une valeur par `STEP_S` depuis le début du média.
#[derive(Debug, Clone, PartialEq)]
pub struct Loudness {
    pub db: Vec<f32>,
}

impl Loudness {
    /// Mesure le son (mono) d'un média entier.
    pub fn measure(samples: &[f32], rate: u32) -> Loudness {
        let window = ((f64::from(rate) * STEP_S) as usize).max(1);
        let db = samples
            .chunks(window)
            .map(|chunk| {
                let power = chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32;
                10.0 * power.max(1e-10).log10()
            })
            .collect();
        Loudness { db }
    }

    fn index(&self, seconds: f64) -> usize {
        ((seconds / STEP_S).round().max(0.0) as usize).min(self.db.len())
    }

    /// Le seuil du silence d'un passage : 8 dB sous son volume moyen (moyenne des puissances).
    pub fn threshold(&self, from: f64, to: f64) -> Option<f32> {
        let window = &self.db[self.index(from)..self.index(to)];
        if window.is_empty() {
            return None;
        }
        let power = window.iter().map(|d| 10f32.powf(d / 10.0)).sum::<f32>() / window.len() as f32;
        Some(10.0 * power.max(1e-10).log10() - BELOW_MEAN_DB)
    }

    /// Les parties parlées de `[from, to)` (secondes du média), avec attaque et respiration,
    /// jamais hors du passage. Sans mesure pour ce passage : le passage tel quel.
    pub fn speech_parts(&self, from: f64, to: f64, threshold: f32) -> Vec<(f64, f64)> {
        let (a, b) = (self.index(from), self.index(to));
        if a >= b {
            return vec![(from, to)];
        }
        let min_silence = (MIN_SILENCE_S / STEP_S).round() as usize;
        // Les silences assez longs, en indices de la mesure.
        let mut silences: Vec<(usize, usize)> = Vec::new();
        let mut run: Option<usize> = None;
        // Une valeur « fort » ajoutée après la fin ferme un silence qui touche le bord.
        let levels = self.db[a..b]
            .iter()
            .copied()
            .chain(std::iter::once(f32::MAX));
        for (offset, level) in levels.enumerate() {
            let i = a + offset;
            let quiet = level < threshold;
            match (quiet, run) {
                (true, None) => run = Some(i),
                (false, Some(start)) => {
                    if i - start >= min_silence {
                        silences.push((start, i));
                    }
                    run = None;
                }
                _ => {}
            }
        }
        let at = |i: usize| i as f64 * STEP_S;
        let mut speech: Vec<(f64, f64)> = Vec::new();
        let mut cursor = from;
        for (s, e) in silences {
            if at(s) > cursor {
                speech.push((cursor, at(s)));
            }
            cursor = at(e).max(cursor);
        }
        if cursor < to {
            speech.push((cursor, to));
        }
        let mut out: Vec<(f64, f64)> = Vec::new();
        for (s, e) in speech {
            if e - s < MIN_SPEECH_S {
                continue;
            }
            let (s, e) = ((s - LEAD_S).max(from), (e + TAIL_S).min(to));
            match out.last_mut() {
                Some(last) if s - last.1 < 0.05 => last.1 = e,
                _ => out.push((s, e)),
            }
        }
        if out.is_empty() {
            vec![(from, to)]
        } else {
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Son simulé : voix forte, pause dans le bruit de fond, voix.
    fn shape(parts: &[(f64, f32)]) -> Loudness {
        let mut db = Vec::new();
        for (seconds, level) in parts {
            db.extend(std::iter::repeat_n(
                *level,
                (seconds / STEP_S).round() as usize,
            ));
        }
        Loudness { db }
    }

    #[test]
    fn a_pause_in_a_noisy_room_is_cut_with_a_breath_kept_on_each_side() {
        // 1 s de voix à -13 dB, 0,6 s de pièce à -24 dB, 1 s de voix.
        let l = shape(&[(1.0, -13.0), (0.6, -24.0), (1.0, -13.0)]);
        let threshold = l.threshold(0.0, 2.6).unwrap();
        let parts = l.speech_parts(0.0, 2.6, threshold);
        assert_eq!(parts.len(), 2, "{parts:?}");
        assert!((parts[0].1 - 1.08).abs() < 0.011, "{parts:?}");
        assert!((parts[1].0 - 1.55).abs() < 0.011, "{parts:?}");
        assert!((parts[1].1 - 2.6).abs() < 1e-9);
    }

    #[test]
    fn a_short_breath_between_words_stays() {
        let l = shape(&[(1.0, -13.0), (0.1, -25.0), (1.0, -13.0)]);
        let threshold = l.threshold(0.0, 2.1).unwrap();
        assert_eq!(l.speech_parts(0.0, 2.1, threshold), vec![(0.0, 2.1)]);
    }

    #[test]
    fn the_silence_threshold_follows_the_room_not_a_fixed_level() {
        // Même voix et même pause, 15 dB plus bas : même coupe.
        let loud = shape(&[(1.0, -13.0), (0.6, -24.0), (1.0, -13.0)]);
        let quiet = shape(&[(1.0, -28.0), (0.6, -39.0), (1.0, -28.0)]);
        let cut = |l: &Loudness| l.speech_parts(0.0, 2.6, l.threshold(0.0, 2.6).unwrap());
        assert_eq!(cut(&loud), cut(&quiet));
    }
}
