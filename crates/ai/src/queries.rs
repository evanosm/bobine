//! Requêtes en lecture seule exposées à l'agent et au client MCP (knowledge/06, brique 3) :
//! résumé de la séquence, clips d'un intervalle, recherche de clips, mots du transcript
//! placés sur la timeline. Fonctions pures sur le projet : rien n'est modifié.
//!
//! Les temps sont donnés deux fois : en secondes (`*_s`, pour comprendre) et en flicks
//! (pour écrire les commandes, qui n'acceptent que des flicks).

use crate::transcript::Transcript;
use editor_core::Flicks;
use editor_core::ids::MediaId;
use editor_core::model::{Clip, ClipSource, MediaRange, Project, Sequence, TrackKind};
use serde::Serialize;
use serde_json::{Value, json};
use specta::Type;

/// Secondes arrondies au millième, pour un JSON lisible.
fn seconds(t: Flicks) -> f64 {
    (t.as_seconds_f64() * 1000.0).round() / 1000.0
}

/// Nom de fichier d'un média (sans le dossier), ou son id s'il est inconnu. Un clip texte
/// (V3) s'appelle par son texte.
fn media_name(project: &Project, clip: &Clip) -> String {
    let media = match &clip.source {
        ClipSource::Media { id } => id,
        ClipSource::Text(text) => {
            return format!("text: {}", text.text.chars().take(40).collect::<String>());
        }
        // Objet nul (0.5) : invisible, il sert de parent à d'autres clips.
        ClipSource::Null => return "null".to_owned(),
    };
    project
        .asset(media)
        .map(|a| {
            a.path
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or(&a.path)
                .to_string()
        })
        .unwrap_or_else(|| media.to_string())
}

fn clip_json(project: &Project, track: &str, clip: &Clip) -> Value {
    json!({
        "id": clip.id,
        "track": track,
        "name": media_name(project, clip),
        "media": clip.media(),
        // Texte (V3) : contenu et style, pour que l'agent puisse les modifier.
        "text": match &clip.source {
            ClipSource::Text(text) => serde_json::to_value(text).unwrap_or(Value::Null),
            _ => Value::Null,
        },
        "start_s": seconds(clip.timeline_start),
        "end_s": seconds(clip.end()),
        "start": clip.timeline_start,
        "duration": clip.duration,
        "source_in": clip.source_in,
        "enabled": clip.enabled,
        "link": clip.link,
        "props": clip.props,
    })
}

/// Nom d'un type de piste en JSON (`video`, `audio`).
pub fn track_kind_name(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Video => "video",
        TrackKind::Audio => "audio",
    }
}

/// Résumé compact de la séquence active : pistes, clips (id, nom, début, durée), médias.
/// Au-delà de `max_clips`, la liste est tronquée (taille du contexte bornée).
pub fn sequence_summary(project: &Project, max_clips: usize) -> Value {
    let Some(sequence) = project.active() else {
        return json!({"error": "no active sequence"});
    };
    let mut remaining = max_clips;
    let mut truncated = false;
    let tracks: Vec<Value> = sequence
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let clips: Vec<Value> = track
                .clips
                .iter()
                .filter(|_| {
                    // `filter` avec un compteur : on garde les `max_clips` premiers clips.
                    if remaining == 0 {
                        truncated = true;
                        return false;
                    }
                    remaining -= 1;
                    true
                })
                .map(|c| clip_json(project, &track.id.to_string(), c))
                .collect();
            json!({
                "id": track.id,
                "kind": track_kind_name(track.kind),
                "index": index,
                "name": track.name,
                "muted": track.muted,
                "locked": track.locked,
                // Table de mixage (V6) : volume, balance, rôle et ducking de la piste.
                "volume_db": track.volume_db,
                "pan": track.pan,
                "role": track.role,
                "ducking": track.ducking,
                "clips": clips,
                // Transitions sur les coupes (V4) : `from` finit là où `to` commence.
                "transitions": track.transitions.iter().map(|t| json!({
                    "id": t.id,
                    "from": t.from,
                    "to": t.to,
                    "kind": t.kind,
                    "duration": t.duration,
                    "duration_s": seconds(t.duration),
                    "direction": t.direction,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let media: Vec<Value> = project
        .media
        .iter()
        .map(|m| {
            json!({
                "id": m.id,
                "name": m.path.rsplit(['/', '\\']).next().unwrap_or(&m.path),
                "kind": m.info.as_ref().map(|i| i.kind),
                "duration_s": m.info.as_ref().map(|i| seconds(i.duration)),
                "duration": m.info.as_ref().map(|i| i.duration),
                "width": m.info.as_ref().map(|i| i.width),
                "height": m.info.as_ref().map(|i| i.height),
                "ranges": m.ranges.iter().map(range_json).collect::<Vec<_>>(),
            })
        })
        .collect();
    // Toutes les compositions du projet (V1) : l'agent peut en créer, en dupliquer, en changer.
    let sequences: Vec<Value> = project
        .sequences
        .iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "width": s.width,
                "height": s.height,
                "fps": format!("{}/{}", s.fps.num, s.fps.den),
                "active": s.id == project.active_sequence,
            })
        })
        .collect();
    json!({
        "sequences": sequences,
        "sequence": {
            "name": sequence.name,
            "width": sequence.width,
            "height": sequence.height,
            "fps": format!("{}/{}", sequence.fps.num, sequence.fps.den),
            "duration_s": seconds(sequence.duration()),
            "duration": sequence.duration(),
        },
        "tracks": tracks,
        "media": media,
        "truncated": truncated,
    })
}

/// Une plage marquée sur un média (favori, rejet, points I/O), en temps du média.
fn range_json(r: &MediaRange) -> Value {
    json!({
        "id": r.id,
        "kind": r.kind,
        "start_s": seconds(r.start),
        "end_s": seconds(r.end),
        "start": r.start,
        "end": r.end,
        "label": r.label,
    })
}

fn all_clips(sequence: &Sequence) -> impl Iterator<Item = (String, &Clip)> {
    sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter().map(move |c| (t.id.to_string(), c)))
}

