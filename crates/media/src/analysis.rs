//! Analyse audio d'un média, en une seule passe de décodage (knowledge/03, « Audio ») :
//! - **waveform** : pics min/max par tranche de 10 ms, pour dessiner les clips audio dans la
//!   timeline (M3) sans relire le fichier ;
//! - **loudness** : LUFS intégré et true peak selon EBU R128 (crate `ebur128`), pour la
//!   normalisation et les préréglages d'export (M4).

use crate::MediaError;
use crate::audio::AudioDecoder;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::Path;

/// Fréquence d'analyse : celle des séquences par défaut.
pub const ANALYSIS_RATE: u32 = 48_000;
/// Une tranche de waveform = 10 ms à 48 kHz.
pub const WAVEFORM_BUCKET_FRAMES: u32 = 480;

/// Pics d'un flux audio, mixé en mono. `peaks` alterne min et max de chaque tranche,
/// quantifiés sur [-127, 127] (127 = pleine échelle).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Waveform {
    pub sample_rate: u32,
    pub bucket_frames: u32,
    pub peaks: Vec<i8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Loudness {
    /// Loudness intégrée en LUFS. `None` pour un fichier silencieux.
    pub integrated_lufs: Option<f64>,
    /// Plus haut true peak (tous canaux), en dBTP. `None` pour un fichier silencieux.
    pub true_peak_dbtp: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct AudioAnalysis {
    pub waveform: Waveform,
    pub loudness: Loudness,
}

/// Analyse le `stream`-ième flux audio de `path`, à 48 kHz, dans son nombre de canaux
/// d'origine : convertir un fichier mono en stéréo l'atténuerait de 3 dB et fausserait la
/// mesure de loudness.
pub fn analyze_audio(
    path: &Path,
    stream: usize,
    progress: &mut dyn FnMut(f32),
    cancelled: &dyn Fn() -> bool,
) -> Result<AudioAnalysis, MediaError> {
    let duration = crate::probe(path)?.duration;
    let probe_decoder = AudioDecoder::open(path, stream, ANALYSIS_RATE, 2)?;
    let channels = probe_decoder.source_channels().max(1);
    drop(probe_decoder);
    let mut decoder = AudioDecoder::open(path, stream, ANALYSIS_RATE, channels)?;
    let mut meter = ebur128::EbuR128::new(
        u32::from(channels),
        ANALYSIS_RATE,
        ebur128::Mode::I | ebur128::Mode::TRUE_PEAK,
    )
    .map_err(MediaError::decode)?;
    let mut peaks = PeakBuilder::new(WAVEFORM_BUCKET_FRAMES as usize);

    while let Some(chunk) = decoder.next_chunk()? {
        if cancelled() {
            return Err(MediaError::decode("audio analysis cancelled"));
        }
        meter
            .add_frames_f32(&chunk.samples)
            .map_err(MediaError::decode)?;
        // Mono : moyenne des canaux de chaque frame.
        for frame in chunk.samples.chunks_exact(usize::from(channels)) {
            peaks.push(frame.iter().sum::<f32>() / f32::from(channels));
        }
        if duration.0 > 0 {
            progress((chunk.pts.0 as f64 / duration.0 as f64).clamp(0.0, 1.0) as f32);
        }
    }

    let finite = |v: f64| v.is_finite().then_some(v);
    let integrated_lufs = meter.loudness_global().ok().and_then(finite);
    let true_peak = (0..u32::from(channels))
        .filter_map(|c| meter.true_peak(c).ok())
        .fold(0.0f64, f64::max);
    let true_peak_dbtp = (true_peak > 0.0).then(|| 20.0 * true_peak.log10());
    progress(1.0);
    Ok(AudioAnalysis {
        waveform: Waveform {
            sample_rate: ANALYSIS_RATE,
            bucket_frames: WAVEFORM_BUCKET_FRAMES,
            peaks: peaks.finish(),
        },
        loudness: Loudness {
            integrated_lufs,
            true_peak_dbtp,
        },
    })
}

/// Mesure de loudness au fil de l'eau (EBU R128), pour la normalisation de l'export :
/// on lui passe tout le son mixé (f32 entrelacé), puis on lit le résultat.
pub struct LoudnessMeter {
    meter: ebur128::EbuR128,
    channels: u16,
}

impl LoudnessMeter {
    pub fn new(sample_rate: u32, channels: u16) -> Result<LoudnessMeter, MediaError> {
        let meter = ebur128::EbuR128::new(
            u32::from(channels.max(1)),
            sample_rate,
            ebur128::Mode::I | ebur128::Mode::TRUE_PEAK,
        )
        .map_err(MediaError::decode)?;
        Ok(LoudnessMeter {
            meter,
            channels: channels.max(1),
        })
    }

    pub fn add(&mut self, samples: &[f32]) -> Result<(), MediaError> {
        self.meter
            .add_frames_f32(samples)
            .map_err(MediaError::decode)
    }

    pub fn result(&self) -> Loudness {
        let finite = |v: f64| v.is_finite().then_some(v);
        let true_peak = (0..u32::from(self.channels))
            .filter_map(|c| self.meter.true_peak(c).ok())
            .fold(0.0f64, f64::max);
        Loudness {
            integrated_lufs: self.meter.loudness_global().ok().and_then(finite),
            true_peak_dbtp: (true_peak > 0.0).then(|| 20.0 * true_peak.log10()),
        }
    }
}

/// Gain (dB) qui amène `measured` à `target_lufs` sans que le true peak dépasse
/// `ceiling_dbtp` (knowledge/05 : −1 dBTP par défaut). `None` pour un son silencieux.
pub fn normalization_gain_db(
    measured: &Loudness,
    target_lufs: f64,
    ceiling_dbtp: f64,
) -> Option<f64> {
    let lufs = measured.integrated_lufs?;
    let gain = target_lufs - lufs;
    Some(match measured.true_peak_dbtp {
        Some(peak) => gain.min(ceiling_dbtp - peak),
        None => gain,
    })
}

/// Accumule des échantillons et produit un couple (min, max) par tranche.
struct PeakBuilder {
    bucket: usize,
    count: usize,
    min: f32,
    max: f32,
    peaks: Vec<i8>,
}

impl PeakBuilder {
    fn new(bucket: usize) -> PeakBuilder {
        PeakBuilder {
            bucket: bucket.max(1),
            count: 0,
            min: 0.0,
            max: 0.0,
            peaks: Vec::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        if self.count == 0 {
            (self.min, self.max) = (sample, sample);
        } else {
            self.min = self.min.min(sample);
            self.max = self.max.max(sample);
        }
        self.count += 1;
        if self.count == self.bucket {
            self.flush();
        }
    }

    fn flush(&mut self) {
        let quantize = |v: f32| (v.clamp(-1.0, 1.0) * 127.0).round() as i8;
        self.peaks.push(quantize(self.min));
        self.peaks.push(quantize(self.max));
        self.count = 0;
    }

    fn finish(mut self) -> Vec<i8> {
        if self.count > 0 {
            self.flush(); // dernière tranche incomplète
        }
        self.peaks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_raises_a_quiet_mix_to_the_target() {
        let measured = Loudness {
            integrated_lufs: Some(-23.0),
            true_peak_dbtp: Some(-10.0),
        };
        assert_eq!(normalization_gain_db(&measured, -14.0, -1.0), Some(9.0));
    }

    #[test]
    fn normalization_never_pushes_the_true_peak_above_the_ceiling() {
        let measured = Loudness {
            integrated_lufs: Some(-20.0),
            true_peak_dbtp: Some(-3.0),
        };
        // +6 dB demandés, mais le pic passerait à +3 dBTP : limité à +2 dB.
        assert_eq!(normalization_gain_db(&measured, -14.0, -1.0), Some(2.0));
    }

    #[test]
    fn a_silent_mix_is_not_normalized() {
        let measured = Loudness {
            integrated_lufs: None,
            true_peak_dbtp: None,
        };
        assert_eq!(normalization_gain_db(&measured, -14.0, -1.0), None);
    }

    #[test]
    fn each_bucket_keeps_its_lowest_and_highest_sample() {
        let mut peaks = PeakBuilder::new(3);
        for s in [0.5, -1.0, 0.25, 0.1, 0.2, 0.3] {
            peaks.push(s);
        }
        assert_eq!(peaks.finish(), vec![-127, 64, 13, 38]);
    }

    #[test]
    fn a_partial_last_bucket_is_kept() {
        let mut peaks = PeakBuilder::new(4);
        peaks.push(1.0);
        assert_eq!(peaks.finish(), vec![127, 127]);
    }

    #[test]
    fn samples_beyond_full_scale_are_clamped() {
        let mut peaks = PeakBuilder::new(1);
        peaks.push(3.0);
        assert_eq!(peaks.finish(), vec![127, 127]);
    }
}
