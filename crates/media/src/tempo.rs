//! Changement de vitesse du son SANS changer sa hauteur (V4) : filtre `atempo` de FFmpeg
//! (LGPL). Même code à la lecture et à l'export.
//!
//! `atempo` accepte de 0,5 à 100 par étage : pour aller jusqu'à 0,1 (10 %), on enchaîne
//! plusieurs étages qui se partagent la vitesse (0,1 = 0,56 × 0,56 × 0,56 × 0,56).
//!
//! ```text
//!  f32 entrelacé ──► abuffer ──► atempo@t0 ──► … ──► abuffersink ──► f32 entrelacé
//! ```

use crate::MediaError;
use ffmpeg_next as ff;

/// Plus petite vitesse d'un étage `atempo`.
const STAGE_MIN: f64 = 0.5;

pub struct Tempo {
    graph: ff::filter::Graph,
    rate: u32,
    channels: u16,
    /// Nombre d'étages `atempo` et vitesse en cours (courbe de vitesse, E1).
    stages: usize,
    current: f64,
    /// Échantillons déjà envoyés (horodatage des frames d'entrée).
    pushed: i64,
}

impl Tempo {
    /// `tempo` : la vitesse (0,1 à 10), constante.
    pub fn new(rate: u32, channels: u16, tempo: f64) -> Result<Tempo, MediaError> {
        Tempo::variable(rate, channels, tempo, tempo)
    }

    /// Vitesse qui changera en cours de route (`set_rate`) : `slowest` est la plus petite qui
    /// sera demandée (elle fixe le nombre d'étages), `tempo` celle du départ.
    pub fn variable(
        rate: u32,
        channels: u16,
        slowest: f64,
        tempo: f64,
    ) -> Result<Tempo, MediaError> {
        crate::init()?;
        // Assez d'étages pour que chacun reste ≥ 0,5 à la vitesse la plus lente.
        let slowest = slowest.min(tempo).clamp(0.05, 1.0);
        let mut stages = 1;
        while slowest.powf(1.0 / stages as f64) < STAGE_MIN && stages < 6 {
            stages += 1;
        }
        let mut graph = ff::filter::Graph::new();
        let layout = match channels {
            1 => "mono".to_owned(),
            2 => "stereo".to_owned(),
            n => format!("{n}c"),
        };
        let args =
            format!("time_base=1/{rate}:sample_rate={rate}:sample_fmt=flt:channel_layout={layout}");
        let abuffer = ff::filter::find("abuffer").ok_or_else(|| missing("abuffer"))?;
        let sink = ff::filter::find("abuffersink").ok_or_else(|| missing("abuffersink"))?;
        graph
            .add(&abuffer, "in", &args)
            .map_err(MediaError::decode)?;
        graph.add(&sink, "out", "").map_err(MediaError::decode)?;
        let per_stage = tempo.powf(1.0 / stages as f64);
        let mut chain: Vec<String> = (0..stages)
            .map(|i| format!("atempo@t{i}=tempo={per_stage}"))
            .collect();
        // Format de sortie fixé par un filtre (les options d'`abuffersink` ne se règlent plus
        // après sa création dans FFmpeg 8) : f32 entrelacé, comme l'entrée.
        chain.push(format!("aformat=sample_fmts=flt:sample_rates={rate}"));
        graph
            .output("in", 0)
            .and_then(|p| p.input("out", 0))
            .and_then(|p| p.parse(&chain.join(",")))
            .map_err(MediaError::decode)?;
        graph.validate().map_err(MediaError::decode)?;
        Ok(Tempo {
            graph,
            rate,
            channels,
            stages,
            current: tempo,
            pushed: 0,
        })
    }

    /// Son d'entrée gardé par `atempo` avant d'être traité (une fenêtre par étage, la fenêtre
    /// d'`atempo` = la puissance de 2 au-dessus de 1/24 s) : une nouvelle vitesse s'applique à ce
    /// son-là d'abord, il faut donc la donner d'avance (courbe de vitesse).
    pub fn latency_frames(&self) -> usize {
        let window = (self.rate as usize / 24).next_power_of_two();
        window * self.stages
    }

    /// Change la vitesse sans reconstruire le filtre (pas de saut dans le son).
    pub fn set_rate(&mut self, tempo: f64) -> Result<(), MediaError> {
        if (tempo - self.current).abs() < 1e-4 {
            return Ok(());
        }
        let per_stage = tempo.powf(1.0 / self.stages as f64).max(STAGE_MIN);
        for i in 0..self.stages {
            crate::ffi::graph_command(
                &mut self.graph,
                &format!("atempo@t{i}"),
                "tempo",
                &format!("{per_stage}"),
            )
            .map_err(MediaError::decode)?;
        }
        self.current = tempo;
        Ok(())
    }