/// Les clips qui chevauchent `[start, end[` (temps de timeline, en flicks).
pub fn clips_in_range(project: &Project, start: Flicks, end: Flicks) -> Value {
    let Some(sequence) = project.active() else {
        return json!([]);
    };
    let clips: Vec<Value> = all_clips(sequence)
        .filter(|(_, c)| c.timeline_start < end && c.end() > start)
        .map(|(track, c)| clip_json(project, &track, c))
        .collect();
    json!(clips)
}

/// Critères de `find_clips`, tous facultatifs (un critère absent ne filtre pas).
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ClipFilter {
    /// Morceau du nom du fichier source, sans tenir compte de la casse.
    pub name: Option<String>,
    pub track: Option<String>,
    pub media: Option<String>,
    pub enabled: Option<bool>,
    /// `video` ou `audio`.
    pub kind: Option<String>,
}

pub fn find_clips(project: &Project, filter: &ClipFilter) -> Value {
    let Some(sequence) = project.active() else {
        return json!([]);
    };
    let name = filter.name.as_ref().map(|n| n.to_lowercase());
    let clips: Vec<Value> = sequence
        .tracks
        .iter()
        .filter(|t| {
            filter
                .track
                .as_ref()
                .is_none_or(|id| t.id.to_string() == *id)
        })
        .filter(|t| {
            filter
                .kind
                .as_ref()
                .is_none_or(|k| k == track_kind_name(t.kind))
        })
        .flat_map(|t| t.clips.iter().map(move |c| (t.id.to_string(), c)))
        .filter(|(_, c)| {
            filter
                .media
                .as_ref()
                .is_none_or(|m| c.media().is_some_and(|id| id.0 == *m))
        })
        .filter(|(_, c)| filter.enabled.is_none_or(|e| c.enabled == e))
        .filter(|(_, c)| {
            name.as_ref()
                .is_none_or(|n| media_name(project, c).to_lowercase().contains(n))
        })
        .map(|(track, c)| clip_json(project, &track, c))
        .collect();
    json!(clips)
}

/// Les mots du transcript d'un média, avec leur position sur la timeline pour chaque clip
/// de ce média qui les montre (`timeline`, en flicks ; absent si le mot n'est pas monté).
pub fn transcript_on_timeline(project: &Project, media: &str, transcript: &Transcript) -> Value {
    let clips: Vec<&Clip> = project
        .active()
        .map(|s| {
            all_clips(s)
                .map(|(_, c)| c)
                .filter(|c| c.media().is_some_and(|id| id.0 == media))
                .collect()
        })
        .unwrap_or_default();
    let words: Vec<Value> = transcript
        .words()
        .iter()
        .map(|w| {
            let start = Flicks((w.start * editor_core::time::FLICKS_PER_SECOND as f64) as i64);
            let end = Flicks((w.end * editor_core::time::FLICKS_PER_SECOND as f64) as i64);
            // Sur la timeline : chaque clip qui couvre le mot entier.
            let placed: Vec<Value> = clips
                .iter()
                .filter(|c| {
                    let (from, to) = c.material_range();
                    start >= from && end <= to
                })
                .map(|c| {
                    // Média → timeline, selon la vitesse du clip (V4).
                    let at = c.timeline_start + c.local_at_source(start);
                    json!({
                        "clip": c.id,
                        "start": at,
                        "end": c.timeline_start + c.local_at_source(end),
                        "start_s": seconds(at),
                    })
                })
                .collect();
            json!({
                "text": w.text.trim(),
                "media_start_s": (w.start * 1000.0).round() / 1000.0,
                "media_end_s": (w.end * 1000.0).round() / 1000.0,
                "timeline": placed,
            })
        })
        .collect();
    json!({"language": transcript.language, "words": words})
}

