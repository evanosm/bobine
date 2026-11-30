//! Suivi d'une zone (`apply_preset` `track`) : la zone donnée en fractions du cadre est convertie
//! en fractions de l'image du média, suivie par l'hôte (ici simulé : aucune image), puis devient
//! un objet nul animé sur une piste « Suivi » tout en haut, auquel on lie ce qu'on veut.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_ai::agent::{self, AgentHost, UiContext};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::track::{End, RATE, Region, Request, Track, TrackPoint, VERSION};
use editor_ai::transcript::Transcript;
use editor_core::command::Command;
use editor_core::editor::Editor;
use editor_core::ids::{ClipId, ProjectId, SequenceId};
use editor_core::model::{Animatable, Clip, ClipSource, Project};
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use serde_json::json;
use std::cell::RefCell;

fn seconds(s: i64) -> i64 {
    s * 705_600_000
}

/// Séquence 1920 × 1080 à 30 i/s, un clip de 10 s d'un média 3840 × 2160, pris à 5 s du média,
/// agrandi `scale` fois.
fn project(scale: f32) -> Project {
    let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
    let commands = vec![
        json!({"type": "SetSequenceSettings", "width": 1920, "height": 1080,
            "fps": {"num": 30, "den": 1}, "auto_settings": false}),
        json!({"type": "ImportMedia", "assets": [{"id": "road", "path": "C:/rushes/road.mp4",
            "fingerprint": "road"}]}),
        json!({"type": "SetMediaInfo", "media": "road", "info": {"kind": "video",
            "duration": seconds(60), "width": 3840, "height": 2160,
            "fps": {"num": 30, "den": 1}, "audio_streams": 0}}),
        json!({"type": "AddClip", "id": "road1", "media": "road", "track": "s.v1", "at": 0,
            "source_in": seconds(5), "duration": seconds(10)}),
        json!({"type": "SetClipProp", "clip": "road1", "prop": "scale", "value": scale}),
    ];
    let tx = Transaction {
        label: "setup".into(),
        origin: Origin::User,
        commands: commands
            .into_iter()
            .map(|c| serde_json::from_value::<Command>(c).unwrap())
            .collect(),
    };
    apply_transaction(&p, &tx).unwrap().project
}

/// Hôte de test : la zone avance de 1 % de la largeur du média par image analysée, de 2 s avant
/// l'instant demandé à 3 s après, et grandit de 1 % par image.
struct Host {
    project: Project,
    asked: RefCell<Option<Request>>,
    after: End,
}

impl AgentHost for Host {
    fn project(&self) -> Project {
        self.project.clone()
    }
    fn ui_context(&self) -> UiContext {
        UiContext::default()
    }
    fn transcript(&self, _media: &str) -> Option<Transcript> {
        None
    }
    fn silences(&self, _clips: &[ClipId], _p: &SilenceParams) -> Result<SilencePlan, String> {
        Err("no audio analysis in tests".into())
    }
    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults("fr")
    }
    fn track_region(&self, media: &str, request: &Request) -> Result<Track, String> {
        assert_eq!(media, "road");
        *self.asked.borrow_mut() = Some(*request);
        let step = (705_600_000.0 / RATE) as i64;
        let r = request.region;
        let points = (-20..=30)
            .map(|n| TrackPoint {
                x: (r.x + 0.01 * f64::from(n)) as f32,
                y: r.y as f32,
                w: (r.w * (1.0 + 0.01 * f64::from(n))) as f32,
                h: r.h as f32,
                score: 0.9,
            })
            .collect();
        Ok(Track {
            version: VERSION,
            rate: RATE,
            start: request.at - 20 * step,
            points,
            before: End::Lost,
            after: self.after,
        })
    }
}

fn host(scale: f32) -> Host {
    Host {
        project: project(scale),
        asked: RefCell::new(None),
        after: End::LeftFrame,
    }
}

fn clip<'a>(project: &'a Project, id: &str) -> &'a Clip {
    project
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
        .unwrap()
}

/// La zone : 10 % × 10 % du cadre, centrée en (0,6 ; 0,5), à l'image 120 (4 s).
fn ask() -> serde_json::Value {
    json!({"label": "Suivre la plaque", "preset": "track", "clips": ["road1"], "at_f": [120],
        "layout": {"region": [0.55, 0.45, 0.1, 0.1]}})
}

