//! Suppression des silences et des hésitations (knowledge/06, brique 2). Fonctions PURES :
//! à partir de la parole détectée (VAD) et du transcript, calcule les passages à retirer,
//! puis la transaction qui les retire. Rien n'est appliqué ici : la transaction part en
//! prévisualisation, et l'utilisateur décide.

use crate::transcript::Word;
use editor_core::command::{Command, RippleDeleteRange, SetClipEnabled, SplitClip};
use editor_core::ids::{ClipId, TrackId};
use editor_core::model::{Clip, Sequence};
use editor_core::{Flicks, Rational};
use serde::{Deserialize, Serialize};
use specta::Type;

/// Retirer les passages (la timeline se resserre) ou seulement les désactiver (trous gardés).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CutMode {
    Ripple,
    Disable,
}

/// Détecteur de parole : VAD Silero, ou seuil d'énergie (repli).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Detection {
    Vad,
    Rms { threshold_db: f32 },
}

/// Paramètres de la suppression (valeurs par défaut de knowledge/06).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct SilenceParams {
    /// Durée minimale d'un silence à couper, en secondes (0,5).
    pub min_silence: f64,
    /// Marge gardée avant et après la parole, en secondes (0,15).
    pub margin: f64,
    pub detection: Detection,
    /// Couper les hésitations (si un transcript existe).
    pub cut_hesitations: bool,
    /// Mots considérés comme des hésitations (comparés sans casse ni ponctuation).
    pub hesitations: Vec<String>,
    /// Couper les répétitions immédiates (« je je »).
    pub cut_repetitions: bool,
    /// Couper les prises ratées : une phrase abandonnée puis reprise (US-4.4, `retakes`). Absent
    /// des réglages enregistrés avant la 0.3.3 : coupé.
    #[serde(default)]
    pub cut_retakes: bool,
    pub mode: CutMode,
}

/// Durée plancher d'un mot transcrit, par caractère (débit d'environ 15 caractères par seconde)
/// et au plus.
const WORD_S_PER_CHAR: f64 = 0.06;
const WORD_MAX_S: f64 = 0.6;
/// Gardé avant le mot qui suit une hésitation coupée (son attaque).
const ONSET_KEPT_S: f64 = 0.04;
/// Gardé après le mot qui précède une hésitation coupée, et avance au plus du début de la coupe
/// sur le début donné par Whisper.
const BREATH_KEPT_S: f64 = 0.08;
const EARLY_START_S: f64 = 0.25;

/// Fin d'un mot transcrit, au moins sa durée plancher, jamais au-delà du début du suivant.
pub(crate) fn spoken_end(words: &[Word], i: usize) -> f64 {
    let word = &words[i];
    let floor = (word.text.trim().chars().count() as f64 * WORD_S_PER_CHAR).min(WORD_MAX_S);
    let next = words.get(i + 1).map_or(f64::MAX, |n| n.start);
    word.end.max((word.start + floor).min(next))
}

/// Hésitations par défaut selon la langue détectée.
pub fn default_hesitations(language: &str) -> Vec<String> {
    let words: &[&str] = if language.starts_with("fr") {
        &["euh", "heu", "hum", "bah", "ben"]
    } else {
        &["uh", "um", "erm"]
    };
    words.iter().map(|w| (*w).to_owned()).collect()
}

impl SilenceParams {
    pub fn defaults(language: &str) -> SilenceParams {
        SilenceParams {
            min_silence: 0.5,
            margin: 0.15,
            detection: Detection::Vad,
            cut_hesitations: true,
            hesitations: default_hesitations(language),
            cut_repetitions: false,
            cut_retakes: true,
            mode: CutMode::Ripple,
        }
    }
}

/// Un intervalle de temps du MÉDIA, en secondes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Type)]
pub struct Span {
    pub start: f64,
    pub end: f64,
}

impl Span {
    pub fn new(start: f64, end: f64) -> Span {
        Span { start, end }
    }

    pub fn len(&self) -> f64 {
        self.end - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.end <= self.start
    }
}

/// Ce qu'on sait d'un média : sa durée, la parole détectée, et le transcript s'il existe.
#[derive(Debug, Clone, Default)]
pub struct MediaSpeech {
    pub duration: f64,
    pub speech: Vec<Span>,
    pub words: Option<Vec<Word>>,
}

