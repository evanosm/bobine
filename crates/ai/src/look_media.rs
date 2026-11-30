//! `look_media` (2026-12-01) : images d'un média du projet tel qu'il est dans le fichier, qu'il
//! soit sur la timeline ou seulement dans le panneau Médias (« regarde mes rushs », « lequel est
//! le mieux éclairé »). `look_sequence` ne montre que le montage.
//!
//! Ici : la lecture de la demande (média, instants en images du MÉDIA comme `dur_f` et le
//! transcript, taille) et le texte qui accompagne les images. Le décodage est fait par l'hôte
//! (`AgentHost::render_media`) : ce crate ne produit aucun pixel.

use crate::llm::{ToolDef, ToolImage};
use crate::look::{MAX_IMAGES, frames_in, requested_frames, requested_size, timecode};
use crate::queries::agent_fps;
use editor_core::Flicks;
use editor_core::ids::MediaId;
use editor_core::model::{MediaAsset, MediaKind, Project};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const LOOK_MEDIA: &str = "look_media";
/// Instants pris d'office dans une vidéo quand aucun n'est demandé (un aperçu du rush).
const OVERVIEW_IMAGES: i64 = 4;

/// Une demande validée : le média, les instants à décoder et la taille.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaLookRequest {
    pub media: MediaAsset,
    /// Images du média à la cadence de la séquence active (`[0]` pour une image fixe).
    pub frames: Vec<i64>,
    /// Instant de chaque image dans le média (zéro pour une image fixe).
    pub times: Vec<Flicks>,
    /// Plus grand côté de chaque image, en pixels (jamais plus que le média).
    pub size: u32,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: LOOK_MEDIA.into(),
        description: format!(
            "Pictures of a project media file itself (Media panel, on the timeline or not), not \
            the edit. Up to {MAX_IMAGES} instants in `frames` (media frames, like `dur_f`) or \
            `timecodes`; none = {OVERVIEW_IMAGES} spread over a video. A still image gives one \
            picture; audio none. `size` as in `look_sequence`."
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "media": {"type": "string"},
                "frames": {"type": "array", "items": {"type": "integer"}},
                "timecodes": {"type": "array", "items": {"type": "string"}},
                "size": {"type": "integer"}
            },
            "required": ["media"]
        }),
    }
}

/// Lit et borne la demande. `Err` : message pour le modèle (que corriger).
pub fn parse(project: &Project, input: &Value) -> Result<MediaLookRequest, String> {
    let id = input
        .get("media")
        .and_then(Value::as_str)
        .ok_or("give `media`: a media id from `media` in the editor state")?;
    let media = project
        .asset(&MediaId(id.to_string()))
        .ok_or_else(|| format!("unknown media `{id}`: use an id from `media` in the editor state"))?
        .clone();
    let info = media
        .info
        .clone()
        .ok_or_else(|| format!("media `{id}` is still being analysed: try again in a moment"))?;
    let longest = info.width.max(info.height).max(1);
    match info.kind {
        MediaKind::Audio => Err(format!(
            "media `{id}` is an audio file: it has no picture to see. Use `get_outline` or \
            `get_transcript` to know what it contains."
        )),
        // Une image fixe (SVG compris) n'a qu'une image : les instants demandés sont ignorés.
        MediaKind::Image => Ok(MediaLookRequest {
            size: requested_size(input, 1, longest),
            media,
            frames: vec![0],
            times: vec![Flicks::ZERO],
        }),
        MediaKind::Video => {
            let fps = agent_fps(project);
            let count = frames_in(info.duration, fps);
            if count == 0 {
                return Err(format!("media `{id}` has no picture"));
            }
            let mut frames = requested_frames(input, fps)?;
            if frames.is_empty() {
                // Aperçu : le milieu de quatre parts égales du rush.
                let n = OVERVIEW_IMAGES.min(count);
                frames = (0..n).map(|i| (2 * i + 1) * count / (2 * n)).collect();
            }
            if let Some(outside) = frames.iter().find(|f| !(0..count).contains(*f)) {
                return Err(format!(
                    "frame {outside} is outside the media: frames go from 0 to {} ({} to {})",
                    count - 1,
                    timecode(0, fps),
                    timecode(count - 1, fps)
                ));
            }
            let times = frames.iter().map(|f| Flicks::from_frame(*f, fps)).collect();
            Ok(MediaLookRequest {
                size: requested_size(input, frames.len(), longest),
                media,
                frames,
                times,
            })
        }
    }
}

