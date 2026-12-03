//! PERCEVOIR : un index d'événements commun à tous les médias du projet (document
//! d'architecture §2.4). Chaque source déjà mesurée par Bobine (transcript, dossier du modèle
//! vidéo, signaux, sommaire) devient une liste d'événements datés dans le temps du MÉDIA, avec
//! une confiance. La parole n'est qu'un type parmi d'autres : une vidéo sans voix (gameplay,
//! musique, sport) a aussi son index.

use editor_ai::agent::AgentHost;
use editor_ai::dossier;
use editor_ai::signals;
use editor_ai::transcript::sentences;
use editor_core::model::MediaKind;
use editor_core::time::FLICKS_PER_SECOND;
use std::fmt::Write as _;

/// Changements de plan gardés par média quand le dossier n'en donne pas (les plus espacés).
const MAX_SCENE_CHANGES: usize = 40;
/// Pics de volume gardés par média.
const LOUD_MOMENTS: usize = 6;
/// Longueur d'un texte d'événement dans l'index (caractères).
const MAX_TEXT: usize = 180;

/// Un événement d'un média (§2.4 : `MediaEvent`).
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    /// `e12` : ce que le plan éditorial cite.
    pub id: String,
    pub media: String,
    /// Secondes du média.
    pub start: f64,
    pub end: f64,
    /// `video`, `audio` ou `text`.
    pub modality: &'static str,
    /// `speech`, `reaction`, `action`, `visual`, `moment`, `shot`, `scene_change`, `music`,
    /// `sound`, `part`.
    pub kind: String,
    pub text: String,
    /// 0 à 1 : une émotion ou une qualité devinée n'est jamais un fait.
    pub confidence: f32,
    /// Signaux de qualité en clair (« regard caméra 0.9, prise finale »).
    pub quality: String,
}

/// Ce qu'on sait d'un média avant ses événements.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaCard {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    /// Transcrit et parlé.
    pub speech: bool,
    pub language: Option<String>,
    pub summary: String,
    /// Changements de plan MESURÉS (secondes du média) : les bornes d'un passage sans parole s'y
    /// calent, jamais sur un instant deviné par un modèle.
    pub cuts: Vec<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Index {
    pub media: Vec<MediaCard>,
    pub events: Vec<Event>,
    /// Coût du modèle vidéo pour les dossiers faits pendant la demande (dollars).
    pub video_usd: f64,
}

fn seconds(f: editor_core::Flicks) -> f64 {
    f.0 as f64 / FLICKS_PER_SECOND as f64
}

fn short(text: &str) -> String {
    let text = text.trim().replace('\n', " ");
    match text.char_indices().nth(MAX_TEXT) {
        Some((cut, _)) => format!("{}…", &text[..cut]),
        None => text,
    }
}

/// Type d'événement d'un moment du dossier ou du sommaire.
fn moment_kind(kind: &str) -> &'static str {
    match kind {
        "laugh" | "reaction" | "funny" | "emotion" => "reaction",
        "action" => "action",
        "visual" => "visual",
        _ => "moment",
    }
}