/// Un passage trouvé dans un transcript, en temps du MÉDIA (pas de la timeline).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct TranscriptHit {
    pub media: MediaId,
    pub start: Flicks,
    pub end: Flicks,
    /// La phrase (segment) qui contient le passage.
    pub text: String,
}

/// Minuscules, sans accents ni ponctuation : « Prix, » et « prix » se trouvent pareil.
fn normalize(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' => 'i',
            'ô' | 'ö' | 'ó' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn flicks(seconds: f64) -> Flicks {
    Flicks((seconds * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
}

/// Cherche une phrase dans les transcripts de plusieurs médias (layout Dérush, outil de
/// l'agent). Un résultat par segment qui la contient ; le passage est resserré sur les mots
/// trouvés quand le transcript a l'horodatage au mot. `max` borne la réponse.
pub fn search_transcripts(
    transcripts: &[(MediaId, Transcript)],
    query: &str,
    max: usize,
) -> Vec<TranscriptHit> {
    let wanted = normalize(query);
    if wanted.is_empty() {
        return Vec::new();
    }
    let wanted_words: Vec<&str> = wanted.split(' ').collect();
    let n = wanted_words.len();
    let mut hits = Vec::new();
    for (media, transcript) in transcripts {
        for segment in &transcript.segments {
            if !normalize(&segment.text).contains(&wanted) {
                continue;
            }
            // Mots du segment, normalisés (un mot fait de ponctuation devient vide : retiré).
            let words: Vec<(String, f64, f64)> = segment
                .words
                .iter()
                .map(|w| (normalize(&w.text), w.start, w.end))
                .filter(|(text, _, _)| !text.is_empty())
                .collect();
            // `windows(n)` : chaque suite de n mots consécutifs. Le dernier mot cherché peut
            // n'être que le début d'un mot transcrit (on tape « pri », on trouve « prix »).
            let found = words.windows(n).find(|w| {
                w.iter()
                    .zip(&wanted_words)
                    .enumerate()
                    .all(|(i, (word, q))| {
                        if i + 1 == n {
                            word.0.starts_with(q)
                        } else {
                            word.0 == *q
                        }
                    })
            });
            let (start, end) = match found {
                Some(w) => (w[0].1, w[n - 1].2),
                None => (segment.start, segment.end),
            };
            hits.push(TranscriptHit {
                media: media.clone(),
                start: flicks(start.max(0.0)),
                // Jamais une plage vide : elle doit pouvoir devenir un favori.
                end: flicks(end.max(start + 0.1)),
                text: segment.text.trim().to_string(),
            });
            if hits.len() >= max {
                return hits;
            }
        }
    }
    hits
}

/// Version JSON pour l'agent : secondes et flicks, nom du fichier.
pub fn transcript_hits_json(project: &Project, hits: &[TranscriptHit]) -> Value {
    let hits: Vec<Value> = hits
        .iter()
        .map(|h| {
            let name = project.asset(&h.media).map(|a| {
                a.path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&a.path)
                    .to_string()
            });
            json!({
                "media": h.media,
                "name": name,
                "start_s": seconds(h.start),
                "end_s": seconds(h.end),
                "start": h.start,
                "end": h.end,
                "text": h.text,
            })
        })
        .collect();
    json!(hits)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use editor_core::command::{
        AddClip, Command, ImportMedia, ImportedAsset, Origin, SetMediaInfo,
    };
    use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId};
    use editor_core::model::{MediaInfo, MediaKind};
    use editor_core::{Rational, Transaction, apply_transaction};

    /// Un projet avec une vidéo de 10 s posée à 2 s sur la piste V1 (créée par `Project::new`).
    fn project() -> Project {
        let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let tx = Transaction {
            label: "setup".into(),
            origin: Origin::User,
            commands: vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: MediaId("m".into()),
                        path: "C:/rush/interview.mp4".into(),
                        fingerprint: "f".into(),
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: MediaId("m".into()),
                    info: MediaInfo {
                        kind: MediaKind::Video,
                        duration: Flicks::from_seconds(10),
                        width: 1920,
                        height: 1080,
                        fps: Rational::new_unchecked(25, 1),
                        audio_streams: 0,
                    },
                }),
                Command::AddClip(AddClip {
                    id: ClipId("c1".into()),
                    media: MediaId("m".into()),
                    track: TrackId("s.v1".into()),
                    at: Flicks::from_seconds(2),
                    source_in: None,
                    duration: None,
                    mode: None,
                }),
            ],
        };
        apply_transaction(&p, &tx).unwrap().project
    }

    #[test]
    fn summary_lists_clips_with_seconds_and_flicks() {
        let summary = sequence_summary(&project(), 100);
        let clip = &summary["tracks"][0]["clips"][0];
        assert_eq!(clip["id"], "c1");
        assert_eq!(clip["name"], "interview.mp4");
        assert_eq!(clip["start_s"], 2.0);
        assert_eq!(clip["start"], Flicks::from_seconds(2).0);
        assert_eq!(summary["truncated"], false);
    }

    #[test]
    fn summary_is_truncated_beyond_the_clip_budget() {
        let summary = sequence_summary(&project(), 0);
        assert_eq!(summary["truncated"], true);
        assert_eq!(summary["tracks"][0]["clips"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn range_query_returns_overlapping_clips_only() {
        let p = project();
        let hit = clips_in_range(&p, Flicks::from_seconds(11), Flicks::from_seconds(20));
        assert_eq!(hit.as_array().unwrap().len(), 1);
        let miss = clips_in_range(&p, Flicks::from_seconds(12), Flicks::from_seconds(20));
        assert_eq!(miss.as_array().unwrap().len(), 0);
    }

    #[test]
    fn find_clips_matches_name_case_insensitively() {
        let p = project();
        let filter = ClipFilter {
            name: Some("INTER".into()),
            ..ClipFilter::default()
        };
        assert_eq!(find_clips(&p, &filter).as_array().unwrap().len(), 1);
        let filter = ClipFilter {
            kind: Some("audio".into()),
            ..ClipFilter::default()
        };
        assert_eq!(find_clips(&p, &filter).as_array().unwrap().len(), 0);
    }

    fn interview_transcript() -> Transcript {
        use crate::transcript::{Segment, Word};
        let word = |text: &str, start: f64| Word {
            text: text.into(),
            start,
            end: start + 0.4,
            probability: 1.0,
        };
        Transcript {
            language: "fr".into(),
            model: "base".into(),
            segments: vec![
                Segment {
                    text: " Bonjour à tous.".into(),
                    start: 0.0,
                    end: 1.0,
                    words: vec![word("Bonjour", 0.0), word("à", 0.5), word("tous.", 0.7)],
                },
                Segment {
                    text: " Parlons du Prix, enfin.".into(),
                    start: 4.0,
                    end: 6.0,
                    words: vec![
                        word("Parlons", 4.0),
                        word("du", 4.5),
                        word("Prix,", 5.0),
                        word("enfin.", 5.5),
                    ],
                },
            ],
        }
    }

    #[test]
    fn a_phrase_is_found_in_every_transcript_ignoring_case_and_punctuation() {
        let list = vec![(MediaId("m".into()), interview_transcript())];
        let hits = search_transcripts(&list, "du prix", 10);
        assert_eq!(hits.len(), 1);
        // Resserré sur « du Prix, » : de 4,5 s à 5,4 s du média.
        assert_eq!(hits[0].start, flicks(4.5));
        assert_eq!(hits[0].end, flicks(5.4));
        assert_eq!(hits[0].text, "Parlons du Prix, enfin.");
    }

    #[test]
    fn accents_do_not_matter_and_an_empty_query_finds_nothing() {
        let list = vec![(MediaId("m".into()), interview_transcript())];
        assert_eq!(search_transcripts(&list, "A TOUS", 10).len(), 1);
        assert!(search_transcripts(&list, " ,", 10).is_empty());
        assert!(search_transcripts(&list, "budget", 10).is_empty());
    }

    #[test]
    fn the_summary_lists_sequences_and_media_ranges() {
        let summary = sequence_summary(&project(), 100);
        assert_eq!(summary["sequences"][0]["active"], true);
        assert_eq!(summary["media"][0]["ranges"].as_array().unwrap().len(), 0);
    }

    #[test]
    fn transcript_words_are_placed_on_the_timeline() {
        use crate::transcript::{Segment, Word};
        let word = |text: &str, start: f64| Word {
            text: text.into(),
            start,
            end: start + 0.5,
            probability: 1.0,
        };
        let transcript = Transcript {
            language: "fr".into(),
            model: "base".into(),
            segments: vec![Segment {
                text: "bon alors".into(),
                start: 1.0,
                end: 2.0,
                words: vec![word("bon", 1.0), word("alors", 20.0)],
            }],
        };
        let out = transcript_on_timeline(&project(), "m", &transcript);
        // « bon » à 1 s du média, clip posé à 2 s : 3 s sur la timeline.
        assert_eq!(out["words"][0]["timeline"][0]["start_s"], 3.0);
        // « alors » à 20 s : hors du média monté.
        assert_eq!(out["words"][1]["timeline"].as_array().unwrap().len(), 0);
    }
}
