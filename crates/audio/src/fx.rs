//! Traitements audio des clips et des pistes : réduction de bruit de la voix, balance
//! stéréo et crêtes pour les vumètres. Calculs purs (pas de carte son) : le mixeur de la lecture
//! et celui de l'export appellent les mêmes, le son exporté est celui qu'on entend.
//!
//! Les échantillons sont des `f32` entrelacés (`channels` canaux), comme partout dans le mixeur.

use nnnoiseless::DenoiseState;
use std::collections::VecDeque;

// ---------------------------------------------------------------------------------------
// Réduction de bruit (RNNoise)
// ---------------------------------------------------------------------------------------

/// Réduction de bruit (V6) par RNNoise, un état par canal. RNNoise traite des trames de 480
/// échantillons : le son ressort avec 480 frames de retard (10 ms à 48 kHz), que l'on compense en
/// avançant la lecture du clip d'autant (`LATENCY_FRAMES`).
pub struct Denoiser {
    channels: usize,
    states: Vec<Box<DenoiseState<'static>>>,
    /// Échantillons entrés pas encore traités (entrelacés).
    input: VecDeque<f32>,
    /// Échantillons traités prêts à sortir (entrelacés), avec le son d'origine au même instant
    /// pour le dosage (`amount`).
    output: VecDeque<(f32, f32)>,
}

impl Denoiser {
    /// Retard introduit, en frames audio.
    pub const LATENCY_FRAMES: usize = DenoiseState::FRAME_SIZE;

    pub fn new(channels: usize) -> Denoiser {
        let channels = channels.max(1);
        Denoiser {
            channels,
            states: (0..channels).map(|_| DenoiseState::new()).collect(),
            input: VecDeque::new(),
            // Le retard initial : une trame de silence.
            output: std::iter::repeat_n((0.0, 0.0), Self::LATENCY_FRAMES * channels).collect(),
        }
    }