    /// Envoie des échantillons (f32 entrelacés).
    pub fn push(&mut self, samples: &[f32]) -> Result<(), MediaError> {
        let channels = usize::from(self.channels.max(1));
        let frames = samples.len() / channels;
        if frames == 0 {
            return Ok(());
        }
        let mut frame = ff::frame::Audio::new(
            ff::format::Sample::F32(ff::format::sample::Type::Packed),
            frames,
            ff::ChannelLayout::default(i32::from(self.channels)),
        );
        frame.set_rate(self.rate);
        frame.set_pts(Some(self.pushed));
        let bytes: Vec<u8> = samples[..frames * channels]
            .iter()
            .flat_map(|v| v.to_ne_bytes())
            .collect();
        frame.data_mut(0)[..bytes.len()].copy_from_slice(&bytes);
        self.pushed += frames as i64;
        let mut input = self.graph.get("in").ok_or_else(|| missing("in"))?;
        input.source().add(&frame).map_err(MediaError::decode)
    }

    /// Signale la fin de l'entrée : le reste du son sort au prochain `pull`.
    pub fn finish(&mut self) -> Result<(), MediaError> {
        let mut input = self.graph.get("in").ok_or_else(|| missing("in"))?;
        input.source().flush().map_err(MediaError::decode)
    }

    /// Ajoute à `out` tous les échantillons prêts.
    pub fn pull(&mut self, out: &mut Vec<f32>) -> Result<(), MediaError> {
        let mut sink = self.graph.get("out").ok_or_else(|| missing("out"))?;
        let mut frame = ff::frame::Audio::empty();
        loop {
            match sink.sink().frame(&mut frame) {
                Ok(()) => {
                    let count = frame.samples() * usize::from(self.channels);
                    out.extend(
                        frame.data(0)[..count * 4]
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .map(|b| f32::from_ne_bytes(*b)),
                    );
                }
                Err(ff::Error::Eof) => return Ok(()),
                Err(ff::Error::Other { errno }) if errno == ff::util::error::EAGAIN => {
                    return Ok(());
                }
                Err(e) => return Err(MediaError::decode(e)),
            }
        }
    }
}

fn missing(name: &str) -> MediaError {
    MediaError::decode(format!("filtre FFmpeg {name} indisponible"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fréquence d'un signal par comptage des passages à zéro montants.
    fn frequency(mono: &[f32], rate: u32) -> f64 {
        let crossings = mono
            .windows(2)
            .filter(|w| w[0] < 0.0 && w[1] >= 0.0)
            .count();
        crossings as f64 * f64::from(rate) / mono.len() as f64
    }

    fn sine(freq: f64, seconds: f64, rate: u32) -> Vec<f32> {
        let n = (seconds * f64::from(rate)) as usize;
        (0..n)
            .map(|i| {
                (2.0 * std::f64::consts::PI * freq * i as f64 / f64::from(rate)).sin() as f32 * 0.5
            })
            .collect()
    }

    fn stretch(rate: f64, input: &[f32]) -> Vec<f32> {
        let mut tempo = Tempo::new(48_000, 1, rate).expect("atempo");
        let mut out = Vec::new();
        for chunk in input.chunks(1024) {
            tempo.push(chunk).expect("push");
            tempo.pull(&mut out).expect("pull");
        }
        tempo.finish().expect("finish");
        tempo.pull(&mut out).expect("pull");
        out
    }

    #[test]
    fn double_speed_halves_the_length_and_keeps_the_pitch() {
        let input = sine(440.0, 2.0, 48_000);
        let out = stretch(2.0, &input);
        let seconds = out.len() as f64 / 48_000.0;
        assert!((seconds - 1.0).abs() < 0.05, "{seconds} s");
        let f = frequency(&out[4800..out.len() - 4800], 48_000);
        assert!((f - 440.0).abs() < 10.0, "{f} Hz");
    }

    #[test]
    fn ten_percent_speed_uses_several_stages_and_keeps_the_pitch() {
        let input = sine(440.0, 0.5, 48_000);
        let out = stretch(0.1, &input);
        // La fin du flux (vidée par `finish`) perd une fraction de fenêtre par étage : un
        // écart constant, sans dérive (vérifié de 0,5 à 4 s d'entrée).
        let seconds = out.len() as f64 / 48_000.0;
        assert!((seconds - 5.0).abs() < 0.3, "{seconds} s");
        let f = frequency(&out[48_000..out.len() - 48_000], 48_000);
        assert!((f - 440.0).abs() < 15.0, "{f} Hz");
    }
}
