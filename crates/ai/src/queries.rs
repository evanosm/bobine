//! Requêtes en lecture seule exposées à l'agent et au client MCP (knowledge/06, brique 3) :
//! résumé de la séquence, clips d'un intervalle, recherche de clips, phrases du transcript
//! placées sur la timeline. Fonctions pures sur le projet : rien n'est modifié.
//!
//! Format compact (perception-v1 §6.1 et §6.2) : JSON sans espaces ni valeurs par défaut, et
//! TOUS les temps en numéros d'image à la cadence de la séquence active (`*_f`). Un LLM se
//! trompe sur des flicks à 12 chiffres, pas sur un entier ; il les réécrit `"125f"` dans ses
//! commandes (`commands::decode` les convertit exactement). Les propriétés d'un clip (`props`,
//! keyframes compris) gardent les unités du modèle (flicks).

use crate::transcript::Transcript;
use editor_core::ids::MediaId;
use editor_core::model::{Clip, ClipProps, ClipSource, MediaRange, Project, Sequence, TrackKind};
use editor_core::{Flicks, Rational};
use serde::Serialize;
use serde_json::{Value, json};
use specta::Type;

/// Cadence de la séquence active : l'unité de tous les temps rendus à l'agent.
pub fn agent_fps(project: &Project) -> Rational {
    project
        .active()
        .map_or(Rational::new_unchecked(25, 1), |s| s.fps)
}

/// Un instant ou une durée en images (arrondi à l'image la plus proche).
fn frames(t: Flicks, fps: Rational) -> i64 {
    t.to_frame_nearest(fps)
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
        // 0.6 : forme (son type), caméra, calque d'effets.
        ClipSource::Shape(shape) => {
            let kind = serde_json::to_value(&shape.geometry)
                .ok()
                .and_then(|g| g.get("kind").and_then(Value::as_str).map(str::to_owned))
                .unwrap_or_default();
            return format!("shape: {kind}");
        }
        ClipSource::Camera => return "camera".to_owned(),
        ClipSource::Adjustment => return "effect layer".to_owned(),
        // 0.6-G : groupe, rangé ou non.
        ClipSource::Group(group) if group.layout.is_some() => {
            return "auto layout group".to_owned();
        }
        ClipSource::Group(_) => return "group".to_owned(),
    };
    project
        .asset(media)
        .map(|a| file_name(&a.path))
        .unwrap_or_else(|| media.to_string())
}

fn file_name(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// Ce qui diffère de `default`, ou `None` si rien ne diffère. Descend dans les objets, sauf
/// ceux qui portent un `type` (valeur animée, vitesse…) : ils restent entiers pour garder leur
/// sens.
fn changed(value: &Value, default: &Value) -> Option<Value> {
    match (value, default) {
        (Value::Object(map), Value::Object(base)) if !map.contains_key("type") => {
            let kept: serde_json::Map<String, Value> = map
                .iter()
                .filter_map(|(key, v)| {
                    let diff = match base.get(key) {
                        Some(b) => changed(v, b),
                        None if v.is_null() => None,
                        None => Some(v.clone()),
                    };
                    diff.map(|d| (key.clone(), d))
                })
                .collect();
            (!kept.is_empty()).then_some(Value::Object(kept))
        }
        _ => (value != default).then(|| value.clone()),
    }
}

/// Un clip en JSON compact : début et fin (exclue) en images de la séquence, point d'entrée
/// dans le média s'il n'est pas 0, et seulement les propriétés changées.
fn clip_json(project: &Project, track: &str, clip: &Clip) -> Value {
    let fps = agent_fps(project);
    let mut out = json!({
        "id": clip.id,
        "track": track,
        "name": media_name(project, clip),
        "start_f": frames(clip.timeline_start, fps),
        "end_f": frames(clip.end(), fps),
    });
    if let Some(media) = clip.media() {
        out["media"] = json!(media);
    }
    if clip.source_in != Flicks::ZERO {
        out["in_f"] = json!(frames(clip.source_in, fps));
    }
    if !clip.enabled {
        out["enabled"] = json!(false);
    }
    if let Some(link) = &clip.link {
        out["link"] = json!(link);
    }
    // Texte (V3) : contenu et style, pour que l'agent puisse les modifier.
    if let ClipSource::Text(text) = &clip.source {
        out["text"] = serde_json::to_value(text).unwrap_or(Value::Null);
    }
    let props = serde_json::to_value(&clip.props).unwrap_or(Value::Null);
    let defaults = serde_json::to_value(ClipProps::default()).unwrap_or(Value::Null);
    if let Some(props) = changed(&props, &defaults) {
        out["props"] = props;
    }
    out
}

/// Nom d'un type de piste en JSON (`video`, `audio`).
pub fn track_kind_name(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Video => "video",
        TrackKind::Audio => "audio",
    }
}