    /// Débruite `samples` sur place, `amount` de 0 (son d'origine) à 1 (débruité).
    pub fn process(&mut self, amount: f32, samples: &mut [f32]) {
        let n = DenoiseState::FRAME_SIZE;
        let channels = self.channels;
        self.input.extend(samples.iter().copied());
        let mut planar_in = vec![0.0f32; n];
        let mut planar_out = vec![0.0f32; n];
        while self.input.len() >= n * channels {
            let block: Vec<f32> = self.input.drain(..n * channels).collect();
            let mut cleaned = vec![0.0f32; n * channels];
            for (c, state) in self.states.iter_mut().enumerate() {
                // RNNoise attend des valeurs à l'échelle d'entiers 16 bits.
                for (i, value) in planar_in.iter_mut().enumerate() {
                    *value = block[i * channels + c] * 32768.0;
                }
                state.process_frame(&mut planar_out, &planar_in);
                for (i, value) in planar_out.iter().enumerate() {
                    cleaned[i * channels + c] = value / 32768.0;
                }
            }
            self.output.extend(block.into_iter().zip(cleaned));
        }
        let amount = amount.clamp(0.0, 1.0);
        for sample in samples.iter_mut() {
            let (dry, wet) = self.output.pop_front().unwrap_or((0.0, 0.0));
            *sample = dry + (wet - dry) * amount;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Piste : volume, balance, crêtes
// ---------------------------------------------------------------------------------------

/// Gains gauche et droite d'une balance stéréo : au centre, rien ne change ; à droite toute,
/// la gauche se tait (on ne perd pas 3 dB au centre comme avec une loi « à puissance constante »).
pub fn balance_gains(pan: f32) -> (f32, f32) {
    let pan = pan.clamp(-1.0, 1.0);
    ((1.0 - pan).min(1.0), (1.0 + pan).min(1.0))
}

/// Applique le volume (gain linéaire) et la balance d'une piste à un bloc entrelacé. Hors stéréo,
/// seule la balance des deux premiers canaux s'applique.
pub fn apply_track_gain(samples: &mut [f32], channels: usize, gain: f32, pan: f32) {
    let (left, right) = balance_gains(pan);
    for frame in samples.chunks_exact_mut(channels.max(1)) {
        for (c, sample) in frame.iter_mut().enumerate() {
            let side = match (channels, c) {
                (2.., 0) => left,
                (2.., 1) => right,
                _ => 1.0,
            };
            *sample *= gain * side;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Ducking : une piste baisse sous les pistes de voix
// ---------------------------------------------------------------------------------------

/// Niveau (RMS lissé sur 10 ms) au-dessus duquel une piste de voix « parle » : au-dessus du
/// souffle d'une pièce calme ou d'un micro-cravate (-60 à -50 dBFS), sous une voix douce.
const VOICE_THRESHOLD_DB: f32 = -45.0;

/// Détecteur de voix du ducking : niveau du bus des pistes de voix, frame par frame. Le même
/// calcul échantillon par échantillon quelle que soit la découpe en blocs (déterministe : la
/// lecture et l'export obtiennent le même gain).
pub struct VoiceDetector {
    /// Puissance moyenne lissée (moyenne des carrés des canaux).
    power: f32,
    /// Coefficient du lissage exponentiel, par frame (constante de temps de 10 ms).
    smoothing: f32,
    threshold: f32,
    /// Maintien après la voix (250 ms) : la musique ne remonte pas entre deux mots.
    hold_frames: usize,
    hold_left: usize,
}

impl VoiceDetector {
    pub fn new(rate: u32) -> VoiceDetector {
        let rate = rate.max(1) as f32;
        VoiceDetector {
            power: 0.0,
            smoothing: 1.0 - (-1.0 / (0.01 * rate)).exp(),
            threshold: 10f32.powf(VOICE_THRESHOLD_DB / 10.0),
            hold_frames: (rate / 4.0) as usize,
            hold_left: 0,
        }
    }

    /// Maintien après la voix, en frames.
    pub fn hold_frames(&self) -> usize {
        self.hold_frames
    }

    /// Une frame (tous les canaux) du bus des voix : vrai si la voix parle ou vient de parler.
    pub fn push(&mut self, frame: &[f32]) -> bool {
        let mean_square = frame.iter().map(|s| s * s).sum::<f32>() / frame.len().max(1) as f32;
        self.power += (mean_square - self.power) * self.smoothing;
        if self.power > self.threshold {
            self.hold_left = self.hold_frames;
            true
        } else if self.hold_left > 0 {
            self.hold_left -= 1;
            true
        } else {
            false
        }
    }
}

/// Réglage du ducking d'une piste, en frames audio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DuckSettings {
    /// Baisse sous la voix, en dB (négative).
    pub amount_db: f32,
    /// Durée de la descente complète.
    pub attack_frames: usize,
    /// Durée de la remontée complète.
    pub release_frames: usize,
}

/// Gain d'une piste baissée sous la voix : descend de `amount_db` en `attack_frames` quand la
/// voix parle, remonte en `release_frames` ensuite. Rampes linéaires en dB (une baisse régulière
/// à l'oreille), sans marche : changer le réglage en cours de route fait glisser le gain.
#[derive(Debug, Clone, Default)]
pub struct Ducker {
    db: f32,
}

impl Ducker {
    /// Gain linéaire de la frame suivante.
    pub fn next(&mut self, speaking: bool, settings: &DuckSettings) -> f32 {
        let amount = settings.amount_db.min(0.0);
        let target = if speaking { amount } else { 0.0 };
        // Pas par frame : toute la baisse en `attack` (ou `release`) ; au moins 1 dB pour qu'un
        // réglage ramené à 0 dB laisse quand même remonter.
        let depth = (-amount).max(1.0);
        let step = |frames: usize| {
            if frames == 0 {
                f32::INFINITY
            } else {
                depth / frames as f32
            }
        };
        if self.db > target {
            self.db = (self.db - step(settings.attack_frames)).max(target);
        } else if self.db < target {
            self.db = (self.db + step(settings.release_frames)).min(target);
        }
        if self.db == 0.0 {
            1.0
        } else {
            10f32.powf(self.db / 20.0)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::PI;

    const RATE: u32 = 48_000;

    fn sine(freq: f32, frames: usize) -> Vec<f32> {
        (0..frames)
            .flat_map(|i| {
                let v = (2.0 * PI * freq * i as f32 / RATE as f32).sin() * 0.5;
                [v, v]
            })
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn noise_reduction_delays_the_sound_by_one_rnnoise_frame() {
        let mut denoiser = Denoiser::new(2);
        let mut samples = sine(440.0, 2048);
        let original = samples.clone();
        denoiser.process(0.0, &mut samples);
        // Dosage 0 : le son d'origine, retardé de 480 frames.
        let latency = Denoiser::LATENCY_FRAMES * 2;
        assert!(samples[..latency].iter().all(|s| *s == 0.0));
        assert_eq!(&samples[latency..], &original[..original.len() - latency]);
    }

    #[test]
    fn noise_reduction_quiets_white_noise() {
        let mut denoiser = Denoiser::new(1);
        // Bruit pseudo-aléatoire déterministe.
        let mut x = 12345u32;
        let mut noise: Vec<f32> = (0..RATE as usize * 4)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 8) as f32 / (1u32 << 24) as f32 * 0.02 - 0.01
            })
            .collect();
        let before = rms(&noise);
        denoiser.process(1.0, &mut noise);
        let after = rms(&noise[noise.len() * 3 / 4..]);
        assert!(after < before * 0.5, "avant {before}, après {after}");
    }

    /// Gains du ducking pour un bus de voix découpé en blocs de `chunk` frames (stéréo).
    fn duck_gains(voice: &[f32], chunk: usize, settings: &DuckSettings) -> Vec<f32> {
        let mut detector = VoiceDetector::new(RATE);
        let mut ducker = Ducker::default();
        let mut gains = Vec::new();
        for block in voice.chunks(chunk * 2) {
            for frame in block.as_chunks::<2>().0 {
                gains.push(ducker.next(detector.push(frame), settings));
            }
        }
        gains
    }

    fn duck_settings() -> DuckSettings {
        DuckSettings {
            amount_db: -12.0,
            attack_frames: RATE as usize / 20,
            release_frames: RATE as usize / 2,
        }
    }

    #[test]
    fn the_ducked_gain_goes_down_while_the_voice_speaks_and_comes_back_after() {
        // 1 s de silence, 1 s de voix (sinus), 2 s de silence.
        let mut voice = vec![0.0; RATE as usize * 2];
        voice.extend(sine(220.0, RATE as usize));
        voice.extend(vec![0.0; RATE as usize * 4]);
        let gains = duck_gains(&voice, 1024, &duck_settings());
        let db = |second: f32| 20.0 * gains[(second * RATE as f32) as usize].log10();
        assert_eq!(db(0.5), 0.0);
        assert!(
            (db(1.5) + 12.0).abs() < 0.01,
            "{} dB pendant la voix",
            db(1.5)
        );
        // Maintien de 250 ms puis remontée en 500 ms : encore bas juste après, revenu à 3 s.
        assert!(db(2.1) < -11.0);
        assert_eq!(db(3.0), 0.0);
    }

    #[test]
    fn the_ducked_gain_does_not_depend_on_the_block_size() {
        let mut voice = vec![0.0; 9_000];
        voice.extend(sine(180.0, 20_000));
        voice.extend(vec![0.0; 40_000]);
        let reference = duck_gains(&voice, 1024, &duck_settings());
        for chunk in [1, 7, 480, 4096] {
            assert_eq!(duck_gains(&voice, chunk, &duck_settings()), reference);
        }
    }

    #[test]
    fn a_quiet_voice_track_with_room_noise_does_not_duck() {
        // Souffle à -60 dBFS environ : sous le seuil.
        let noise: Vec<f32> = (0..RATE as usize * 2)
            .map(|i| if i % 2 == 0 { 0.001 } else { -0.001 })
            .collect();
        let gains = duck_gains(&noise, 1024, &duck_settings());
        assert!(gains.iter().all(|g| *g == 1.0));
    }

    #[test]
    fn the_balance_keeps_the_center_and_silences_the_other_side() {
        assert_eq!(balance_gains(0.0), (1.0, 1.0));
        assert_eq!(balance_gains(1.0), (0.0, 1.0));
        assert_eq!(balance_gains(-0.5), (1.0, 0.5));
        let mut block = vec![1.0, 1.0, 1.0, 1.0];
        apply_track_gain(&mut block, 2, 0.5, 1.0);
        assert_eq!(block, vec![0.0, 0.5, 0.0, 0.5]);
    }
}