/// Construit l'index des médias du projet de l'hôte. `watch` : le modèle vidéo regarde un média
/// qui n'a pas encore de dossier (payant) ; sinon seuls les dossiers déjà faits servent.
pub fn build(host: &dyn AgentHost, watch: bool) -> Index {
    let project = host.project();
    let mut index = Index::default();
    for asset in project.media.iter() {
        let Some(info) = &asset.info else { continue };
        let id = asset.id.0.clone();
        let name = std::path::Path::new(&asset.path)
            .file_name()
            .map_or(id.clone(), |n| n.to_string_lossy().to_string());
        let transcript = host.transcript(&id);
        let words = transcript.as_ref().map(|t| t.words()).unwrap_or_default();
        // Un dossier gardé d'une demande précédente ne coûte rien cette fois-ci.
        let kept = dossier::saved(host, &id);
        let fresh = kept.is_none();
        let made = match kept {
            Some(d) => Some(d),
            None if watch && info.kind == MediaKind::Video => dossier::get_or_make(host, &id).ok(),
            None => None,
        };
        let outline = host.outline(&id);
        let mut events: Vec<Event> = Vec::new();
        let mut push = |kind: &str,
                        modality: &'static str,
                        start: f64,
                        end: f64,
                        text: &str,
                        confidence: f32,
                        quality: String| {
            events.push(Event {
                id: String::new(),
                media: id.clone(),
                start,
                end: end.max(start),
                modality,
                kind: kind.to_string(),
                text: short(text),
                confidence,
                quality,
            });
        };
        // Parole : les lignes du dossier (regard, prise, voix) sinon les phrases du transcript.
        match made.as_ref().filter(|d| !d.lines.is_empty()) {
            Some(d) => {
                for l in &d.lines {
                    let mut q = format!("camera {:.1}, take {}", l.camera, l.take);
                    if l.reads {
                        q += ", reads";
                    }
                    if l.voice != "normal" {
                        let _ = write!(q, ", voice {}", l.voice);
                    }
                    let confidence = if l.proven { 0.9 } else { 0.6 };
                    push("speech", "audio", l.start, l.end, &l.text, confidence, q);
                }
            }
            None => {
                for s in sentences(&words) {
                    let (Some(first), Some(last)) = (s.first(), s.last()) else {
                        continue;
                    };
                    let text: Vec<&str> = s.iter().map(|w| w.text.trim()).collect();
                    push(
                        "speech",
                        "audio",
                        first.start,
                        last.end,
                        &text.join(" "),
                        0.8,
                        String::new(),
                    );
                }
            }
        }
        if let Some(d) = &made {
            for m in &d.moments {
                let confidence = 0.4 + 0.1 * f32::from(m.strength.min(5));
                push(
                    moment_kind(&m.kind),
                    "video",
                    m.start,
                    m.end,
                    &m.what,
                    confidence,
                    format!("{} strength {}", m.kind, m.strength),
                );
            }
            for s in &d.shots {
                push(
                    "shot",
                    "video",
                    s.start,
                    s.end,
                    &s.what,
                    0.8,
                    format!("quality {}", s.quality),
                );
            }
        }
        if let Some(o) = &outline {
            for p in &o.parts {
                push("part", "text", p.start, p.end, &p.title, 0.7, String::new());
            }
            for m in &o.moments {
                push(
                    moment_kind(&m.kind),
                    "text",
                    m.start,
                    m.end,
                    &m.text,
                    0.6,
                    m.kind.clone(),
                );
            }
        }
        let signals = host.signals(&id);
        if let Some(s) = &signals {
            if made.as_ref().is_none_or(|d| d.shots.is_empty()) {
                let step = s.shots.len().div_ceil(MAX_SCENE_CHANGES).max(1);
                for t in s.shots.iter().step_by(step) {
                    push(
                        "scene_change",
                        "video",
                        *t,
                        *t,
                        "cut in the footage",
                        0.9,
                        String::new(),
                    );
                }
            }
            for b in &s.beats {
                push(
                    "music",
                    "audio",
                    b.start,
                    b.end,
                    &format!("steady beat {:.0} bpm", b.bpm),
                    0.8,
                    String::new(),
                );
            }
            for (at, db) in signals::loud_moments(&s.loudness, LOUD_MOMENTS) {
                let t = at as f64;
                push(
                    "sound",
                    "audio",
                    t,
                    t + 1.0,
                    &format!("loud peak {db:.0} dBFS"),
                    0.9,
                    String::new(),
                );
            }
        }
        if fresh {
            index.video_usd += made.as_ref().map_or(0.0, |d| d.usd);
        }
        index.media.push(MediaCard {
            id: id.clone(),
            name,
            kind: format!("{:?}", info.kind).to_lowercase(),
            duration: seconds(info.duration),
            width: info.width,
            height: info.height,
            speech: !words.is_empty(),
            language: transcript.as_ref().map(|t| t.language.clone()),
            summary: made
                .as_ref()
                .map(|d| d.summary.clone())
                .filter(|s| !s.is_empty())
                .or_else(|| outline.as_ref().map(|o| o.summary.clone()))
                .unwrap_or_default(),
            cuts: signals.map(|s| s.shots).unwrap_or_default(),
        });
        index.events.extend(events);
    }
    index
        .events
        .sort_by(|a, b| a.media.cmp(&b.media).then(a.start.total_cmp(&b.start)));
    for (n, e) in index.events.iter_mut().enumerate() {
        e.id = format!("e{}", n + 1);
    }
    index
}

/// L'index en texte pour le modèle : les médias, puis un événement par ligne.
pub fn render(index: &Index) -> String {
    let mut out = String::from("MEDIA\n");
    for m in &index.media {
        let _ = writeln!(
            out,
            "- `{}` ({}, {}, {:.1} s, {}x{}, {}{}){}",
            m.id,
            m.name,
            m.kind,
            m.duration,
            m.width,
            m.height,
            if m.speech { "speech" } else { "no speech" },
            m.language
                .as_deref()
                .map_or(String::new(), |l| format!(", {l}")),
            if m.summary.is_empty() {
                String::new()
            } else {
                format!(": {}", short(&m.summary))
            }
        );
    }
    out.push_str(
        "\nEVENTS (id media start-end seconds of the media, kind, confidence, quality, text)\n",
    );
    for e in &index.events {
        let _ = writeln!(
            out,
            "{} {} {:.2}-{:.2} {}/{} c{:.1}{} {}",
            e.id,
            e.media,
            e.start,
            e.end,
            e.modality,
            e.kind,
            e.confidence,
            if e.quality.is_empty() {
                String::new()
            } else {
                format!(" [{}]", e.quality)
            },
            e.text
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_event_text_is_shortened_on_a_character_boundary() {
        let text = "é".repeat(MAX_TEXT + 10);
        let s = short(&text);
        assert_eq!(s.chars().count(), MAX_TEXT + 1);
        assert!(s.ends_with('…'));
    }

    #[test]
    fn laughs_and_emotions_are_reactions_not_plain_moments() {
        assert_eq!(moment_kind("laugh"), "reaction");
        assert_eq!(moment_kind("emotion"), "reaction");
        assert_eq!(moment_kind("strong_line"), "moment");
    }
}