/// Mot normalisé pour la comparaison : minuscules, sans ponctuation autour.
fn normalize(word: &str) -> String {
    word.trim()
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Passages à retirer d'un média (secondes du média), triés et fusionnés.
pub fn spans_to_remove(media: &MediaSpeech, params: &SilenceParams) -> Vec<Span> {
    let mut spans = Vec::new();

    // Silences : les trous entre les passages parlés (et avant le premier, après le dernier),
    // assez longs, raccourcis de la marge de chaque côté pour ne jamais couper un souffle.
    let mut speech = media.speech.clone();
    // Les mots comptent comme de la parole, avec une durée plancher : Whisper + DTW donne souvent
    // une fin à 50 ms du début (« atteindre » de 0,05 s), et un trou mesuré sur ces fins mordrait
    // dans le mot. Jamais au-delà du début du mot suivant.
    if let Some(words) = &media.words {
        for (i, word) in words.iter().enumerate() {
            speech.push(Span::new(word.start, spoken_end(words, i)));
        }
    }
    speech.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut cursor = 0.0f64;
    let mut gaps = Vec::new();
    for s in &speech {
        if s.start > cursor {
            gaps.push(Span::new(cursor, s.start));
        }
        cursor = cursor.max(s.end);
    }
    if media.duration > cursor {
        gaps.push(Span::new(cursor, media.duration));
    }
    for gap in gaps {
        if gap.len() < params.min_silence {
            continue;
        }
        // Pas de marge au tout début ni à la toute fin du média : il n'y a pas de parole à protéger.
        let start = if gap.start <= 0.0 {
            0.0
        } else {
            gap.start + params.margin
        };
        let end = if gap.end >= media.duration {
            media.duration
        } else {
            gap.end - params.margin
        };
        let cut = Span::new(start, end);
        if !cut.is_empty() {
            spans.push(cut);
        }
    }

    // Hésitations et répétitions, d'après le transcript.
    if let Some(words) = &media.words {
        let list: Vec<String> = params.hesitations.iter().map(|w| normalize(w)).collect();
        for (i, word) in words.iter().enumerate() {
            let text = normalize(&word.text);
            if text.is_empty() {
                continue;
            }
            let hesitation = params.cut_hesitations && list.contains(&text);
            let repeated = params.cut_repetitions
                && words
                    .get(i + 1)
                    .is_some_and(|next| normalize(&next.text) == text);
            if hesitation || repeated {
                // Le « euh » et le blanc qui le suit, jusqu'au mot suivant (attaque gardée) : la fin
                // donnée par Whisper laissait entendre la moitié du « euh ». Le début remonte vers la
                // fin du mot d'avant (DTW place souvent le début en retard), sans le toucher : un
                // « Bah » de 50 ms disparaissait une fois la coupe calée sur les images.
                let end = words
                    .get(i + 1)
                    .map_or(word.end, |next| (next.start - ONSET_KEPT_S).max(word.end));
                let start = i
                    .checked_sub(1)
                    .map_or(word.start, |p| {
                        (spoken_end(words, p) + BREATH_KEPT_S).max(word.start - EARLY_START_S)
                    })
                    .min(word.start);
                spans.push(Span::new(start, end));
            }
        }
        if params.cut_retakes {
            let found = crate::retakes::find_all(words, &params.hesitations);
            spans.extend(found.into_iter().map(|r| r.removed));
        }
    }
    merge(spans)
}

/// Trie et fusionne les intervalles qui se touchent ou se chevauchent.
pub fn merge(mut spans: Vec<Span>) -> Vec<Span> {
    spans.retain(|s| !s.is_empty());
    spans.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut merged: Vec<Span> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.start <= last.end + 1e-6 => last.end = last.end.max(span.end),
            _ => merged.push(span),
        }
    }
    merged
}

/// Un passage retiré, en temps de TIMELINE (pour la prévisualisation).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct TimelineCut {
    pub start: Flicks,
    pub end: Flicks,
}

/// Ce que la suppression ferait : la transaction, les zones retirées sur la timeline et le
/// compteur « −1 min 12 s sur 5 min 03 s ».
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct SilencePlan {
    pub commands: Vec<Command>,
    pub cuts: Vec<TimelineCut>,
    pub removed_seconds: f64,
    pub total_seconds: f64,
}

