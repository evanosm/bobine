//! Signaux mesurés en local sur l'image et le son (perception-v1, index local, étape 1) :
//! changements de plan, mouvement, volume, rythme régulier (musique). Calculs simples, SANS
//! modèle, sur des images réduites en niveaux de gris et sur le son 16 kHz mono déjà décodé pour
//! whisper : tournent sur n'importe quel PC. Valent pour toute vidéo, parlée ou non (podcast,
//! gaming, mariage) ; Bob les lit à la fin de `get_outline`, et les coupes se recalent sur les
//! changements de plan (`cut_list`).

use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use serde::{Deserialize, Serialize};

/// Version du calcul : des signaux d'une autre version sont refaits.
pub const VERSION: u32 = 3;
/// Niveaux sonores par seconde (`levels`) : dix par seconde, assez fin pour dire qui parle.
pub const LEVEL_RATE: u32 = 10;
/// Images analysées par seconde.
pub const FRAME_RATE: f64 = 4.0;
/// Taille des images analysées (niveaux de gris, une ligne après l'autre).
pub const FRAME_WIDTH: u32 = 64;
pub const FRAME_HEIGHT: u32 = 36;

/// Différence moyenne (0 à 255) au-dessous de laquelle un saut d'image n'est jamais un plan.
const CUT_MIN_DIFF: f32 = 18.0;
/// Un plan dure au moins ça (secondes) : un flash ou une incrustation brève n'en fait pas deux.
const MIN_SHOT_S: f64 = 0.5;
/// Volume sous lequel une seconde compte comme silencieuse (dBFS).
const SILENT_DB: f32 = -50.0;
/// Écart minimal au volume habituel pour qu'une seconde soit un moment fort (dB).
const LOUD_DB: f32 = 3.0;
/// Fenêtre et pas de la recherche de rythme, en secondes.
const BEAT_WINDOW_S: f64 = 8.0;
const BEAT_STEP_S: f64 = 4.0;
/// Régularité minimale (autocorrélation normalisée) pour parler de rythme.
const BEAT_MIN_R: f32 = 0.45;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Signals {
    #[serde(default)]
    pub version: u32,
    /// Durée analysée, en secondes.
    pub duration: f64,
    /// Changements de plan (secondes depuis le début du média).
    #[serde(default)]
    pub shots: Vec<f64>,
    /// Mouvement par seconde : différence moyenne entre deux images, 0 à 255, hors changements
    /// de plan. Vide sans image (son seul).
    #[serde(default)]
    pub motion: Vec<f32>,
    /// Volume par seconde (dBFS, RMS). Vide sans son.
    #[serde(default)]
    pub loudness: Vec<f32>,
    /// Passages au rythme régulier (musique, battements).
    #[serde(default)]
    pub beats: Vec<BeatSpan>,
    /// Attaques fortes du son (secondes, à la milliseconde) : où caler une coupe sur la musique
    /// (`strong_onsets`, version 2).
    #[serde(default)]
    pub onsets: Vec<f64>,
    /// Volume par dixième de seconde (dBFS, RMS) : sert à savoir qui parle quand chaque personne
    /// a son micro (`speakers`, version 3). Vide sans son.
    #[serde(default)]
    pub levels: Vec<f32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeatSpan {
    pub start: f64,
    pub end: f64,
    pub bpm: f32,
}

fn mean_abs_diff(a: &[u8], b: &[u8]) -> f32 {
    let n = a.len().min(b.len()).max(1);
    let sum: u64 = a
        .iter()
        .zip(b)
        .map(|(x, y)| u64::from(x.abs_diff(*y)))
        .sum();
    sum as f32 / n as f32
}

fn median(values: &mut [f32]) -> f32 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f32::total_cmp);
    values[values.len() / 2]
}

