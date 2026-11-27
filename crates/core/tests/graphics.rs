//! Clips texte et forme (V3, knowledge/12) : commandes, annulation, invariants, rendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::graphics::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::*;
use editor_core::{CommandError, Editor};
use pretty_assertions::assert_eq;

fn add_text(id: &str, at: i64, text: &str) -> Command {
    Command::AddTextClip(AddTextClip {
        id: ClipId::new(id),
        track: TrackId::new(VIDEO_TRACK),
        at: s(at),
        duration: Some(s(3)),
        text: text.into(),
        style: None,
        position: None,
        mode: None,
    })
}

fn text_of(e: &Editor, id: &str) -> TextSource {
    let clip = clip_of(e, id);
    match clip.source {
        ClipSource::Text(text) => *text,
        other => panic!("pas un texte : {other:?}"),
    }
}

fn clip_of(e: &Editor, id: &str) -> Clip {
    e.project()
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id.0 == id)
        .unwrap()
        .clone()
}

#[test]
fn a_text_clip_is_added_with_the_default_style_and_undone_in_one_step() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 1, "Bonjour")])).unwrap();
    let text = text_of(&e, "t");
    assert_eq!(text.text, "Bonjour");
    assert_eq!(text.style, TextStyle::default());
    assert_eq!(clip_of(&e, "t").duration, s(3));
    e.undo().unwrap();
    assert!(e.project().active().unwrap().tracks[0].clips.is_empty());
}

#[test]
fn a_text_clip_takes_the_style_changes_and_position_it_is_given() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("t"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: None,
        text: "Titre".into(),
        style: Some(TextStylePatch {
            font_family: Some("Anton".into()),
            uppercase: Some(true),
            ..Default::default()
        }),
        position: Some(Vec2 { x: 0.0, y: -400.0 }),
        mode: None,
    })]))
    .unwrap();
    let clip = clip_of(&e, "t");
    let text = text_of(&e, "t");
    assert_eq!(text.style.font_family, "Anton");
    assert!(text.style.uppercase);
    assert_eq!(text.style.font_size, TextStyle::default().font_size);
    assert_eq!(
        clip.props.transform.position,
        Animatable::Static(Vec2 { x: 0.0, y: -400.0 })
    );
    // Durée par défaut : celle d'une image fixe (5 s).
    assert_eq!(clip.duration, s(5));
}

#[test]
fn a_text_clip_goes_on_a_video_track_only() {
    let mut e = editor();
    let err = e
        .dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
            id: ClipId::new("t"),
            track: TrackId::new(AUDIO_TRACK),
            at: s(0),
            duration: None,
            text: "x".into(),
            style: None,
            position: None,
            mode: None,
        })]))
        .unwrap_err();
    assert!(matches!(err, CommandError::WrongTrackKind { .. }));
}

#[test]
fn a_text_clip_cannot_overlap_another_clip_unless_asked_to() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("v", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    assert!(e.dispatch(&tx(vec![add_text("t", 2, "x")])).is_err());
    // En écrasement, la vidéo est coupée pour laisser la place au texte.
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("t"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(2),
        duration: Some(s(3)),
        text: "x".into(),
        style: None,
        position: None,
        mode: Some(EditMode::Overwrite),
    })]))
    .unwrap();
    assert_eq!(clip_of(&e, "t").timeline_start, s(2));
    assert_eq!(clip_of(&e, "v").duration, s(2));
}

#[test]
fn editing_the_text_keeps_its_style_and_is_undoable() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "Bonjour")])).unwrap();
    e.dispatch(&tx(vec![Command::SetTextStyle(SetTextStyle {
        clips: vec![ClipId::new("t")],
        style: TextStylePatch {
            stroke: Some(StrokeStyle {
                enabled: true,
                color: "#000000".into(),
                width: 8.0,
            }),
            ..Default::default()
        },
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SetTextContent(SetTextContent {
        clip: ClipId::new("t"),
        text: "Bonsoir".into(),
    })]))
    .unwrap();
    let text = text_of(&e, "t");
    assert_eq!(text.text, "Bonsoir");
    assert!(text.style.stroke.enabled);
    e.undo().unwrap();
    assert_eq!(text_of(&e, "t").text, "Bonjour");
    e.undo().unwrap();
    assert!(!text_of(&e, "t").style.stroke.enabled);
}

#[test]
fn an_invalid_color_or_size_is_refused_with_an_explanation() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "x")])).unwrap();
    let err = e
        .dispatch(&tx(vec![Command::SetTextStyle(SetTextStyle {
            clips: vec![ClipId::new("t")],
            style: TextStylePatch {
                fill: Some(Paint::Solid {
                    color: "yellow".into(),
                }),
                ..Default::default()
            },
        })]))
        .unwrap_err();
    assert!(err.to_string().contains("#RRGGBB"), "{err}");
    let err = e
        .dispatch(&tx(vec![Command::SetTextStyle(SetTextStyle {
            clips: vec![ClipId::new("t")],
            style: TextStylePatch {
                font_size: Some(-3.0),
                ..Default::default()
            },
        })]))
        .unwrap_err();
    assert!(err.to_string().contains("font_size"), "{err}");
    // Rien n'a changé.
    assert_eq!(text_of(&e, "t").style, TextStyle::default());
}

