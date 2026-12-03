//! Les MOMENTS candidats d'un média et leur note mesurée. Un moment = une phrase entière quand on
//! parle, sinon un événement (pic sonore, moment vu par le modèle vidéo ou noté par le sommaire)
//! ou un morceau de plan. Rien n'est supposé parlé : un média sans mots est découpé en plans et en
//! pics. Les bornes sont des points MESURÉS (bords de mots, changements de plan), jamais un
//! instant deviné par un modèle.

use crate::dossier::Dossier;
use crate::faces::Faces;
use crate::outline::Outline;
use crate::retakes::Retake;
use crate::signals::{self, Signals};
use crate::transcript::{Word, ends_sentence, sentences};
use editor_core::time::FLICKS_PER_SECOND;

/// Marge autour d'un moment parlé (secondes), jamais jusque dans le mot voisin.
pub const MARGIN_S: f64 = 0.15;
/// Les changements de plan mesurés sont à ±0,25 s : un bord posé dessus rentre d'autant dans le
/// moment (aucune image du plan voisin).
const SHOT_SLACK_S: f64 = 0.25;
/// Un plan plus long est coupé en morceaux égaux (un live de deux heures n'est pas un moment).
const MAX_SHOT_S: f64 = 30.0;
/// Entre deux phrases, un passage sans parole plus court est une pause, pas un moment.
const MIN_GAP_S: f64 = 3.0;
/// Plus court, un morceau n'est pas un moment (bout de plan entre deux bords).
const MIN_MOMENT_S: f64 = 0.5;
/// Un pic sonore devient un moment de 2 s avant à 3 s après (la cause, puis la réaction).
const PEAK_BEFORE_S: f64 = 2.0;
const PEAK_AFTER_S: f64 = 3.0;
/// Un bord d'événement à moins de ça d'un changement de plan s'y cale.
const SNAP_TO_SHOT_S: f64 = 1.5;
/// Un pic sonore toutes les 20 s au plus (entre 3 et 60 par média).
const PEAK_EVERY_S: f64 = 20.0;
/// Force d'un moment du dossier (1 à 5) qui en fait un moment fort.
const STRONG: u8 = 4;
/// Écart de volume (dB au-dessus du volume habituel) d'un pic qui en fait un moment fort.
const STRONG_PEAK_DB: f32 = 6.0;

/// Ce qu'on a mesuré d'un média, rassemblé une fois par `derush::run`.
#[derive(Debug, Clone, Default)]
pub struct MediaFacts {
    pub id: String,
    /// Secondes.
    pub duration: f64,
    /// Mots dits (bruits transcrits retirés), vides sans transcript.
    pub words: Vec<Word>,
    /// Hésitations de la langue (`silences::default_hesitations`).
    pub fillers: Vec<String>,
    pub signals: Option<Signals>,
    pub dossier: Option<Dossier>,
    pub outline: Option<Outline>,
    pub faces: Option<Faces>,
    /// Prises abandonnées et faux départs (`retakes::find_all`).
    pub retakes: Vec<Retake>,
}

/// La note d'un moment, en composantes de 0 à 1 ; `None` = pas mesuré pour ce moment.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Score {
    /// Fluidité de la parole : hésitations, mots redits, confiance des mots, blancs, phrase finie.
    pub fluency: Option<f32>,
    /// Énergie sonore par rapport au volume habituel du média.
    pub energy: Option<f32>,
    /// Mouvement de l'image (sans parole).
    pub motion: Option<f32>,
    /// Part des images où un visage se voit.
    pub faces: Option<f32>,
    /// Regard caméra (dossier du modèle vidéo).
    pub camera: Option<f32>,
    /// Ce qu'en dit le modèle vidéo : statut de la prise, force du moment, qualité du plan.
    pub seen: Option<f32>,
    /// Durée utile.
    pub length: f32,
}

impl Score {
    /// Moyenne des composantes mesurées.
    pub fn total(&self) -> f32 {
        let parts: Vec<f32> = [
            self.fluency,
            self.energy,
            self.motion,
            self.faces,
            self.camera,
            self.seen,
            Some(self.length),
        ]
        .into_iter()
        .flatten()
        .collect();
        parts.iter().sum::<f32>() / parts.len() as f32
    }