/// Changements de plan et mouvement par seconde, à partir d'images en niveaux de gris de même
/// taille, prises à `fps` images par seconde. Un plan change quand la différence avec l'image
/// précédente dépasse nettement celle des images voisines (le mouvement d'un jeu vidéo ne fait
/// pas un plan, une coupe franche si).
pub fn picture(frames: &[Vec<u8>], fps: f64) -> (Vec<f64>, Vec<f32>) {
    if frames.len() < 2 || fps <= 0.0 {
        return (Vec::new(), Vec::new());
    }
    // diffs[k] : changement entre l'image k et l'image k + 1.
    let diffs: Vec<f32> = frames
        .windows(2)
        .map(|w| mean_abs_diff(&w[0], &w[1]))
        .collect();
    let around = (fps.round() as usize).max(1) * 2;
    let mut shots = Vec::new();
    let mut is_cut = vec![false; diffs.len()];
    for k in 0..diffs.len() {
        let from = k.saturating_sub(around);
        let to = (k + around + 1).min(diffs.len());
        let mut local: Vec<f32> = (from..to).filter(|&j| j != k).map(|j| diffs[j]).collect();
        let usual = median(&mut local);
        let at = (k + 1) as f64 / fps;
        let far_enough = shots.last().is_none_or(|last| at - last >= MIN_SHOT_S);
        if diffs[k] >= CUT_MIN_DIFF && diffs[k] > 3.0 * usual + 4.0 && far_enough {
            shots.push(at);
            is_cut[k] = true;
        }
    }
    let seconds = (frames.len() as f64 / fps).ceil() as usize;
    let mut motion = Vec::with_capacity(seconds);
    for s in 0..seconds {
        let from = (s as f64 * fps) as usize;
        let to = (((s + 1) as f64 * fps) as usize).min(diffs.len());
        let kept: Vec<f32> = (from..to)
            .filter(|&k| !is_cut[k])
            .map(|k| diffs[k])
            .collect();
        let value = if kept.is_empty() {
            0.0
        } else {
            kept.iter().sum::<f32>() / kept.len() as f32
        };
        motion.push((value * 10.0).round() / 10.0);
    }
    (shots, motion)
}

/// Volume par seconde, en dBFS (RMS), arrondi au dixième.
pub fn loudness(samples: &[f32], rate: u32) -> Vec<f32> {
    rms_db(samples, rate.max(1) as usize)
}

/// Volume par dixième de seconde (`LEVEL_RATE` valeurs par seconde), même mesure que `loudness`.
pub fn levels(samples: &[f32], rate: u32) -> Vec<f32> {
    rms_db(samples, (rate / LEVEL_RATE).max(1) as usize)
}

/// Volume en dBFS (RMS) de chaque tranche de `chunk` échantillons.
fn rms_db(samples: &[f32], chunk: usize) -> Vec<f32> {
    samples
        .chunks(chunk)
        .map(|chunk| {
            let power = chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len().max(1) as f32;
            let db = 10.0 * power.max(1e-9).log10();
            (db.max(-90.0) * 10.0).round() / 10.0
        })
        .collect()
}

/// Enveloppe d'attaques à 100 valeurs par seconde : flux spectral (hausse du spectre en
/// log-amplitude d'une fenêtre de 32 ms à la suivante). Une note ou un coup de batterie qui
/// commence se voit même sous une musique continue, ce que l'énergie seule rate.
fn onset_envelope(samples: &[f32], rate: u32) -> Vec<f32> {
    let hop = (rate / 100).max(1) as usize;
    let size = 512usize;
    let mut planner = realfft::RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(size);
    let window: Vec<f32> = (0..size)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / size as f32).cos())
        .collect();
    let mut input = fft.make_input_vec();
    let mut spectrum = fft.make_output_vec();
    let mut previous: Vec<f32> = vec![0.0; spectrum.len()];
    let mut onset = Vec::with_capacity(samples.len() / hop + 1);
    let mut at = 0;
    while at + size <= samples.len() {
        for (i, slot) in input.iter_mut().enumerate() {
            *slot = samples[at + i] * window[i];
        }
        if fft.process(&mut input, &mut spectrum).is_err() {
            break;
        }
        let mut flux = 0.0;
        for (bin, value) in spectrum.iter().enumerate() {
            let level = (1.0 + 100.0 * value.norm()).ln();
            flux += (level - previous[bin]).max(0.0);
            previous[bin] = level;
        }
        onset.push(if at == 0 { 0.0 } else { flux });
        at += hop;
    }
    onset
}

/// Retard de l'attaque sur la valeur de l'enveloppe qui la voit le plus : la fenêtre de 512
/// échantillons (32 ms) commence à `k × hop` ; le flux culmine quand l'attaque entre dans sa fin.
/// Mesuré sur des clics synthétiques (`strong_onsets_land_on_the_attack_within_a_frame`).
const ONSET_DELAY_S: f64 = 0.02;
/// Deux attaques fortes sont séparées d'au moins ça (secondes) : un coup et son écho n'en
/// font qu'une.
const ONSET_MIN_GAP_S: f64 = 0.1;
/// Flux sous lequel rien n'est une attaque : une nappe tenue fluctue autour de 1 à 3 (somme sur
/// 257 bandes de la hausse en log-amplitude), un coup sec dépasse 100.
const ONSET_FLOOR: f32 = 10.0;

