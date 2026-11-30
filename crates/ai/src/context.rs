//! Références de contexte (V2, knowledge/12 « Sélection façon inspecteur des DevTools ») :
//! les éléments que l'utilisateur a pointés dans l'interface (puces dans le champ de l'agent).
//!
//! Chaque puce devient une référence TYPÉE (`ContextRef`), décrite au modèle par les requêtes
//! en lecture seule existantes : aucun nouveau droit, l'agent ne voit que ce que `queries`
//! lui donne déjà. Le type est extensible : transition ou effet
//! s'ajouteront comme nouvelles variantes avec leurs milestones (V3 à V6).

use crate::queries;
use editor_core::Flicks;
use editor_core::ids::{ClipId, MarkerId, MediaId, TrackId, TransitionId};
use editor_core::model::{Clip, ClipSource, Project, PropPath};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

/// Un élément pointé par l'utilisateur. `kind` (snake_case) sert d'étiquette en JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ContextRef {
    /// Un clip de la timeline.
    Clip { clip: ClipId },
    /// Une piste entière.
    Track { track: TrackId },
    /// Un keyframe d'une propriété d'un clip (`time` relatif au début du clip).
    Keyframe {
        clip: ClipId,
        prop: PropPath,
        time: Flicks,
    },
    /// Un marqueur de la règle.
    Marker { marker: MarkerId },
    /// Une plage de temps de la timeline (glisser sur la règle).
    Range { start: Flicks, end: Flicks },
    /// Le calque visible dans le viewer (un clip vidéo, choisi par position à l'image).
    Layer { clip: ClipId },
    /// Une propriété d'un clip dans l'Inspector (« l'échelle de ce clip »).
    Property { clip: ClipId, prop: PropPath },
    /// Un média du panneau Médias.
    Media { media: MediaId },
    /// Une transition posée sur une coupe (V4), pointée dans la timeline.
    Transition { transition: TransitionId },
}

/// Un instant ou une durée en images de la séquence active (l'unité de l'agent).
fn frames(project: &Project, t: Flicks) -> i64 {
    t.to_frame_nearest(queries::agent_fps(project))
}

/// Le clip `id` de la séquence active, avec l'id de sa piste.
pub(crate) fn find_clip<'a>(project: &'a Project, id: &ClipId) -> Option<(String, &'a Clip)> {
    project.active()?.tracks.iter().find_map(|t| {
        t.clips
            .iter()
            .find(|c| &c.id == id)
            .map(|c| (t.id.to_string(), c))
    })
}

/// La valeur (constante ou keyframes) d'une propriété d'un clip, en JSON.
fn prop_json(clip: &Clip, prop: &PropPath) -> Value {
    let p = &clip.props;
    let value = match prop {
        PropPath::VolumeDb => serde_json::to_value(&p.volume_db),
        PropPath::Opacity => serde_json::to_value(&p.opacity),
        PropPath::Position => serde_json::to_value(&p.transform.position),
        PropPath::Scale => serde_json::to_value(&p.transform.scale),
        PropPath::ScaleXy => serde_json::to_value(&p.transform.scale_xy),
        PropPath::Rotation => serde_json::to_value(&p.transform.rotation),
        PropPath::Anchor => serde_json::to_value(p.transform.anchor),
        PropPath::TextReveal => match &clip.source {
            ClipSource::Text(text) => serde_json::to_value(&text.reveal),
            _ => Ok(Value::Null),
        },
        PropPath::TextAnimator { animator, param } => match &clip.source {
            ClipSource::Text(text) => match text.animators.iter().find(|a| &a.id == animator) {
                Some(a) => match (a.number_anim(param), a.vec2_anim(param)) {
                    (Some(anim), _) => serde_json::to_value(anim),
                    (None, Some(anim)) => serde_json::to_value(anim),
                    (None, None) => Ok(Value::Null),
                },
                None => Ok(Value::Null),
            },
            _ => Ok(Value::Null),
        },
        PropPath::TextPathOffset => match &clip.source {
            ClipSource::Text(text) => text
                .path
                .as_ref()
                .map_or(Ok(Value::Null), |p| serde_json::to_value(&p.offset)),
            _ => Ok(Value::Null),
        },
        PropPath::Effect { effect, param } => p
            .effects
            .iter()
            .find(|e| &e.id == effect)
            .and_then(|e| e.params.get(param))
            .map_or(Ok(Value::Null), serde_json::to_value),
        // Formes et comportements (0.6) : lus par le cœur.
        other => Ok(editor_core::keyframes::anim_json(clip, other).unwrap_or(Value::Null)),
    };
    value.unwrap_or(Value::Null)
}