/// Résumé compact de la séquence active : pistes, clips (id, nom, images), médias. Au-delà de
/// `max_clips`, la liste est tronquée (taille du contexte bornée).
pub fn sequence_summary(project: &Project, max_clips: usize) -> Value {
    let Some(sequence) = project.active() else {
        return json!({"error": "no active sequence"});
    };
    let fps = sequence.fps;
    let mut remaining = max_clips;
    let mut truncated = false;
    let tracks: Vec<Value> = sequence
        .tracks
        .iter()
        .map(|track| {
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
            let mut out = json!({
                "id": track.id,
                "kind": track_kind_name(track.kind),
                "name": track.name,
                "clips": clips,
            });
            // Table de mixage (V6) : seulement ce qui n'est pas réglé par défaut.
            if track.muted {
                out["muted"] = json!(true);
            }
            if track.solo {
                out["solo"] = json!(true);
            }
            if track.locked {
                out["locked"] = json!(true);
            }
            if track.volume_db != 0.0 {
                out["volume_db"] = json!(track.volume_db);
            }
            if track.pan != 0.0 {
                out["pan"] = json!(track.pan);
            }
            if let Some(role) = serde_json::to_value(track.role)
                .ok()
                .filter(|r| r != "unset")
            {
                out["role"] = role;
            }
            if !track.ducking.is_default() {
                out["ducking"] = json!({
                    "enabled": track.ducking.enabled,
                    "amount_db": track.ducking.amount_db,
                });
            }
            // Transitions sur les coupes (V4) : `from` finit là où `to` commence.
            if !track.transitions.is_empty() {
                out["transitions"] = track
                    .transitions
                    .iter()
                    .map(|t| {
                        json!({
                            "id": t.id,
                            "from": t.from,
                            "to": t.to,
                            "kind": t.kind,
                            "dur_f": frames(t.duration, fps),
                            "direction": t.direction,
                        })
                    })
                    .collect();
            }
            out
        })
        .collect();
    let media: Vec<Value> = project
        .media
        .iter()
        .map(|m| {
            let mut out = json!({"id": m.id, "name": file_name(&m.path)});
            if let Some(info) = &m.info {
                out["kind"] = json!(info.kind);
                out["dur_f"] = json!(frames(info.duration, fps));
                if info.width > 0 {
                    out["size"] = json!(format!("{}x{}", info.width, info.height));
                }
            }
            if !m.ranges.is_empty() {
                out["ranges"] = m.ranges.iter().map(|r| range_json(r, fps)).collect();
            }
            out
        })
        .collect();
    let mut out = json!({
        "sequence": {
            "id": sequence.id,
            "name": sequence.name,
            "size": format!("{}x{}", sequence.width, sequence.height),
            "fps": format!("{}/{}", fps.num, fps.den),
            "end_f": frames(sequence.duration(), fps),
        },
        "tracks": tracks,
        "media": media,
    });
    // Toutes les compositions du projet (V1), s'il y en a plusieurs : l'agent peut en créer,
    // en dupliquer, en changer.
    if project.sequences.len() > 1 {
        out["sequences"] = project
            .sequences
            .iter()
            .map(|s| {
                json!({
                    "id": s.id,
                    "name": s.name,
                    "size": format!("{}x{}", s.width, s.height),
                    "fps": format!("{}/{}", s.fps.num, s.fps.den),
                    "active": s.id == project.active_sequence,
                })
            })
            .collect();
    }
    if truncated {
        out["truncated"] = json!(true);
    }
    out
}