/// Attaques fortes (secondes depuis le début, à la milliseconde) : pics de l'enveloppe
/// d'attaques nettement au-dessus de leur voisinage (±0,5 s) ET de la moyenne du média. Un
/// coup de batterie, une note frappée, un claquement ; pas le grain d'une voix tenue.
pub fn strong_onsets(samples: &[f32], rate: u32) -> Vec<f64> {
    let env = onset_envelope(samples, rate);
    if env.len() < 3 {
        return Vec::new();
    }
    let per_second = 100.0;
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    // Somme glissante pour la moyenne du voisinage (±50 valeurs).
    let mut prefix = vec![0.0f64; env.len() + 1];
    for (i, v) in env.iter().enumerate() {
        prefix[i + 1] = prefix[i] + *v as f64;
    }
    let gap = (ONSET_MIN_GAP_S * per_second) as usize;
    let mut out: Vec<(usize, f32)> = Vec::new();
    for k in 1..env.len() - 1 {
        let v = env[k];
        let (a, b) = (k.saturating_sub(50), (k + 51).min(env.len()));
        let local = ((prefix[b] - prefix[a]) / (b - a) as f64) as f32;
        let (pa, pb) = (k.saturating_sub(gap), (k + gap + 1).min(env.len()));
        let is_peak = env[pa..pb].iter().all(|w| *w <= v) && env[k - 1] < v;
        if !is_peak || v < local * 1.6 || v < mean * 1.5 || v < ONSET_FLOOR {
            continue;
        }
        match out.last_mut() {
            Some((last, _)) if k - *last < gap => {}
            _ => out.push((k, v)),
        }
    }
    out.into_iter()
        .map(|(k, _)| ((k as f64 / per_second + ONSET_DELAY_S) * 1000.0).round() / 1000.0)
        .collect()
}