/// Décrit une référence avec les requêtes en lecture seule. `Err` : l'élément n'existe plus
/// (supprimé depuis qu'il a été pointé) ; le message part au modèle.
pub fn describe(project: &Project, reference: &ContextRef) -> Result<Value, String> {
    let missing = |what: &str| Err(format!("{what} no longer exists"));
    match reference {
        ContextRef::Clip { clip } | ContextRef::Layer { clip } => {
            let Some((track, c)) = find_clip(project, clip) else {
                return missing(&format!("clip `{clip}`"));
            };
            let found = queries::find_clips(
                project,
                &queries::ClipFilter {
                    track: Some(track),
                    ..Default::default()
                },
            );
            // `find_clips` décrit tous les clips de la piste : on garde le bon.
            let described = found
                .as_array()
                .and_then(|list| list.iter().find(|v| v["id"] == json!(c.id)).cloned())
                .unwrap_or(Value::Null);
            let what = if matches!(reference, ContextRef::Layer { .. }) {
                "the layer under the pointer in the viewer"
            } else {
                "a clip"
            };
            Ok(json!({"what": what, "clip": described}))
        }
        ContextRef::Track { track } => {
            let Some(t) = project
                .active()
                .and_then(|s| s.tracks.iter().find(|t| &t.id == track))
            else {
                return missing(&format!("track `{track}`"));
            };
            Ok(json!({
                "what": "a whole track",
                "track": {
                    "id": t.id,
                    "name": t.name,
                    "kind": t.kind,
                    "muted": t.muted,
                    "volume_db": t.volume_db,
                    "pan": t.pan,
                    "role": t.role,
                    "ducking": t.ducking,
                    "locked": t.locked,
                    "clips": t.clips.iter().map(|c| c.id.to_string()).collect::<Vec<_>>(),
                },
            }))
        }
        ContextRef::Keyframe { clip, prop, time } => {
            let Some((_, c)) = find_clip(project, clip) else {
                return missing(&format!("clip `{clip}`"));
            };
            Ok(json!({
                "what": "a keyframe (time relative to the clip start)",
                "clip": clip,
                "prop": prop,
                "time": time,
                "time_f": frames(project, *time),
                "timeline_f": frames(project, c.timeline_start + *time),
                "property": prop_json(c, prop),
            }))
        }
        ContextRef::Marker { marker } => {
            let Some(m) = project
                .active()
                .and_then(|s| s.markers.iter().find(|m| &m.id == marker))
            else {
                return missing(&format!("marker `{marker}`"));
            };
            Ok(json!({
                "what": "a marker",
                "marker": m,
                "time_f": frames(project, m.time),
                "dur_f": frames(project, m.duration),
            }))
        }
        ContextRef::Range { start, end } => Ok(json!({
            "what": "a timeline range",
            "start_f": frames(project, *start),
            "end_f": frames(project, *end),
            "clips": queries::clips_in_range(project, *start, *end),
        })),
        ContextRef::Property { clip, prop } => {
            let Some((_, c)) = find_clip(project, clip) else {
                return missing(&format!("clip `{clip}`"));
            };
            Ok(json!({
                "what": "a clip property shown in the Inspector",
                "clip": clip,
                "prop": prop,
                "value": prop_json(c, prop),
            }))
        }
        ContextRef::Transition { transition } => {
            let found = project.active().and_then(|s| {
                s.tracks.iter().find_map(|t| {
                    t.transitions
                        .iter()
                        .find(|x| &x.id == transition)
                        .map(|x| (t.id.clone(), x.clone()))
                })
            });
            let Some((track, t)) = found else {
                return missing(&format!("transition `{transition}`"));
            };
            let cut = find_clip(project, &t.to).map(|(_, c)| c.timeline_start);
            Ok(json!({
                "what": "a transition on the cut between two clips (change it with SetTransitionParams, remove it with RemoveTransition)",
                "transition": t,
                "track": track,
                "cut_f": cut.map(|t| frames(project, t)),
                "dur_f": frames(project, t.duration),
            }))
        }
        ContextRef::Media { media } => {
            let Some(asset) = project.asset(media) else {
                return missing(&format!("media `{media}`"));
            };
            Ok(json!({
                "what": "an imported media (rush)",
                "media": media,
                "name": asset.path.rsplit(['/', '\\']).next().unwrap_or(&asset.path),
                "dur_f": asset.info.as_ref().map(|i| frames(project, i.duration)),
                "ranges": asset.ranges,
            }))
        }
    }
}