/// Le texte qui accompagne les images : de quoi relier chaque image à son instant du média.
pub fn describe(project: &Project, request: &MediaLookRequest, images: &[ToolImage]) -> Value {
    let fps = agent_fps(project);
    let still = request
        .media
        .info
        .as_ref()
        .is_some_and(|i| i.kind == MediaKind::Image);
    let described: Vec<Value> = request
        .frames
        .iter()
        .zip(images)
        .map(|(frame, image)| {
            if still {
                json!({"width": image.width, "height": image.height})
            } else {
                json!({
                    "frame": frame,
                    "timecode": timecode(*frame, fps),
                    "width": image.width,
                    "height": image.height,
                })
            }
        })
        .collect();
    let name = request
        .media
        .path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(&request.media.path);
    json!({
        "media": request.media.id,
        "name": name,
        "images": described,
        "note": if still {
            "A still image: one picture (transparent areas shown in grey)."
        } else {
            "Pictures of the media file itself, not of the edit, in this order."
        },
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::look::DEFAULT_SHEET_SIZE;
    use editor_core::command::{ImportMedia, ImportedAsset, SetMediaInfo};
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::MediaInfo;
    use editor_core::{Command, Origin, Rational, Transaction, apply_transaction};

    /// Un projet à 30 i/s (séquence par défaut) avec une vidéo de 10 s (`clip`), une image (`logo`) et un son (`music`),
    /// aucun sur la timeline.
    fn project() -> Project {
        let p = Project::new(ProjectId::new("p"), SequenceId::new("s"));
        let media = [
            ("clip", "/rushs/plan 1.mov", MediaKind::Video, 1080, 1920),
            ("logo", "/marque/logo.png", MediaKind::Image, 400, 200),
            ("music", "/sons/musique.mp3", MediaKind::Audio, 0, 0),
        ];
        let mut commands = Vec::new();
        for (id, path, kind, width, height) in media {
            commands.push(Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId(id.into()),
                    path: path.into(),
                    fingerprint: id.into(),
                }],
            }));
            commands.push(Command::SetMediaInfo(SetMediaInfo {
                media: MediaId(id.into()),
                info: MediaInfo {
                    kind,
                    duration: Flicks::from_seconds(10),
                    width,
                    height,
                    fps: Rational::new_unchecked(25, 1),
                    audio_streams: 1,
                },
            }));
        }
        let tx = Transaction {
            label: "setup".into(),
            origin: Origin::User,
            commands,
        };
        apply_transaction(&p, &tx).unwrap().project
    }

    #[test]
    fn a_media_off_the_timeline_is_seen_at_the_asked_media_frames() {
        let request = parse(
            &project(),
            &json!({"media": "clip", "frames": [0, 150], "timecodes": ["00:00:09:29"]}),
        )
        .unwrap();
        assert_eq!(request.media.id, MediaId("clip".into()));
        assert_eq!(request.frames, [0, 150, 299]);
        assert_eq!(request.times[1], Flicks::from_seconds(5));
        assert_eq!(request.size, DEFAULT_SHEET_SIZE);
    }

    #[test]
    fn without_instants_a_video_is_seen_at_four_spread_frames() {
        let request = parse(&project(), &json!({"media": "clip"})).unwrap();
        assert_eq!(request.frames, [37, 112, 187, 262]);
    }

    #[test]
    fn a_still_image_gives_one_picture_never_larger_than_the_file() {
        let request = parse(
            &project(),
            &json!({"media": "logo", "frames": [3, 4], "size": 1536}),
        )
        .unwrap();
        assert_eq!(request.frames, [0]);
        assert_eq!(request.times, [Flicks::ZERO]);
        assert_eq!(request.size, 400);
    }

    #[test]
    fn an_audio_file_or_an_unknown_id_is_refused_with_what_to_do() {
        let error = parse(&project(), &json!({"media": "music"})).unwrap_err();
        assert!(
            error.contains("audio") && error.contains("get_transcript"),
            "{error}"
        );
        let error = parse(&project(), &json!({"media": "nope"})).unwrap_err();
        assert!(error.contains("unknown media"), "{error}");
        assert!(parse(&project(), &json!({})).is_err());
    }

    #[test]
    fn instants_outside_the_media_or_too_many_are_refused() {
        let error = parse(&project(), &json!({"media": "clip", "frames": [300]})).unwrap_err();
        assert!(error.contains("from 0 to 299"), "{error}");
        let too_many = json!({"media": "clip", "frames": [0, 1, 2, 3, 4, 5, 6]});
        assert!(parse(&project(), &too_many).is_err());
    }

    #[test]
    fn the_description_names_the_file_and_the_timecode_of_each_picture() {
        let project = project();
        let request = parse(&project, &json!({"media": "clip", "frames": [60]})).unwrap();
        let images = [ToolImage::jpeg(432, 768, &[0xFF, 0xD8])];
        let text = describe(&project, &request, &images);
        assert_eq!(text["name"], "plan 1.mov");
        assert_eq!(text["images"][0]["timecode"], "00:00:02:00");
        assert_eq!(text["images"][0]["height"], 768);
    }
}