/// Passages au rythme régulier : enveloppe d'attaques (`onset_envelope`), puis
/// autocorrélation par fenêtres de 8 s entre 60 et 200 battements par minute. La parole n'a pas
/// de pulsation stable ; une musique rythmée, si.
pub fn beats(samples: &[f32], rate: u32) -> Vec<BeatSpan> {
    let onset = onset_envelope(samples, rate);
    let per_second = 100.0;
    let window = (BEAT_WINDOW_S * per_second) as usize;
    let step = (BEAT_STEP_S * per_second) as usize;
    let (min_lag, max_lag) = (30usize, 100usize); // 200 à 60 battements par minute
    let mut found: Vec<BeatSpan> = Vec::new();
    let mut start = 0;
    while start + window <= onset.len() {
        let part = &onset[start..start + window];
        let mean = part.iter().sum::<f32>() / part.len() as f32;
        let centered: Vec<f32> = part.iter().map(|v| v - mean).collect();
        let ac = |lag: usize| -> f32 {
            centered[..window - lag]
                .iter()
                .zip(&centered[lag..])
                .map(|(a, b)| a * b)
                .sum()
        };
        let zero = ac(0);
        let best = (min_lag..=max_lag)
            .map(|lag| (lag, ac(lag) / zero.max(1e-9)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            // Même pulsation à l'octave : on garde le tempo le plus rapide s'il est presque aussi
            // net (62 ou 125 BPM sur la même musique, mesuré sur `motion-wesur/musique.mp3`).
            .map(|(lag, r)| {
                let half = lag / 2;
                let r_half = ac(half) / zero.max(1e-9);
                if half >= min_lag && r_half >= r * 0.7 {
                    (half, r)
                } else {
                    (lag, r)
                }
            });
        if let Some((lag, r)) = best
            && zero > 1e-6
            && r >= BEAT_MIN_R
            && 2 * lag < window
            && ac(2 * lag) / zero >= BEAT_MIN_R * 0.6
        {
            let bpm = (60.0 * per_second / lag as f64) as f32;
            let (from, to) = (
                start as f64 / per_second,
                (start + window) as f64 / per_second,
            );
            match found.last_mut() {
                Some(last) if from <= last.end && (last.bpm - bpm).abs() <= last.bpm * 0.06 => {
                    last.end = to;
                }
                _ => found.push(BeatSpan {
                    start: from,
                    end: to,
                    bpm: bpm.round(),
                }),
            }
        }
        start += step;
    }
    found.retain(|b| b.end - b.start >= BEAT_WINDOW_S + BEAT_STEP_S);
    found
}

/// Tous les signaux d'un média : images réduites (`FRAME_RATE`, `FRAME_WIDTH` × `FRAME_HEIGHT`,
/// vide sans vidéo) et son 16 kHz mono (vide sans son).
pub fn measure(frames: &[Vec<u8>], samples: &[f32], rate: u32) -> Signals {
    let (shots, motion) = picture(frames, FRAME_RATE);
    let duration = (frames.len() as f64 / FRAME_RATE).max(samples.len() as f64 / rate as f64);
    Signals {
        version: VERSION,
        duration,
        shots,
        motion,
        loudness: loudness(samples, rate),
        beats: beats(samples, rate),
        onsets: strong_onsets(samples, rate),
        levels: levels(samples, rate),
    }
}

fn clock(seconds: f64) -> String {
    let total = seconds.max(0.0).round() as i64;
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Moments les plus forts : secondes au-dessus du volume habituel de `LOUD_DB`, une par
/// 15 s au plus, les `count` plus fortes, dans l'ordre du temps. `(seconde, écart en dB)`.
pub fn loud_moments(loudness: &[f32], count: usize) -> Vec<(usize, f32)> {
    let mut heard: Vec<f32> = loudness
        .iter()
        .copied()
        .filter(|v| *v > SILENT_DB)
        .collect();
    if heard.len() < 10 {
        return Vec::new();
    }
    let usual = median(&mut heard);
    // `heard` est trié : le seuil suit la dynamique du média (un podcast compressé tient dans
    // 3 dB, ses rires dépassent de 4 à 5 dB ; un mariage filmé varie bien plus).
    let top = heard[heard.len() * 99 / 100] - usual;
    let threshold = top.clamp(LOUD_DB, LOUD_DB * 3.0);
    let mut candidates: Vec<(usize, f32)> = loudness
        .iter()
        .enumerate()
        .map(|(s, v)| (s, v - usual))
        .filter(|(_, excess)| *excess > threshold)
        .collect();
    candidates.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut kept: Vec<(usize, f32)> = Vec::new();
    for (s, excess) in candidates {
        if kept.len() < count && kept.iter().all(|(k, _)| k.abs_diff(s) >= 15) {
            kept.push((s, excess));
        }
    }
    kept.sort_by_key(|(s, _)| *s);
    kept
}

/// Passages continus d'au moins `min_len` secondes où `keep(valeur)` est vrai : `(début, fin)`.
fn runs(values: &[f32], min_len: usize, keep: impl Fn(f32) -> bool) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, v) in values.iter().chain(std::iter::once(&f32::NAN)).enumerate() {
        match (start, !v.is_nan() && keep(*v)) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                if i - s >= min_len {
                    out.push((s, i));
                }
                start = None;
            }
            _ => {}
        }
    }
    out
}