    /// En texte compact pour le modèle : `flu .9 en .4 len 1`.
    pub fn render(&self) -> String {
        let named = [
            ("flu", self.fluency),
            ("en", self.energy),
            ("mo", self.motion),
            ("face", self.faces),
            ("cam", self.camera),
            ("seen", self.seen),
            ("len", Some(self.length)),
        ];
        named
            .iter()
            .filter_map(|(name, value)| value.map(|v| format!("{name} {}", short_number(v))))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

/// `0.9` → `.9`, `1.0` → `1`.
fn short_number(v: f32) -> String {
    let rounded = (v * 10.0).round() / 10.0;
    if rounded >= 1.0 {
        "1".into()
    } else if rounded <= 0.0 {
        "0".into()
    } else {
        format!("{rounded:.1}").trim_start_matches('0').to_string()
    }
}

/// Un moment candidat, en temps du média (secondes).
#[derive(Debug, Clone, PartialEq)]
pub struct Moment {
    /// `m12` : ce que le modèle cite (rempli par `derush::run`).
    pub id: String,
    pub media: String,
    pub start: f64,
    pub end: f64,
    /// `speech`, `reaction`, `action`, `visual`, `moment`, `sound` ou `shot`.
    pub kind: String,
    /// Les mots dits, ou ce qu'on sait de l'image.
    pub text: String,
    /// Faits mesurés en clair (« take final », « loud +7 dB »…).
    pub tags: Vec<String>,
    pub score: Score,
    /// Mots normalisés sans hésitations (parole), pour retrouver les prises d'une même phrase.
    pub tokens: Vec<String>,
    /// Description du plan par le modèle vidéo (plans redondants).
    pub described: Option<String>,
    /// Dans une prise abandonnée (`retakes`).
    pub abandoned: bool,
    /// Moment fort mesuré (moment du dossier de force 4 ou plus, pic sonore net) : jamais écarté.
    pub strong: bool,
}

impl Moment {
    fn new(media: &str, start: f64, end: f64, kind: &str, text: &str) -> Moment {
        Moment {
            id: String::new(),
            media: media.to_string(),
            start,
            end,
            kind: kind.to_string(),
            text: text.trim().to_string(),
            tags: Vec::new(),
            score: Score::default(),
            tokens: Vec::new(),
            described: None,
            abandoned: false,
            strong: false,
        }
    }

    fn overlap(&self, start: f64, end: f64) -> f64 {
        (self.end.min(end) - self.start.max(start)).max(0.0)
    }
}

/// Un mot en minuscules, sans ponctuation autour.
pub fn normalize(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Un mot ou un groupe de 2 à 3 mots redit dans la même phrase (bégaiement).
fn stutters(tokens: &[String]) -> bool {
    if tokens.windows(2).any(|w| w[0] == w[1]) {
        return true;
    }
    (2..=3).any(|n| {
        let grams: Vec<&[String]> = tokens.windows(n).collect();
        grams
            .iter()
            .enumerate()
            .any(|(i, g)| grams[i + 1..].iter().any(|h| h == g))
    })
}

/// Type d'un moment du dossier ou du sommaire.
fn event_kind(kind: &str) -> &'static str {
    match kind {
        "laugh" | "reaction" | "funny" | "emotion" => "reaction",
        "action" => "action",
        "visual" => "visual",
        _ => "moment",
    }
}

/// Un événement daté avant de devenir un moment (ou une étiquette d'un moment parlé).
#[derive(Debug, Clone)]
struct Event {
    start: f64,
    end: f64,
    kind: &'static str,
    text: String,
    /// 0 à 1 (force du dossier, écart du pic).
    strength: f32,
    strong: bool,
}

/// Les événements mesurés d'un média : pics sonores, moments du dossier, moments du sommaire.
fn events(f: &MediaFacts) -> Vec<Event> {
    let mut out = Vec::new();
    if let Some(s) = &f.signals {
        let count = ((f.duration / PEAK_EVERY_S).ceil() as usize).clamp(3, 60);
        for (at, db) in signals::loud_moments(&s.loudness, count) {
            let t = at as f64;
            out.push(Event {
                start: (t - PEAK_BEFORE_S).max(0.0),
                end: (t + PEAK_AFTER_S).min(f.duration),
                kind: "sound",
                text: format!("loud +{db:.0} dB"),
                strength: (db / 12.0).clamp(0.0, 1.0),
                strong: db >= STRONG_PEAK_DB,
            });
        }
    }
    if let Some(d) = &f.dossier {
        for m in &d.moments {
            out.push(Event {
                start: m.start.max(0.0),
                end: m.end.min(f.duration),
                kind: event_kind(&m.kind),
                text: format!("{}: {}", m.kind, m.what),
                strength: f32::from(m.strength.min(5)) / 5.0,
                strong: m.strength >= STRONG,
            });
        }
    }
    if let Some(o) = &f.outline {
        for m in &o.moments {
            out.push(Event {
                start: m.start.max(0.0),
                end: m.end.min(f.duration),
                kind: event_kind(&m.kind),
                text: format!("{}: {}", m.kind, m.text),
                strength: 0.6,
                strong: false,
            });
        }
    }
    out.retain(|e| e.end > e.start);
    out
}

/// Changements de plan mesurés (signaux), sinon les débuts de plans du dossier.
fn shot_changes(f: &MediaFacts) -> Vec<f64> {
    let mut cuts: Vec<f64> = match &f.signals {
        Some(s) if !s.shots.is_empty() => s.shots.clone(),
        _ => f
            .dossier
            .as_ref()
            .map(|d| d.shots.iter().map(|s| s.start).collect())
            .unwrap_or_default(),
    };
    cuts.retain(|t| *t > 0.0 && *t < f.duration);
    cuts.sort_by(f64::total_cmp);
    cuts.dedup_by(|a, b| (*a - *b).abs() < MIN_MOMENT_S);
    cuts
}

/// Les moments candidats d'un média, dans l'ordre du temps, sans chevauchement.
pub fn candidates(f: &MediaFacts) -> Vec<Moment> {
    let mut moments = speech_moments(f);
    let events = events(f);
    let cuts = shot_changes(f);
    // Les passages sans parole : tout le média s'il n'y a pas de mots, sinon les trous assez
    // longs entre deux phrases (plans d'illustration, réactions, action).
    let mut regions: Vec<(f64, f64)> = Vec::new();
    let mut from = 0.0;
    for m in &moments {
        regions.push((from, m.start));
        from = m.end;
    }
    regions.push((from, f.duration));
    let min_gap = if moments.is_empty() { 0.0 } else { MIN_GAP_S };
    regions.retain(|(a, b)| b - a >= min_gap.max(MIN_MOMENT_S));
    for (a, b) in regions {
        moments.extend(silent_moments(f, a, b, &events, &cuts));
    }
    moments.sort_by(|a, b| a.start.total_cmp(&b.start));
    for m in moments.iter_mut() {
        if m.kind != "speech" {
            inset_on_shots(m, &cuts);
        }
        score(m, f, &events);
    }
    // Un mot seul très court reste un moment (« Oui. » d'un podcast) : seul le vide est retiré.
    moments.retain(|m| m.end - m.start >= 0.05);
    moments
}

/// Une phrase entière par moment, bornée sur ses mots avec une petite marge.
fn speech_moments(f: &MediaFacts) -> Vec<Moment> {
    let words = &f.words;
    let mut out = Vec::new();
    let mut first = 0;
    for sentence in sentences(words) {
        let last = first + sentence.len() - 1;
        let (a, b) = (&words[first], &words[last]);
        let before = if first > 0 { words[first - 1].end } else { 0.0 };
        let after = words.get(last + 1).map_or(f.duration, |w| w.start);
        let start = (a.start - MARGIN_S).max(before).min(a.start).max(0.0);
        let end = (b.end + MARGIN_S).min(after).max(b.end).min(f.duration);
        let text = sentence
            .iter()
            .map(|w| w.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        let mut m = Moment::new(&f.id, start, end, "speech", &text);
        let all: Vec<String> = sentence
            .iter()
            .map(|w| normalize(&w.text))
            .filter(|t| !t.is_empty())
            .collect();
        m.tokens = all
            .iter()
            .filter(|t| !f.fillers.contains(t))
            .cloned()
            .collect();
        m.score.fluency = Some(fluency(sentence, &all, &m.tokens));
        m.abandoned = f.retakes.iter().any(|r| {
            let inside = (b.end.min(r.removed.end) - a.start.max(r.removed.start)).max(0.0);
            inside > 0.5 * (b.end - a.start).max(0.01)
        });
        if m.abandoned {
            m.tags.push("abandoned take".into());
        }
        let n = m.tokens.len() as f32;
        m.score.length = if n >= 4.0 { 1.0 } else { 0.4 + 0.15 * n };
        out.push(m);
        first = last + 1;
    }
    out
}

/// Fluidité d'une phrase : 1 = dite d'une traite, finie, mots sûrs.
fn fluency(words: &[Word], all: &[String], tokens: &[String]) -> f32 {
    let mut score = 1.0f32;
    let fillers = all.len().saturating_sub(tokens.len());
    score -= (0.15 * fillers as f32).min(0.45);
    if stutters(tokens) {
        score -= 0.25;
    }
    if words.last().is_some_and(|w| !ends_sentence(&w.text)) {
        score -= 0.15;
    }
    let confidence = words.iter().map(|w| w.probability).sum::<f32>() / words.len().max(1) as f32;
    score -= (0.9 - confidence).max(0.0);
    let blanks = words
        .windows(2)
        .filter(|w| w[1].start - w[0].end > 0.6)
        .count();
    score -= (0.1 * blanks as f32).min(0.3);
    score.clamp(0.0, 1.0)
}

/// Les moments d'un passage sans parole `[a, b)` : les événements (calés sur les plans proches),
/// puis le reste découpé par les changements de plan, en morceaux de `MAX_SHOT_S` au plus.
fn silent_moments(f: &MediaFacts, a: f64, b: f64, events: &[Event], cuts: &[f64]) -> Vec<Moment> {
    let mut spans: Vec<(f64, f64, Vec<&Event>)> = Vec::new();
    for e in events.iter().filter(|e| e.end > a && e.start < b) {
        let mut start = e.start.max(a);
        let mut end = e.end.min(b);
        if let Some(c) = nearest(cuts, start, SNAP_TO_SHOT_S).filter(|c| *c >= a && *c < end) {
            start = c;
        }
        if let Some(c) = nearest(cuts, end, SNAP_TO_SHOT_S).filter(|c| *c <= b && *c > start) {
            end = c;
        }
        if end - start < MIN_MOMENT_S {
            continue;
        }
        match spans.iter_mut().find(|(s, t, _)| start < *t && end > *s) {
            Some(span) => {
                span.0 = span.0.min(start);
                span.1 = span.1.max(end);
                span.2.push(e);
            }
            None => spans.push((start, end, vec![e])),
        }
    }
    spans.sort_by(|x, y| x.0.total_cmp(&y.0));
    // Deux événements fusionnés peuvent en recouvrir un troisième : on refusionne dans l'ordre.
    let mut merged: Vec<(f64, f64, Vec<&Event>)> = Vec::new();
    for span in spans {
        match merged.last_mut() {
            Some(last) if span.0 < last.1 => {
                last.1 = last.1.max(span.1);
                last.2.extend(span.2);
            }
            _ => merged.push(span),
        }
    }
    let mut out = Vec::new();
    let mut from = a;
    for (start, end, list) in &merged {
        out.extend(shot_pieces(f, from, *start, cuts));
        let main = list
            .iter()
            .max_by(|x, y| x.strength.total_cmp(&y.strength))
            .map_or("moment", |e| e.kind);
        let text = list
            .iter()
            .map(|e| e.text.as_str())
            .collect::<Vec<_>>()
            .join("; ");
        let mut m = Moment::new(&f.id, *start, *end, main, &text);
        m.strong = list.iter().any(|e| e.strong);
        m.score.seen = list
            .iter()
            .map(|e| e.strength)
            .max_by(f32::total_cmp)
            .filter(|_| list.iter().any(|e| e.kind != "sound"));
        out.push(m);
        from = *end;
    }
    out.extend(shot_pieces(f, from, b, cuts));
    out
}

/// `[a, b)` découpé aux changements de plan, chaque plan en morceaux égaux de `MAX_SHOT_S` au plus.
fn shot_pieces(f: &MediaFacts, a: f64, b: f64, cuts: &[f64]) -> Vec<Moment> {
    let mut edges = vec![a];
    edges.extend(cuts.iter().copied().filter(|c| *c > a && *c < b));
    edges.push(b);
    let mut out = Vec::new();
    for w in edges.windows(2) {
        let (start, end) = (w[0], w[1]);
        if end - start < MIN_MOMENT_S {
            continue;
        }
        let pieces = ((end - start) / MAX_SHOT_S).ceil().max(1.0) as usize;
        let step = (end - start) / pieces as f64;
        for k in 0..pieces {
            let s = start + step * k as f64;
            let e = if k + 1 == pieces { end } else { s + step };
            out.push(Moment::new(&f.id, s, e, "shot", ""));
        }
    }
    out
}

/// Le changement de plan le plus proche de `t`, à `tolerance` près.
fn nearest(cuts: &[f64], t: f64, tolerance: f64) -> Option<f64> {
    cuts.iter()
        .copied()
        .filter(|c| (c - t).abs() <= tolerance)
        .min_by(|x, y| (x - t).abs().total_cmp(&(y - t).abs()))
}

/// Un bord posé sur un changement de plan rentre de `SHOT_SLACK_S` dans le moment.
fn inset_on_shots(m: &mut Moment, cuts: &[f64]) {
    let on_cut = |t: f64| cuts.iter().any(|c| (c - t).abs() < 1e-6);
    let (mut start, mut end) = (m.start, m.end);
    if on_cut(start) {
        start += SHOT_SLACK_S;
    }
    if on_cut(end) {
        end -= SHOT_SLACK_S;
    }
    if end - start >= MIN_MOMENT_S {
        m.start = start;
        m.end = end;
    }
}

/// Pose sur un moment ce qu'on a mesuré dessus : énergie, mouvement, visages, dossier, sommaire.
fn score(m: &mut Moment, f: &MediaFacts, events: &[Event]) {
    if let Some(s) = &f.signals {
        m.score.energy = energy(&s.loudness, m.start, m.end);
        if m.kind != "speech" {
            m.score.motion =
                per_second_mean(&s.motion, m.start, m.end).map(|v| (v / 20.0).clamp(0.0, 1.0));
        }
        if let Some(b) = s.beats.iter().find(|b| b.end > m.start && b.start < m.end) {
            m.tags.push(format!("beat {:.0} bpm", b.bpm));
        }
    }
    if let Some(faces) = &f.faces {
        m.score.faces = faces_share(faces, m.start, m.end);
    }
    if m.kind == "speech" {
        // Les événements qui touchent une phrase en deviennent des étiquettes (rire, pic…).
        let touching: Vec<&Event> = events
            .iter()
            .filter(|e| m.overlap(e.start, e.end) > 0.0)
            .collect();
        for e in touching {
            m.tags.push(e.text.clone());
            m.strong |= e.strong;
        }
    }
    if let Some(d) = &f.dossier {
        if m.kind == "speech"
            && let Some(line) = d
                .lines
                .iter()
                .filter(|l| m.overlap(l.start, l.end) > 0.0)
                .max_by(|a, b| {
                    m.overlap(a.start, a.end)
                        .total_cmp(&m.overlap(b.start, b.end))
                })
        {
            m.score.camera = Some(line.camera.clamp(0.0, 1.0));
            m.score.seen = Some(match line.take.as_str() {
                "final" | "single" => 1.0,
                "retake" => 0.5,
                _ => 0.1,
            });
            m.tags.push(format!("take {}", line.take));
            if line.reads {
                m.tags.push("reads".into());
            }
            if line.voice != "normal" && !line.voice.is_empty() {
                m.tags.push(format!("voice {}", line.voice));
            }
        }
        if m.kind != "speech"
            && let Some(shot) = d
                .shots
                .iter()
                .filter(|s| m.overlap(s.start, s.end) > 0.0)
                .max_by(|a, b| {
                    m.overlap(a.start, a.end)
                        .total_cmp(&m.overlap(b.start, b.end))
                })
        {
            let quality = match shot.quality.as_str() {
                "good" => 1.0,
                "ok" => 0.6,
                _ => 0.2,
            };
            m.score.seen = Some(m.score.seen.map_or(quality, |s: f32| s.max(quality)));
            m.tags.push(format!("shot {}", shot.quality));
            if m.text.is_empty() {
                m.text = shot.what.trim().to_string();
            }
            m.described = Some(shot.what.clone());
        }
    }
    if m.kind != "speech" {
        let d = m.end - m.start;
        m.score.length = if d < 1.0 {
            0.3
        } else if d < 2.0 {
            0.6
        } else {
            1.0
        };
    }
    if m.abandoned {
        m.score.fluency = m.score.fluency.map(|v| (v - 0.4).max(0.0));
    }
}

/// Énergie sonore : volume moyen du moment par rapport au volume habituel du média.
fn energy(loudness: &[f32], start: f64, end: f64) -> Option<f32> {
    let mut heard: Vec<f32> = loudness.iter().copied().filter(|v| *v > -50.0).collect();
    if heard.len() < 3 {
        return None;
    }
    heard.sort_by(f32::total_cmp);
    let usual = heard[heard.len() / 2];
    let mean = per_second_mean(loudness, start, end)?;
    Some(((mean - usual + 6.0) / 12.0).clamp(0.0, 1.0))
}

/// Moyenne des valeurs par seconde qui recouvrent `[start, end)`.
fn per_second_mean(values: &[f32], start: f64, end: f64) -> Option<f32> {
    let a = start.max(0.0).floor() as usize;
    let b = (end.ceil() as usize).min(values.len());
    let slice = values.get(a..b).filter(|s| !s.is_empty())?;
    Some(slice.iter().sum::<f32>() / slice.len() as f32)
}

/// Part des images analysées de `[start, end)` où un visage se voit.
fn faces_share(faces: &Faces, start: f64, end: f64) -> Option<f32> {
    if faces.rate <= 0.0 {
        return None;
    }
    let origin = faces.start as f64 / FLICKS_PER_SECOND as f64;
    let frames: Vec<&Vec<crate::faces::Face>> = faces
        .frames
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            let t = origin + *i as f64 / faces.rate;
            t >= start && t < end
        })
        .map(|(_, f)| f)
        .collect();
    if frames.is_empty() {
        return None;
    }
    let seen = frames
        .iter()
        .filter(|f| f.iter().any(|face| face.score >= 0.5))
        .count();
    Some(seen as f32 / frames.len() as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_score_is_written_short_for_the_model() {
        let score = Score {
            fluency: Some(0.94),
            energy: Some(0.0),
            length: 1.0,
            ..Score::default()
        };
        assert_eq!(score.render(), "flu .9 en 0 len 1");
    }

    #[test]
    fn a_long_shot_is_cut_into_equal_pieces() {
        let f = MediaFacts {
            id: "m".into(),
            duration: 70.0,
            ..MediaFacts::default()
        };
        let pieces = shot_pieces(&f, 0.0, 70.0, &[]);
        assert_eq!(pieces.len(), 3);
        assert!(pieces.iter().all(|p| p.end - p.start <= MAX_SHOT_S));
    }

    #[test]
    fn a_speech_moment_never_bites_into_the_next_word() {
        let word = |text: &str, start: f64, end: f64| Word {
            text: text.into(),
            start,
            end,
            probability: 1.0,
        };
        let f = MediaFacts {
            id: "m".into(),
            duration: 10.0,
            words: vec![
                word("Oui.", 1.0, 1.4),
                word("Bonjour", 1.45, 1.8),
                word("à", 1.85, 2.0),
                word("tous.", 2.05, 2.4),
            ],
            ..MediaFacts::default()
        };
        let moments = speech_moments(&f);
        assert_eq!(moments.len(), 2);
        assert!(
            (moments[0].end - 1.45).abs() < 1e-9,
            "fin bornée au mot suivant"
        );
        assert!(
            (moments[1].start - 1.4).abs() < 1e-9,
            "début borné au mot d'avant"
        );
        assert!(
            (moments[1].end - 2.55).abs() < 1e-9,
            "marge de 0,15 s après"
        );
    }
}