#[test]
fn text_commands_refuse_a_clip_that_is_not_a_text() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("v", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    let err = e
        .dispatch(&tx(vec![Command::SetTextContent(SetTextContent {
            clip: ClipId::new("v"),
            text: "x".into(),
        })]))
        .unwrap_err();
    assert!(matches!(err, CommandError::WrongClipKind { .. }));
    let err = e
        .dispatch(&tx(vec![Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("v"),
            prop: PropPath::TextReveal,
            time: s(0),
            value: PropValue::Number(0.0),
            easing: None,
        })]))
        .unwrap_err();
    assert!(matches!(err, CommandError::WrongClipKind { .. }));
}

#[test]
fn a_typewriter_is_two_normal_keyframes_on_text_reveal() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "un deux trois quatre")]))
        .unwrap();
    let key = |time, value| {
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("t"),
            prop: PropPath::TextReveal,
            time,
            value: PropValue::Number(value),
            easing: None,
        })
    };
    e.dispatch(&tx(vec![key(s(0), 0.0), key(s(2), 1.0)]))
        .unwrap();
    let seq = e.project().active().unwrap();
    let reveal_at = |t| match &video_layers_at(seq, t)[0].content {
        LayerContent::Text { reveal, .. } => *reveal,
        _ => panic!(),
    };
    assert_eq!(reveal_at(s(0)), 0.0);
    assert!((reveal_at(s(1)) - 0.5).abs() < 1e-6);
    assert_eq!(reveal_at(s(2)), 1.0);
    // Mot par mot : à mi-parcours, 2 mots sur 4.
    assert_eq!(unit_progress(reveal_at(s(1)), 4), vec![1.0, 1.0, 0.0, 0.0]);
}

#[test]
fn splitting_a_revealing_text_keeps_the_reveal_on_both_sides() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "a b")])).unwrap();
    e.dispatch(&tx(vec![
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("t"),
            prop: PropPath::TextReveal,
            time: s(0),
            value: PropValue::Number(0.0),
            easing: None,
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("t"),
            prop: PropPath::TextReveal,
            time: s(2),
            value: PropValue::Number(1.0),
            easing: None,
        }),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("t"),
        at: s(1),
        new_id: ClipId::new("t2"),
    })]))
    .unwrap();
    let right = text_of(&e, "t2");
    assert!((right.reveal.value_at(s(0)) - 0.5).abs() < 1e-6);
    assert_eq!(right.reveal.value_at(s(1)), 1.0);
}

#[test]
fn a_text_is_a_layer_without_media_and_without_sound() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "x")])).unwrap();
    let seq = e.project().active().unwrap();
    assert!(matches!(
        video_layers_at(seq, s(1))[0].content,
        LayerContent::Text { .. }
    ));
    assert!(audio_sources_at(seq, s(1)).is_empty());
}

#[test]
fn going_vertical_scales_a_title_with_the_frame() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("t"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: None,
        text: "x".into(),
        style: None,
        position: Some(Vec2 { x: 400.0, y: 0.0 }),
        mode: None,
    })]))
    .unwrap();
    // 1920×1080 → 1080×1920, « Ajuster » : l'ancien cadre est réduit d'un facteur 1080/1920.
    e.dispatch(&tx(vec![Command::SetSequenceSettings(
        SetSequenceSettings {
            width: Some(1080),
            height: Some(1920),
            fps: None,
            auto_settings: None,
            conform: Some(ConformStrategy::Fit),
            micro_fades: None,
        },
    )]))
    .unwrap();
    let t = clip_of(&e, "t").props.transform;
    let f = 1080.0 / 1920.0;
    assert!((t.scale.value_at(s(0)) - f).abs() < 1e-5);
    assert!((t.position.value_at(s(0)).x - 400.0 * f).abs() < 1e-3);
}

#[test]
fn a_text_project_survives_a_json_round_trip() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "Été 🎉")])).unwrap();
    let json = serde_json::to_string(e.project()).unwrap();
    assert!(json.contains(r#""type":"text""#), "{json}");
    let back: Project = serde_json::from_str(&json).unwrap();
    assert_eq!(&back, e.project());
    // Les clips de médias gardent leur forme JSON d'avant V3.
    let media = serde_json::to_string(&ClipSource::Media {
        id: MediaId::new("m1"),
    })
    .unwrap();
    assert_eq!(media, r#"{"type":"media","id":"m1"}"#);
}

#[test]
fn a_project_saved_before_v3_loads_without_fonts() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("v", INTERVIEW, VIDEO_TRACK, s(0))]))
        .unwrap();
    let mut json: serde_json::Value = serde_json::to_value(e.project()).unwrap();
    // Un fichier d'avant V3 n'a pas de champ `fonts`.
    json.as_object_mut().unwrap().remove("fonts");
    let back: Project = serde_json::from_value(json).unwrap();
    assert_eq!(&back, e.project());
}