/// Ce que Bob lit : quelques lignes en temps du MÉDIA, en `m:ss` et en images.
pub fn render(signals: &Signals, fps: Rational) -> String {
    let f = |s: f64| Flicks((s * FLICKS_PER_SECOND as f64).round() as i64).to_frame_floor(fps);
    let at = |s: f64| format!("{} ({}f)", clock(s), f(s));
    let mut out = String::from(
        "Signals measured on picture and sound (media time, exact; no meaning, only where \
        something changes):\n",
    );
    if !signals.motion.is_empty() {
        let n = signals.shots.len();
        if n == 0 {
            out += "- Shots: one continuous shot (no cut).\n";
        } else {
            let mut bounds = vec![0.0];
            bounds.extend(&signals.shots);
            bounds.push(signals.duration);
            let mut lengths: Vec<f32> = bounds.windows(2).map(|w| (w[1] - w[0]) as f32).collect();
            let typical = median(&mut lengths);
            let listed: Vec<String> = signals.shots.iter().take(40).map(|s| at(*s)).collect();
            out += &format!(
                "- Shots: {n} cuts, median shot {typical:.0} s; cuts at {}{}\n",
                listed.join(", "),
                if n > 40 { ", …" } else { "" }
            );
        }
        let mut sorted = signals.motion.clone();
        let usual = median(&mut sorted);
        let high = (usual * 2.0).max(sorted[sorted.len() * 9 / 10]).max(3.0);
        let mut busy = runs(&signals.motion, 2, |v| v >= high);
        busy.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
        busy.truncate(8);
        busy.sort();
        if !busy.is_empty() {
            let list: Vec<String> = busy
                .iter()
                .map(|(a, b)| format!("{}-{}", clock(*a as f64), clock(*b as f64)))
                .collect();
            out += &format!(
                "- Most motion (usual {usual:.0}/255): {}\n",
                list.join(", ")
            );
        }
    }
    if !signals.loudness.is_empty() {
        let loud = loud_moments(&signals.loudness, 12);
        if !loud.is_empty() {
            let list: Vec<String> = loud
                .iter()
                .map(|(s, d)| format!("{} +{d:.0} dB", at(*s as f64)))
                .collect();
            out += &format!(
                "- Loudest moments (laughter, shouts, cheers, applause, music or a hit; \
                `watch` tells which): {}\n",
                list.join(", ")
            );
        }
        let mut quiet = runs(&signals.loudness, 3, |v| v <= SILENT_DB);
        quiet.sort_by_key(|(a, b)| std::cmp::Reverse(b - a));
        quiet.truncate(8);
        quiet.sort();
        if !quiet.is_empty() {
            let list: Vec<String> = quiet
                .iter()
                .map(|(a, b)| format!("{}-{}", clock(*a as f64), clock(*b as f64)))
                .collect();
            out += &format!("- Silent stretches (≥ 3 s): {}\n", list.join(", "));
        }
    }
    if !signals.beats.is_empty() {
        let list: Vec<String> = signals
            .beats
            .iter()
            .take(10)
            .map(|b| format!("{}-{} ≈ {:.0} BPM", clock(b.start), clock(b.end), b.bpm))
            .collect();
        out += &format!("- Steady beat (music): {}\n", list.join(", "));
    }
    if !signals.onsets.is_empty() {
        out += &format!(
            "- Strong sound hits (drum, struck note, impact): {}; their exact frames on the \
            timeline: `get_hits`.\n",
            signals.onsets.len()
        );
    }
    out
}