fn frame_floor(seconds: f64, fps: Rational) -> Flicks {
    let frame = (seconds * f64::from(fps.num) / f64::from(fps.den)).floor() as i64;
    Flicks::from_frame(frame, fps)
}

fn frame_ceil(seconds: f64, fps: Rational) -> Flicks {
    let frame = (seconds * f64::from(fps.num) / f64::from(fps.den)).ceil() as i64;
    Flicks::from_frame(frame, fps)
}

/// Les pistes d'un clip et de tous les clips qui lui sont liés (vidéo + son) : une coupe en
/// ripple doit toutes les lister.
pub fn linked_tracks(sequence: &Sequence, clip: &Clip) -> Vec<TrackId> {
    sequence
        .tracks
        .iter()
        .filter(|t| {
            t.clips
                .iter()
                .any(|c| c.id == clip.id || (clip.link.is_some() && c.link == clip.link))
        })
        .map(|t| t.id.clone())
        .collect()
}

/// La transaction qui retire `spans_for(clip)` de chaque clip visé. Les coupes sont
/// alignées sur les frames, VERS L'INTÉRIEUR du silence (on ne coupe jamais de la parole).
///
/// `targets` : clips choisis (sélection, ou tous les clips d'une piste). Les clips liés
/// (vidéo + son) sont coupés ensemble ; on traite chaque groupe une seule fois.
pub fn plan(
    sequence: &Sequence,
    targets: &[ClipId],
    spans_for: &dyn Fn(&Clip) -> Vec<Span>,
    mode: CutMode,
    id_prefix: &str,
) -> SilencePlan {
    let fps = sequence.fps;
    let clips: Vec<(TrackId, Clip)> = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (t.id.clone(), c.clone())))
        .collect();

    // Un représentant par groupe lié, et les pistes de tout le groupe.
    let mut groups: Vec<(Clip, Vec<TrackId>)> = Vec::new();
    for id in targets {
        let Some((_, clip)) = clips.iter().find(|(_, c)| &c.id == id) else {
            continue;
        };
        // Un clip accéléré, ralenti, inversé ou figé (V4) n'est pas traité : ses silences ne
        // sont plus aux mêmes instants que dans le média.
        if clip.is_retimed() {
            continue;
        }
        if groups
            .iter()
            .any(|(g, _)| g.link.is_some() && g.link == clip.link)
        {
            continue;
        }
        groups.push((clip.clone(), linked_tracks(sequence, clip)));
    }

    // Les coupes de chaque clip, en temps de timeline.
    let mut cuts: Vec<(TimelineCut, Clip, Vec<TrackId>)> = Vec::new();
    for (clip, tracks) in &groups {
        let source_in = clip.source_in.as_seconds_f64();
        let source_out = source_in + clip.duration.as_seconds_f64();
        let start = clip.timeline_start.as_seconds_f64();
        for span in spans_for(clip) {
            let a = span.start.max(source_in);
            let b = span.end.min(source_out);
            if b <= a {
                continue;
            }
            let cut_start = frame_ceil(start + (a - source_in), fps);
            let cut_end = frame_floor(start + (b - source_in), fps);
            if cut_end > cut_start {
                cuts.push((
                    TimelineCut {
                        start: cut_start,
                        end: cut_end,
                    },
                    clip.clone(),
                    tracks.clone(),
                ));
            }
        }
    }
    // De la fin vers le début : une coupe ne décale jamais celles qui restent à faire.
    cuts.sort_by_key(|c| std::cmp::Reverse(c.0.start));

    let mut commands = Vec::new();
    for (n, (cut, clip, tracks)) in cuts.iter().enumerate() {
        match mode {
            CutMode::Ripple => commands.push(Command::RippleDeleteRange(RippleDeleteRange {
                tracks: tracks.clone(),
                start: cut.start,
                end: cut.end,
                id_prefix: format!("{id_prefix}.{n}"),
            })),
            CutMode::Disable => {
                // Le clip d'origine reste la partie gauche : on coupe d'abord à la fin du
                // passage, puis à son début, et on désactive le morceau du milieu.
                let clip_end = clip.timeline_start + clip.duration;
                let middle = ClipId::new(format!("{id_prefix}.{n}.m"));
                if cut.end < clip_end {
                    commands.push(Command::SplitClip(SplitClip {
                        clip: clip.id.clone(),
                        at: cut.end,
                        new_id: ClipId::new(format!("{id_prefix}.{n}.r")),
                    }));
                }
                let disabled = if cut.start > clip.timeline_start {
                    commands.push(Command::SplitClip(SplitClip {
                        clip: clip.id.clone(),
                        at: cut.start,
                        new_id: middle.clone(),
                    }));
                    middle
                } else {
                    clip.id.clone()
                };
                commands.push(Command::SetClipEnabled(SetClipEnabled {
                    clips: vec![disabled],
                    enabled: false,
                }));
            }
        }
    }

    let removed: f64 = cuts
        .iter()
        .map(|(c, _, _)| (c.end - c.start).as_seconds_f64())
        .sum();
    let mut timeline_cuts: Vec<TimelineCut> = cuts.into_iter().map(|(c, _, _)| c).collect();
    timeline_cuts.sort_by_key(|c| c.start);
    SilencePlan {
        commands,
        cuts: timeline_cuts,
        removed_seconds: removed,
        total_seconds: sequence.duration().as_seconds_f64(),
    }
}