// ---------------------------------------------------------------------------------------
// 0.3 : animateurs de texte et texte sur un tracé
// ---------------------------------------------------------------------------------------

use editor_core::text_animators::PathPoint;
use editor_core::text_animators::{TextAnimator, TextPath};

fn animator_key(id: &str, param: &str, time: i64, value: f32) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("t"),
        prop: PropPath::TextAnimator {
            animator: id.into(),
            param: param.into(),
        },
        time: s(time),
        value: PropValue::Number(value),
        easing: None,
    })
}

#[test]
fn text_animators_are_set_keyframed_and_undone() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "un deux")])).unwrap();
    e.dispatch(&tx(vec![Command::SetTextAnimators(SetTextAnimators {
        clip: ClipId::new("t"),
        animators: vec![TextAnimator::new("a1")],
    })]))
    .unwrap();
    e.dispatch(&tx(vec![
        animator_key("a1", "offset", 0, -100.0),
        animator_key("a1", "offset", 2, 100.0),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    match &video_layers_at(seq, s(1))[0].content {
        LayerContent::Text { animators, .. } => {
            assert_eq!(animators.len(), 1);
            assert!(animators[0].offset.abs() < 1e-3);
        }
        _ => panic!(),
    }
    // Une keyframe hors bornes et un animateur inconnu sont refusés.
    assert!(
        e.dispatch(&tx(vec![animator_key("a1", "opacity", 0, 3.0)]))
            .is_err()
    );
    assert!(
        e.dispatch(&tx(vec![animator_key("zz", "offset", 0, 0.0)]))
            .is_err()
    );
    e.undo().unwrap();
    e.undo().unwrap();
    assert!(text_of(&e, "t").animators.is_empty());
}

#[test]
fn splitting_an_animated_text_cuts_its_animator_keyframes() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "a b")])).unwrap();
    e.dispatch(&tx(vec![Command::SetTextAnimators(SetTextAnimators {
        clip: ClipId::new("t"),
        animators: vec![TextAnimator::new("a1")],
    })]))
    .unwrap();
    e.dispatch(&tx(vec![
        animator_key("a1", "start", 0, 0.0),
        animator_key("a1", "start", 2, 100.0),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("t"),
        at: s(1),
        new_id: ClipId::new("t2"),
    })]))
    .unwrap();
    let right = text_of(&e, "t2");
    assert_eq!(right.animators[0].id, "a1");
    assert!((right.animators[0].start.value_at(s(0)) - 50.0).abs() < 1e-3);
}

#[test]
fn a_text_path_is_set_animated_and_removed() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "arc")])).unwrap();
    let point = |x: f32| PathPoint {
        position: Animatable::Static(Vec2 { x, y: 0.0 }),
        in_handle: Animatable::Static(Vec2::ZERO),
        out_handle: Animatable::Static(Vec2::ZERO),
    };
    let offset = Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new("t"),
        prop: PropPath::TextPathOffset,
        time: s(1),
        value: PropValue::Number(40.0),
        easing: None,
    });
    // Pas de tracé : pas de décalage le long du tracé.
    assert!(e.dispatch(&tx(vec![offset.clone()])).is_err());
    e.dispatch(&tx(vec![Command::SetTextPath(SetTextPath {
        clip: ClipId::new("t"),
        path: Some(TextPath {
            points: vec![point(-200.0), point(200.0)],
            closed: false,
            offset: Animatable::Static(0.0),
        }),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![offset])).unwrap();
    assert!(text_of(&e, "t").path.is_some());
    // Un seul point : refusé.
    assert!(
        e.dispatch(&tx(vec![Command::SetTextPath(SetTextPath {
            clip: ClipId::new("t"),
            path: Some(TextPath {
                points: vec![point(0.0)],
                closed: false,
                offset: Animatable::Static(0.0),
            }),
        })]))
        .is_err()
    );
    e.dispatch(&tx(vec![Command::SetTextPath(SetTextPath {
        clip: ClipId::new("t"),
        path: None,
    })]))
    .unwrap();
    assert!(text_of(&e, "t").path.is_none());
}

#[test]
fn a_text_saved_before_animators_loads_without_them() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_text("t", 0, "Titre")])).unwrap();
    let mut json: serde_json::Value = serde_json::to_value(e.project()).unwrap();
    let text = &mut json["sequences"][0]["tracks"][0]["clips"][0]["source"];
    let object = text.as_object_mut().unwrap();
    object.remove("animators");
    object.remove("path");
    let style = object.get_mut("style").unwrap().as_object_mut().unwrap();
    style.remove("extra_strokes");
    style.remove("extra_shadows");
    let back: Project = serde_json::from_value(json).unwrap();
    assert_eq!(&back, e.project());
}