/// Attaques fortes de `onsets` (secondes du média) montrées par `clip` dans `[from, to)` de
/// la timeline, en images de la séquence : l'image qui CONTIENT l'attaque (arrondi vers le
/// bas), donc une coupe posée là tombe 0 à 1 image avant le coup, jamais après.
pub fn hit_frames(
    onsets: &[f64],
    clip: &editor_core::model::Clip,
    fps: Rational,
    from: Flicks,
    to: Flicks,
) -> Vec<i64> {
    let (material_from, material_to) = clip.material_range();
    let mut out: Vec<i64> = onsets
        .iter()
        .map(|s| Flicks((s * FLICKS_PER_SECOND as f64).round() as i64))
        .filter(|t| *t >= material_from && *t < material_to)
        .map(|t| clip.timeline_start + clip.local_at_source(t))
        .filter(|t| *t >= from && *t < to)
        .map(|t| t.to_frame_floor(fps))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Chaque image de `near` remplacée par l'attaque la plus proche de `hits` à `tolerance`
/// images près (sinon gardée) : l'aimant des coupes.
pub fn snap_to_hits(near: &[i64], hits: &[i64], tolerance: i64) -> Vec<i64> {
    near.iter()
        .map(|f| {
            hits.iter()
                .copied()
                .filter(|h| (h - f).abs() <= tolerance)
                .min_by_key(|h| ((h - f).abs(), *h))
                .unwrap_or(*f)
        })
        .collect()
}

/// Changement de plan le plus proche de `at` (secondes), à `tolerance` près.
pub fn nearest_shot(shots: &[f64], at: f64, tolerance: f64) -> Option<f64> {
    shots
        .iter()
        .copied()
        .filter(|s| (s - at).abs() <= tolerance)
        .min_by(|a, b| (a - at).abs().total_cmp(&(b - at).abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(value: u8) -> Vec<u8> {
        vec![value; (FRAME_WIDTH * FRAME_HEIGHT) as usize]
    }

    #[test]
    fn a_hard_cut_is_a_new_shot_but_steady_motion_is_not() {
        // 4 s d'un plan qui bouge un peu (±6), puis une coupe franche vers une image claire.
        let mut frames: Vec<Vec<u8>> = (0..16).map(|i| frame(60 + (i % 2) * 6)).collect();
        frames.extend((0..16).map(|i| frame(200 + (i % 2) * 6)));
        let (shots, motion) = picture(&frames, FRAME_RATE);
        assert_eq!(shots, vec![4.0]);
        assert_eq!(motion.len(), 8);
        assert!(motion.iter().all(|m| (*m - 6.0).abs() < 0.01), "{motion:?}");
    }

    #[test]
    fn loudness_is_measured_per_second_in_dbfs() {
        let rate = 16_000;
        let mut samples = vec![0.5f32; rate as usize];
        samples.extend(vec![0.0f32; rate as usize]);
        let l = loudness(&samples, rate);
        assert_eq!(l.len(), 2);
        assert!((l[0] - -6.0).abs() < 0.1, "{l:?}");
        assert_eq!(l[1], -90.0);
    }

    #[test]
    fn a_click_track_has_a_steady_beat_and_noise_has_none() {
        let rate = 16_000u32;
        let seconds = 30;
        let mut clicks = vec![0.0f32; (rate * seconds) as usize];
        // 120 battements par minute : un clic de 20 ms toutes les 0,5 s.
        for beat in 0..(seconds * 2) {
            let at = (beat * rate / 2) as usize;
            for s in clicks.iter_mut().skip(at).take(320) {
                *s = 0.8;
            }
        }
        let found = beats(&clicks, rate);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!((found[0].bpm - 120.0).abs() <= 2.0, "{found:?}");
        // Bruit pseudo-aléatoire sans pulsation.
        let mut x = 12345u32;
        let noise: Vec<f32> = (0..rate * seconds)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                ((x >> 16) as f32 / 32768.0 - 1.0) * 0.3
            })
            .collect();
        assert!(beats(&noise, rate).is_empty());
    }

    #[test]
    fn strong_onsets_land_on_the_attack_within_a_frame() {
        let rate = 16_000u32;
        // Une nappe continue (sinus) et des coups secs à des instants irréguliers.
        let hits = [0.5, 1.237, 1.9, 2.61, 3.333, 4.05];
        let mut samples: Vec<f32> = (0..rate * 5)
            .map(|i| 0.1 * (i as f32 * 0.07).sin())
            .collect();
        for at in hits {
            let start = (at * rate as f64) as usize;
            for (j, s) in samples.iter_mut().skip(start).take(1600).enumerate() {
                // Bruit qui décroît : un coup de caisse claire.
                let noise = ((j * 7919 % 113) as f32 / 56.0 - 1.0) * 0.8;
                *s += noise * (-(j as f32) / 300.0).exp();
            }
        }
        let found = strong_onsets(&samples, rate);
        assert_eq!(found.len(), hits.len(), "{found:?}");
        for (got, want) in found.iter().zip(hits) {
            // À l'image près à 60 i/s (17 ms).
            assert!((got - want).abs() <= 0.017, "{got} vs {want}");
        }
        // Une nappe seule n'a aucune attaque forte.
        let calm: Vec<f32> = (0..rate * 5)
            .map(|i| 0.1 * (i as f32 * 0.07).sin())
            .collect();
        assert!(strong_onsets(&calm, rate).is_empty());
    }

    #[test]
    fn the_loudest_seconds_stand_out_from_the_usual_level() {
        let mut l = vec![-30.0f32; 1000];
        l[40] = -20.0;
        l[41] = -21.0; // même moment que 40
        l[90] = -22.0;
        let moments = loud_moments(&l, 12);
        assert_eq!(moments, vec![(40, 10.0), (90, 8.0)]);
    }

    #[test]
    fn bob_reads_shots_loud_moments_and_beats_in_clock_and_frames() {
        let signals = Signals {
            version: VERSION,
            duration: 120.0,
            shots: vec![52.0],
            motion: vec![2.0; 120],
            loudness: {
                let mut l = vec![-30.0; 120];
                l[65] = -20.0;
                l
            },
            beats: vec![BeatSpan {
                start: 0.0,
                end: 40.0,
                bpm: 120.0,
            }],
            onsets: vec![0.5, 1.0],
            levels: Vec::new(),
        };
        let text = render(&signals, Rational::new_unchecked(30, 1));
        assert!(
            text.contains("1 cuts, median shot 68 s; cuts at 0:52 (1560f)"),
            "{text}"
        );
        assert!(text.contains("1:05 (1950f) +10 dB"), "{text}");
        assert!(text.contains("0:00-0:40 ≈ 120 BPM"), "{text}");
        assert!(
            text.contains("Strong sound hits (drum, struck note, impact): 2;"),
            "{text}"
        );
    }

    #[test]
    fn a_cut_near_a_hit_snaps_onto_it_and_a_far_one_stays() {
        let hits = [30, 45, 61];
        assert_eq!(
            snap_to_hits(&[28, 47, 52, 62], &hits, 3),
            vec![30, 45, 52, 61]
        );
    }
}