#[test]
fn the_region_of_the_frame_is_converted_to_the_picture_of_the_media() {
    let h = host(2.0);
    agent::propose_any_preset(&h, &ask(), "ai-1").unwrap();
    let asked = h.asked.borrow().unwrap();
    // 4 s du clip = 9 s du média ; clip agrandi 2 fois : 10 % du cadre = 5 % de l'image, et
    // 0,1 de la largeur à droite du centre du cadre = 0,05 de l'image.
    assert_eq!(asked.at, seconds(9));
    assert_eq!((asked.from, asked.to), (seconds(5), seconds(15) - 1));
    let Region { x, y, w, h } = asked.region;
    assert!((x - 0.55).abs() < 1e-4 && (y - 0.5).abs() < 1e-4, "{x} {y}");
    assert!(
        (w - 0.05).abs() < 1e-4 && (h - 0.05).abs() < 1e-4,
        "{w} {h}"
    );
}

#[test]
fn the_tracked_region_becomes_an_animated_null_on_top_of_the_clip() {
    let h = host(1.0);
    let (valid, text) = agent::propose_any_preset(&h, &ask(), "ai-1").unwrap();
    assert!(text.contains("null `ai-1-null`"), "{text}");
    assert!(text.contains("before: lost"), "{text}");
    assert!(text.contains("after: the region left the frame"), "{text}");
    let mut editor = Editor::new(h.project.clone());
    editor.dispatch(&valid.transaction).unwrap();
    let after = editor.project().clone();
    let sequence = after.active().unwrap();
    // La piste du nul est tout en haut.
    assert_eq!(sequence.tracks[0].clips[0].id.0, "ai-1-null");
    let null = clip(&after, "ai-1-null");
    assert!(matches!(null.source, ClipSource::Null));
    // Suivi de 2 s avant à 3 s après l'image 120 : images 60 à 211.
    assert_eq!(null.timeline_start, Flicks::from_frame(60, sequence.fps));
    let Animatable::Keyframed(position) = &null.props.transform.position else {
        panic!("the null moves")
    };
    // Mouvement droit : deux keyframes suffisent, linéaires (ni ressort ni rebond).
    assert_eq!(position.len(), 2, "{position:?}");
    assert!(
        position
            .iter()
            .all(|k| matches!(k.easing, editor_core::model::Easing::Linear))
    );
    // À l'image 120 : le centre de la zone, 0,1 de la largeur à droite du centre du cadre.
    let local = Flicks::from_frame(60, sequence.fps);
    let at = null.props.transform.position.value_at(local);
    assert!((at.x - 192.0).abs() < 1.0 && at.y.abs() < 1.0, "{at:?}");
    // Échelle 1 à l'instant donné, plus grande ensuite.
    let scale = &null.props.transform.scale;
    assert!((scale.value_at(local) - 1.0).abs() < 0.01);
    assert!(scale.value_at(null.duration) > 1.2);
}

#[test]
fn a_layer_parented_to_the_null_follows_the_region() {
    let h = host(1.0);
    let (valid, _) = agent::propose_any_preset(&h, &ask(), "ai-1").unwrap();
    let mut editor = Editor::new(h.project.clone());
    editor.dispatch(&valid.transaction).unwrap();
    let link: Vec<Command> = [
        json!({"type": "AddTrack", "id": "t", "kind": "video", "index": 0}),
        json!({"type": "AddTextClip", "id": "label", "track": "t",
            "at": Flicks::from_frame(60, editor_core::Rational { num: 30, den: 1 }).0,
            "duration": seconds(2), "text": "Ici"}),
        json!({"type": "SetParent", "clips": ["label"], "parent": "ai-1-null",
            "at": Flicks::from_frame(120, editor_core::Rational { num: 30, den: 1 }).0}),
    ]
    .into_iter()
    .map(|c| serde_json::from_value(c).unwrap())
    .collect();
    editor
        .dispatch(&Transaction {
            label: "lier".into(),
            origin: Origin::User,
            commands: link,
        })
        .unwrap();
    let after = editor.project().clone();
    let sequence = after.active().unwrap();
    let label = clip(&after, "label");
    let frame = |f: i64| {
        editor_core::parenting::chain_at(sequence, label, Flicks::from_frame(f, sequence.fps))
    };
    // Le texte avance avec la zone : 1 % de 3840 px ajusté à 0,5 = 19,2 px par image analysée.
    let moved = frame(90).offset.x - frame(60).offset.x;
    assert!((moved - 192.0).abs() < 3.0, "{moved}");
}

#[test]
fn a_region_outside_the_clip_or_malformed_is_refused() {
    let h = host(1.0);
    let mut far = ask();
    far["at_f"] = json!([400]);
    let err = agent::propose_any_preset(&h, &far, "ai-1").unwrap_err();
    assert!(err.contains("outside clip"), "{err}");
    let mut bad = ask();
    bad["layout"] = json!({"region": [0.1, 0.1, 2.0]});
    let err = agent::propose_any_preset(&h, &bad, "ai-1").unwrap_err();
    assert!(err.contains("layout.region"), "{err}");
}