/// Repli sans modèle : parole = fenêtres de 20 ms dont l'énergie dépasse `threshold_db`
/// (dBFS). Les fenêtres parlées proches (< 100 ms) sont réunies.
pub fn rms_speech(samples: &[f32], sample_rate: u32, threshold_db: f32) -> Vec<Span> {
    let window = (sample_rate as usize / 50).max(1);
    let threshold = 10f32.powf(threshold_db / 20.0);
    let mut spans = Vec::new();
    for (i, chunk) in samples.chunks(window).enumerate() {
        let rms = (chunk.iter().map(|s| s * s).sum::<f32>() / chunk.len() as f32).sqrt();
        if rms >= threshold {
            let start = (i * window) as f64 / f64::from(sample_rate);
            spans.push(Span::new(
                start,
                start + chunk.len() as f64 / f64::from(sample_rate),
            ));
        }
    }
    // Réunit les fenêtres séparées de moins de 100 ms (consonnes, micro-pauses).
    let widened: Vec<Span> = spans
        .iter()
        .map(|s| Span::new(s.start, s.end + 0.1))
        .collect();
    merge(widened)
        .into_iter()
        .map(|s| Span::new(s.start, (s.end - 0.1).max(s.start)))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use editor_core::ids::{LinkId, MediaId, SequenceId};
    use editor_core::model::{ClipProps, ClipSource, Track, TrackKind};
    use imbl::Vector;
    use pretty_assertions::assert_eq;

    fn speech(spans: &[(f64, f64)], duration: f64) -> MediaSpeech {
        MediaSpeech {
            duration,
            speech: spans.iter().map(|&(a, b)| Span::new(a, b)).collect(),
            words: None,
        }
    }

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            probability: 1.0,
        }
    }

    #[test]
    fn a_long_silence_is_cut_but_the_margin_around_speech_is_kept() {
        let media = speech(&[(0.0, 2.0), (3.0, 5.0)], 5.0);
        let spans = spans_to_remove(&media, &SilenceParams::defaults("fr"));
        assert_eq!(spans, vec![Span::new(2.15, 2.85)]);
    }

    #[test]
    fn a_short_pause_is_kept() {
        let media = speech(&[(0.0, 2.0), (2.4, 5.0)], 5.0);
        assert_eq!(
            spans_to_remove(&media, &SilenceParams::defaults("fr")),
            vec![]
        );
    }

    #[test]
    fn silence_at_the_very_start_and_end_is_cut_to_the_edge() {
        let media = speech(&[(1.0, 4.0)], 6.0);
        let spans = spans_to_remove(&media, &SilenceParams::defaults("fr"));
        assert_eq!(spans, vec![Span::new(0.0, 0.85), Span::new(4.15, 6.0)]);
    }

    #[test]
    fn hesitations_from_the_transcript_are_cut() {
        let mut media = speech(&[(0.0, 4.0)], 4.0);
        media.words = Some(vec![
            word("Bonjour,", 0.0, 0.5),
            word(" Euh…", 1.0, 1.4),
            word("voilà", 1.5, 2.0),
        ]);
        let spans = spans_to_remove(&media, &SilenceParams::defaults("fr"));
        // Du blanc d'avant (0,25 s au plus avant le début donné) jusqu'à l'attaque de « voilà ».
        assert_eq!(spans.len(), 1);
        assert!((spans[0].start - 0.75).abs() < 1e-9, "{spans:?}");
        assert!((spans[0].end - 1.46).abs() < 1e-9, "{spans:?}");
    }

    #[test]
    fn a_short_hesitation_is_cut_long_enough_to_survive_frame_alignment() {
        // « RAM. Bah tu » : « Bah » donné de 50 ms, collé au mot suivant.
        let mut media = speech(&[(0.0, 2.0)], 2.0);
        media.words = Some(vec![
            word("RAM.", 0.1, 0.35),
            word("Bah", 0.61, 0.66),
            word("tu", 0.71, 0.9),
        ]);
        let spans = spans_to_remove(&media, &SilenceParams::defaults("fr"));
        // 0,35 + 0,08 → 0,71 − 0,04 : plus d'une image à 25 i/s.
        assert!((spans[0].start - 0.43).abs() < 1e-9, "{spans:?}");
        assert!((spans[0].end - 0.67).abs() < 1e-9, "{spans:?}");
    }

    #[test]
    fn a_word_with_a_too_short_end_is_never_cut_into() {
        // « atteindre » donné de 0,05 s par Whisper : il dure au moins 9 × 0,06 = 0,54 s.
        let mut media = speech(&[(0.0, 0.05), (1.5, 2.0)], 2.0);
        media.words = Some(vec![word("atteindre", 0.0, 0.05), word("ses", 1.5, 2.0)]);
        let mut params = SilenceParams::defaults("fr");
        params.min_silence = 0.4;
        params.margin = 0.1;
        let spans = spans_to_remove(&media, &params);
        assert_eq!(spans.len(), 1);
        assert!((spans[0].start - 0.64).abs() < 1e-9, "{spans:?}");
        assert!((spans[0].end - 1.4).abs() < 1e-9, "{spans:?}");
    }

    #[test]
    fn repetitions_are_cut_only_when_asked() {
        let mut media = speech(&[(0.0, 4.0)], 4.0);
        media.words = Some(vec![
            word("je", 0.0, 0.3),
            word("je", 0.3, 0.6),
            word("pense", 0.6, 1.0),
        ]);
        let mut params = SilenceParams::defaults("fr");
        assert_eq!(spans_to_remove(&media, &params), vec![]);
        params.cut_repetitions = true;
        assert_eq!(spans_to_remove(&media, &params), vec![Span::new(0.0, 0.3)]);
    }

    #[test]
    fn failed_takes_are_cut_with_the_silences_unless_turned_off() {
        let mut media = speech(&[(0.0, 4.0)], 4.0);
        media.words = Some(vec![
            word("On", 0.0, 0.2),
            word("va", 0.2, 0.4),
            word("On", 1.0, 1.2),
            word("va", 1.2, 1.4),
            word("commencer.", 1.4, 2.0),
        ]);
        let mut params = SilenceParams::defaults("fr");
        assert_eq!(spans_to_remove(&media, &params), vec![Span::new(0.0, 1.0)]);
        params.cut_retakes = false;
        assert_eq!(spans_to_remove(&media, &params), vec![]);
    }

    #[test]
    fn overlapping_spans_are_merged() {
        let merged = merge(vec![
            Span::new(2.0, 3.0),
            Span::new(1.0, 2.5),
            Span::new(4.0, 5.0),
        ]);
        assert_eq!(merged, vec![Span::new(1.0, 3.0), Span::new(4.0, 5.0)]);
    }

    fn clip(id: &str, link: Option<&str>, start: i64, source_in: i64, duration: i64) -> Clip {
        Clip {
            id: ClipId::new(id),
            source: ClipSource::Media {
                id: MediaId::new("m"),
            },
            link: link.map(LinkId::new),
            timeline_start: Flicks::from_seconds(start),
            source_in: Flicks::from_seconds(source_in),
            duration: Flicks::from_seconds(duration),
            enabled: true,
            audio_stream: 0,
            props: ClipProps::default(),
        }
    }

    fn sequence(clips: Vec<(TrackKind, Clip)>) -> Sequence {
        let tracks = clips
            .into_iter()
            .enumerate()
            .map(|(i, (kind, c))| Track {
                id: TrackId::new(format!("t{i}")),
                kind,
                name: format!("T{i}"),
                muted: false,
                solo: false,
                locked: false,
                volume_db: 0.0,
                pan: 0.0,
                role: Default::default(),
                ducking: Default::default(),
                clips: Vector::from(vec![c]),
                transitions: Vec::new(),
                effects: Vec::new(),
            })
            .collect();
        Sequence {
            id: SequenceId::new("s"),
            name: "S".into(),
            width: 1920,
            height: 1080,
            fps: Rational::new_unchecked(30, 1),
            sample_rate: 48_000,
            auto_settings: false,
            tracks,
            markers: Vec::new(),
            micro_fades: true,
        }
    }

    #[test]
    fn ripple_cuts_go_from_the_end_and_cover_linked_tracks() {
        // Clip à 10 s sur la timeline, qui montre le média de 2 s à 12 s.
        let seq = sequence(vec![
            (TrackKind::Video, clip("v", Some("L"), 10, 2, 10)),
            (TrackKind::Audio, clip("a", Some("L"), 10, 2, 10)),
        ]);
        let spans = |_: &Clip| vec![Span::new(3.0, 4.0), Span::new(8.0, 9.5)];
        let plan = plan(
            &seq,
            &[ClipId::new("v"), ClipId::new("a")],
            &spans,
            CutMode::Ripple,
            "sil",
        );
        assert_eq!(plan.commands.len(), 2);
        let Command::RippleDeleteRange(first) = &plan.commands[0] else {
            panic!("ripple attendu");
        };
        // Le passage de 8 à 9,5 s du média tombe à 16 - 17,5 s sur la timeline.
        assert_eq!(first.start, Flicks::from_seconds(16));
        assert_eq!(first.end, Flicks(Flicks::from_seconds(35).0 / 2));
        assert_eq!(first.tracks, vec![TrackId::new("t0"), TrackId::new("t1")]);
        assert!((plan.removed_seconds - 2.5).abs() < 1e-9);
    }

    #[test]
    fn cuts_are_aligned_on_frames_inside_the_silence() {
        let seq = sequence(vec![(TrackKind::Audio, clip("a", None, 0, 0, 10))]);
        // 1,01 → 1,99 s : à 30 i/s, la coupe va de la frame 31 (1,0333 s) à la frame 59.
        let spans = |_: &Clip| vec![Span::new(1.01, 1.99)];
        let plan = plan(&seq, &[ClipId::new("a")], &spans, CutMode::Ripple, "sil");
        let fps = Rational::new_unchecked(30, 1);
        assert_eq!(plan.cuts[0].start, Flicks::from_frame(31, fps));
        assert_eq!(plan.cuts[0].end, Flicks::from_frame(59, fps));
    }

    #[test]
    fn spans_outside_the_clip_are_ignored() {
        let seq = sequence(vec![(TrackKind::Audio, clip("a", None, 0, 5, 5))]);
        let spans = |_: &Clip| vec![Span::new(0.0, 4.0), Span::new(12.0, 13.0)];
        assert!(
            plan(&seq, &[ClipId::new("a")], &spans, CutMode::Ripple, "sil")
                .commands
                .is_empty()
        );
    }

    #[test]
    fn disable_mode_splits_and_disables_the_middle() {
        let seq = sequence(vec![(TrackKind::Audio, clip("a", None, 0, 0, 10))]);
        let spans = |_: &Clip| vec![Span::new(2.0, 3.0)];
        let plan = plan(&seq, &[ClipId::new("a")], &spans, CutMode::Disable, "sil");
        let kinds: Vec<&str> = plan
            .commands
            .iter()
            .map(|c| match c {
                Command::SplitClip(_) => "split",
                Command::SetClipEnabled(_) => "disable",
                _ => "other",
            })
            .collect();
        assert_eq!(kinds, vec!["split", "split", "disable"]);
    }

    #[test]
    fn the_energy_fallback_finds_a_loud_passage() {
        let rate = 16_000;
        let mut samples = vec![0.0f32; rate as usize * 3];
        for s in &mut samples[rate as usize..rate as usize * 2] {
            *s = 0.5;
        }
        let spans = rms_speech(&samples, rate, -40.0);
        assert_eq!(spans.len(), 1);
        assert!(
            (spans[0].start - 1.0).abs() < 0.03 && (spans[0].end - 2.0).abs() < 0.03,
            "{spans:?}"
        );
    }
}