/// Toutes les références décrites, pour le contexte envoyé au modèle.
pub fn describe_all(project: &Project, references: &[ContextRef]) -> Value {
    let described: Vec<Value> = references
        .iter()
        .map(|r| match describe(project, r) {
            Ok(description) => json!({"ref": r, "description": description}),
            Err(error) => json!({"ref": r, "error": error}),
        })
        .collect();
    Value::Array(described)
}

/// Ce que regarde une requête en lecture seule (le curseur « Bobine » le désigne, V2).
pub fn query_targets(name: &str, input: &Value, project: &Project) -> Vec<ContextRef> {
    // `<key>_f` en images de la séquence, ou `<key>_s` en secondes (clients plus anciens).
    let flicks = |key: &str| {
        if let Some(frame) = input.get(format!("{key}_f")).and_then(Value::as_i64) {
            return Some(Flicks::from_frame(frame, queries::agent_fps(project)));
        }
        input
            .get(format!("{key}_s"))
            .and_then(Value::as_f64)
            .map(|s| Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64))
    };
    match name {
        "get_clips_in_range" => match (flicks("start"), flicks("end")) {
            (Some(start), Some(end)) => vec![ContextRef::Range { start, end }],
            _ => Vec::new(),
        },
        "get_silences" => input
            .get("clips")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|id| ContextRef::Clip {
                clip: ClipId(id.to_string()),
            })
            .collect(),
        // Le transcript d'un média : le curseur va sur le premier clip qui le montre.
        "get_transcript" => {
            let media = input.get("media").and_then(Value::as_str).unwrap_or("");
            project
                .active()
                .and_then(|s| {
                    s.tracks
                        .iter()
                        .flat_map(|t| t.clips.iter())
                        .find(|c| c.media().is_some_and(|id| id.0 == media))
                })
                .map(|c| vec![ContextRef::Clip { clip: c.id.clone() }])
                .unwrap_or_else(|| {
                    vec![ContextRef::Media {
                        media: MediaId(media.to_string()),
                    }]
                })
        }
        // Un média regardé : le curseur va sur lui dans le panneau Médias.
        "look_media" => input
            .get("media")
            .and_then(Value::as_str)
            .map(|media| {
                vec![ContextRef::Media {
                    media: MediaId(media.to_string()),
                }]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn references_serialize_with_a_snake_case_kind_tag() {
        let r = ContextRef::Keyframe {
            clip: ClipId("c".into()),
            prop: PropPath::Scale,
            time: Flicks(5),
        };
        assert_eq!(
            serde_json::to_value(&r).unwrap(),
            json!({"kind": "keyframe", "clip": "c", "prop": "scale", "time": 5})
        );
    }

    #[test]
    fn range_queries_point_the_cursor_at_the_range() {
        let project = Project::new(
            editor_core::ids::ProjectId("p".into()),
            editor_core::ids::SequenceId("s".into()),
        );
        let targets = query_targets(
            "get_clips_in_range",
            &json!({"start_s": 1.0, "end_s": 2.0}),
            &project,
        );
        assert_eq!(
            targets,
            vec![ContextRef::Range {
                start: Flicks::from_seconds(1),
                end: Flicks::from_seconds(2)
            }]
        );
    }
}