/// Une plage marquée sur un média (favori, rejet, points I/O), en temps du média.
fn range_json(r: &MediaRange, fps: Rational) -> Value {
    let mut out = json!({
        "id": r.id,
        "kind": r.kind,
        "start_f": frames(r.start, fps),
        "end_f": frames(r.end, fps),
    });
    if !r.label.is_empty() {
        out["label"] = json!(r.label);
    }
    out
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

/// Secondes du transcript → flicks.
fn flicks(seconds: f64) -> Flicks {
    Flicks((seconds * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
}

/// Le transcript d'un média, phrase par phrase : texte, plage dans le MÉDIA (`media_f`) et, pour
/// chaque clip qui en montre une partie (un seul par groupe de clips liés), la plage sur la
/// TIMELINE (`on`). Avec `words`, les mots de chaque phrase `[texte, début, fin]` en images de
/// la timeline sur le premier clip de `on` (en images du média si la phrase n'est pas montée).
pub fn transcript_on_timeline(
    project: &Project,
    media: &str,
    transcript: &Transcript,
    words: bool,
) -> Value {
    let fps = agent_fps(project);
    let mut clips: Vec<&Clip> = Vec::new();
    if let Some(sequence) = project.active() {
        for (_, clip) in all_clips(sequence) {
            let shows_media = clip.media().is_some_and(|id| id.0 == media);
            // Un représentant par groupe lié : le son lié montre les mêmes phrases.
            let linked_known = clip.link.is_some() && clips.iter().any(|c| c.link == clip.link);
            if shows_media && !linked_known {
                clips.push(clip);
            }
        }
    }
    // Média → timeline, selon la vitesse du clip (V4).
    let on_timeline = |clip: &Clip, at: Flicks| clip.timeline_start + clip.local_at_source(at);
    // Un segment sans mots horodatés (import ancien) compte comme un seul mot.
    let words_said =
        crate::transcript::without_sound_tags(transcript.segments.iter().flat_map(|s| {
            match s.words.is_empty() {
                true => vec![crate::transcript::Word {
                    text: s.text.clone(),
                    start: s.start,
                    end: s.end,
                    probability: 1.0,
                }],
                false => s.words.clone(),
            }
        }));
    let sentences: Vec<Value> = crate::transcript::sentences(&words_said)
        .into_iter()
        .map(|sentence| {
            let (Some(first_word), Some(last_word)) = (sentence.first(), sentence.last()) else {
                return Value::Null;
            };
            let (start, end) = (flicks(first_word.start), flicks(last_word.end));
            let text = sentence
                .iter()
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            let placed: Vec<(&Clip, Flicks, Flicks)> = clips
                .iter()
                .filter_map(|c| {
                    let (from, to) = c.material_range();
                    let (a, b) = (start.max(from), end.min(to));
                    (b > a).then(|| (*c, on_timeline(c, a), on_timeline(c, b)))
                })
                .collect();
            let mut out = json!({
                "text": text,
                "media_f": [frames(start, fps), frames(end, fps)],
            });
            if !placed.is_empty() {
                out["on"] = placed
                    .iter()
                    .map(|(c, a, b)| json!({"clip": c.id, "f": [frames(*a, fps), frames(*b, fps)]}))
                    .collect();
            }
            if words {
                let first = placed.first().map(|(c, _, _)| *c);
                out["words"] = sentence
                    .iter()
                    .map(|w| {
                        let (a, b) = (flicks(w.start), flicks(w.end));
                        let (a, b) = match first {
                            Some(c) => (on_timeline(c, a), on_timeline(c, b)),
                            None => (a, b),
                        };
                        json!([w.text.trim(), frames(a, fps), frames(b, fps)])
                    })
                    .collect();
            }
            out
        })
        .collect();
    json!({"language": transcript.language, "sentences": sentences})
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

/// Version JSON pour l'agent : plage dans le MÉDIA en images de la séquence, nom du fichier.
pub fn transcript_hits_json(project: &Project, hits: &[TranscriptHit]) -> Value {
    let fps = agent_fps(project);
    let hits: Vec<Value> = hits
        .iter()
        .map(|h| {
            json!({
                "media": h.media,
                "name": project.asset(&h.media).map(|a| file_name(&a.path)),
                "media_f": [frames(h.start, fps), frames(h.end, fps)],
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
    fn summary_lists_clips_in_sequence_frames_without_default_values() {
        let summary = sequence_summary(&project(), 100);
        assert_eq!(summary["sequence"]["fps"], "25/1");
        let clip = &summary["tracks"][0]["clips"][0];
        assert_eq!(
            clip,
            &json!({"id": "c1", "track": "s.v1", "name": "interview.mp4", "media": "m",
                "start_f": 50, "end_f": 300})
        );
        assert!(summary.get("truncated").is_none());
    }

    #[test]
    fn only_the_changed_clip_properties_are_listed() {
        let mut p = project();
        let tx = Transaction {
            label: "x".into(),
            origin: Origin::User,
            commands: vec![
                serde_json::from_value(json!({"type": "SetClipProp", "clip": "c1",
                    "prop": "scale", "value": 1.5}))
                .unwrap(),
            ],
        };
        p = apply_transaction(&p, &tx).unwrap().project;
        let summary = sequence_summary(&p, 100);
        assert_eq!(
            summary["tracks"][0]["clips"][0]["props"],
            json!({"transform": {"scale": {"type": "static", "value": 1.5}}})
        );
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
    fn the_summary_lists_the_media_and_the_other_sequences_only_when_there_are_some() {
        let summary = sequence_summary(&project(), 100);
        assert!(summary.get("sequences").is_none());
        assert_eq!(
            summary["media"][0],
            json!({"id": "m", "name": "interview.mp4", "kind": "video", "dur_f": 250,
                "size": "1920x1080"})
        );
    }

    #[test]
    fn the_transcript_comes_by_sentence_placed_on_the_timeline_with_words_on_request() {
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
            segments: vec![
                Segment {
                    text: " bon alors".into(),
                    start: 1.0,
                    end: 2.0,
                    words: vec![word("bon", 1.0), word("alors", 1.4)],
                },
                Segment {
                    text: " plus tard".into(),
                    start: 20.0,
                    end: 21.0,
                    words: vec![word("plus", 20.0)],
                },
            ],
        };
        let out = transcript_on_timeline(&project(), "m", &transcript, false);
        // Du premier mot (1 s du média) à la fin du dernier (1,9 s) ; clip posé à 2 s.
        assert_eq!(
            out["sentences"][0],
            json!({"text": "bon alors", "media_f": [25, 48], "on": [{"clip": "c1", "f": [75, 98]}]})
        );
        // À 20 s : hors du média monté, pas de `on`.
        assert!(out["sentences"][1].get("on").is_none());
        let with_words = transcript_on_timeline(&project(), "m", &transcript, true);
        assert_eq!(
            with_words["sentences"][0]["words"][1],
            json!(["alors", 85, 98])
        );
    }
}
