//! Fondation de la 0.6 (lot 0.6-0) : formes, tracé de Bézier, comportements, caméra 2D,
//! calques d'effets, effets de piste, médias vectoriels, format 8.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::behaviors::BehaviorKind;
use editor_core::camera;
use editor_core::clip_effects::EffectKind;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::path::{BezierPath, BezierPoint};
use editor_core::persist::{PersistError, load_project, save_project};
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource, ShapeStroke, TrimPath};
use editor_core::svg::VectorInfo;
use editor_core::{CommandError, Editor, Flicks};
use std::collections::BTreeMap;

fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

fn add_track(id: &str, index: Option<u32>) -> Command {
    Command::AddTrack(AddTrack {
        id: TrackId::new(id),
        kind: TrackKind::Video,
        index,
        name: None,
    })
}

fn square(side: f32) -> BezierPath {
    let h = side / 2.0;
    BezierPath {
        points: vec![
            BezierPoint::corner(-h, -h),
            BezierPoint::corner(h, -h),
            BezierPoint::corner(h, h),
            BezierPoint::corner(-h, h),
        ],
        closed: true,
    }
}

fn shape(geometry: ShapeGeometry) -> ShapeSource {
    ShapeSource {
        geometry,
        fill: Some(ShapePaint::Solid {
            color: "#E5484D".into(),
        }),
        stroke: Some(ShapeStroke {
            paint: ShapePaint::Solid {
                color: "#FFFFFF".into(),
            },
            width: Animatable::Static(4.0),
            join: Default::default(),
            cap: Default::default(),
        }),
        trim: TrimPath::default(),
    }
}

fn add_shape(id: &str, track: &str, geometry: ShapeGeometry) -> Command {
    Command::AddShape(AddShape {
        id: ClipId::new(id),
        track: TrackId::new(track),
        at: s(0),
        duration: Some(s(10)),
        shape: shape(geometry),
        position: None,
        mode: None,
    })
}

fn path_shape(id: &str, track: &str) -> Command {
    add_shape(
        id,
        track,
        ShapeGeometry::Path {
            path: Animatable::Static(square(100.0)),
        },
    )
}

fn set_path(clip: &str, path: BezierPath, time: Option<Flicks>) -> Command {
    Command::SetShapePath(SetShapePath {
        clip: ClipId::new(clip),
        path,
        time,
        easing: None,
    })
}

fn key(clip: &str, prop: PropPath, time: Flicks, value: PropValue) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new(clip),
        prop,
        time,
        value,
        easing: None,
    })
}

/// Interview sur V1 ; caméra sur une piste tout en haut ; une forme et un calque d'effets sur V2.
fn scene() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_track("cam", Some(0)),
        add_track("v2", None),
        add_track("v3", None),
        add_track("v4", None),
        Command::AddCamera(AddCamera {
            id: ClipId::new("camera"),
            track: TrackId::new("cam"),
            at: s(0),
            duration: Some(s(10)),
        }),
        add_shape(
            "rect",
            "v2",
            ShapeGeometry::Rectangle {
                size: Animatable::Static(vec2(200.0, 100.0)),
                corner_radius: Animatable::Static(12.0),
            },
        ),
        Command::AddAdjustmentLayer(AddAdjustmentLayer {
            id: ClipId::new("adj"),
            track: TrackId::new("v3"),
            at: s(0),
            duration: Some(s(5)),
            mode: None,
        }),
    ]))
    .unwrap();
    e
}

fn rejects(e: &mut Editor, commands: Vec<Command>) -> CommandError {
    let before = e.project().clone();
    let error = e.dispatch(&tx(commands)).unwrap_err();
    assert_eq!(
        e.project(),
        &before,
        "a refused transaction changes nothing"
    );
    error
}

fn temp_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join(format!("motion-design-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.json")
}

/// Enregistre la scène, modifie son JSON par `edit`, puis tente de la rouvrir.
fn load_tampered(
    e: &Editor,
    name: &str,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<Project, PersistError> {
    let mut value = serde_json::to_value(e.project()).unwrap();
    edit(&mut value);
    let path = temp_file(name);
    std::fs::write(&path, value.to_string()).unwrap();
    load_project(&path)
}

/// Le JSON du clip `id` (première séquence), pour le modifier à la main.
fn clip_json<'a>(root: &'a mut serde_json::Value, id: &str) -> &'a mut serde_json::Value {
    root["sequences"][0]["tracks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|t| t["clips"].as_array_mut().unwrap().iter_mut())
        .find(|c| c["id"] == id)
        .unwrap()
}

// ---------------------------------------------------------------------------------------
// Format 8
// ---------------------------------------------------------------------------------------

#[test]
fn a_format_7_project_opens_at_the_current_format_without_loss() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::AddNull(AddNull {
            id: ClipId::new("n"),
            track: TrackId::new(VIDEO_TRACK),
            at: s(10),
            duration: Some(s(2)),
        }),
        Command::AddEffect(AddEffect {
            clips: vec![ClipId::new("c1")],
            effect: EffectId::new("fx"),
            kind: EffectKind::Vignette,
            preset: None,
            index: None,
        }),
    ]))
    .unwrap();
    let loaded = load_tampered(&e, "v7", |v| v["format_version"] = 7.into()).unwrap();
    assert_eq!(loaded.format_version, FORMAT_VERSION);
    assert_eq!(&loaded, e.project());
}

#[test]
fn a_project_with_every_0_6_domain_reopens_identical() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("b1"),
            kind: BehaviorKind::Wiggle,
            params: BTreeMap::from([("amplitude".to_owned(), 8.0)]),
        }),
        Command::SetCameraLink(SetCameraLink {
            clips: vec![ClipId::new("c1")],
            screen_fixed: None,
            depth: Some(2.0),
        }),
        Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new(VIDEO_TRACK),
            effect: EffectId::new("tfx"),
            kind: EffectKind::Color,
            preset: None,
            index: None,
        }),
        Command::AddEffect(AddEffect {
            clips: vec![ClipId::new("adj")],
            effect: EffectId::new("blur"),
            kind: EffectKind::GaussianBlur,
            preset: None,
            index: None,
        }),
        key("rect", PropPath::TrimEnd, s(0), PropValue::Number(0.0)),
        key("rect", PropPath::TrimEnd, s(2), PropValue::Number(1.0)),
        Command::SetMediaVector(SetMediaVector {
            media: MediaId::new(LOGO),
            vector: VectorInfo {
                nodes: 40,
                group_depth: 3,
                layers: 2,
            },
        }),
    ]))
    .unwrap();
    let path = temp_file("roundtrip");
    save_project(&path, e.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), e.project());
}

#[test]
fn a_project_of_the_avant_refresh_tag_loses_its_old_shapes_cameras_and_adjustment_layers() {
    // Format 4 (tag `avant-refresh`) : importé sans ses anciennes formes, caméras et calques de
    // réglage (signalés), jamais relus comme ceux de la 0.6.
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/projet-v4-complet.json");
    let (project, removed) = editor_core::persist::load_project_reporting(&path).unwrap();
    assert_eq!(project.format_version, FORMAT_VERSION);
    assert!(!removed.is_empty());
    let leftovers = project
        .sequences
        .iter()
        .flat_map(|s| s.tracks.iter())
        .flat_map(|t| t.clips.iter())
        .filter(|c| {
            matches!(
                c.source,
                ClipSource::Shape(_) | ClipSource::Camera | ClipSource::Adjustment
            )
        })
        .count();
    assert_eq!(leftovers, 0);
}

// ---------------------------------------------------------------------------------------
// Tracé et formes
// ---------------------------------------------------------------------------------------

#[test]
fn a_path_keyframe_with_another_point_count_is_refused_explicitly() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_track("v2", None),
        path_shape("p", "v2"),
        set_path("p", square(100.0), Some(s(0))),
        set_path("p", square(300.0), Some(s(2))),
    ]))
    .unwrap();
    let mut triangle = square(100.0);
    triangle.points.pop();
    let error = rejects(&mut e, vec![set_path("p", triangle, Some(s(4)))]);
    assert!(
        error.to_string().contains("same number of points"),
        "{error}"
    );
}

#[test]
fn a_received_project_with_a_morphing_path_of_another_point_count_is_refused() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_track("v2", None),
        path_shape("p", "v2"),
        set_path("p", square(100.0), Some(s(0))),
        set_path("p", square(300.0), Some(s(2))),
    ]))
    .unwrap();
    let result = load_tampered(&e, "morph", |v| {
        let keys = clip_json(v, "p")["source"]["geometry"]["path"]["value"]
            .as_array_mut()
            .unwrap();
        keys[1]["value"]["points"].as_array_mut().unwrap().pop();
    });
    assert!(result.is_err());
}

#[test]
fn shape_values_animate_with_the_ordinary_keyframe_commands() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        key("rect", PropPath::TrimEnd, s(0), PropValue::Number(0.0)),
        key("rect", PropPath::TrimEnd, s(2), PropValue::Number(1.0)),
        key(
            "rect",
            PropPath::ShapeSize,
            s(1),
            PropValue::Vec2(vec2(400.0, 100.0)),
        ),
        key("rect", PropPath::StrokeWidth, s(1), PropValue::Number(10.0)),
    ]))
    .unwrap();
    let ClipSource::Shape(rect) = &clip(&e, "rect").source else {
        panic!("forme attendue");
    };
    assert_eq!(rect.trim.end.value_at(s(1)), 0.5);
    let frame = editor_core::shapes::shape_at(rect, s(1));
    assert_eq!(frame.stroke.unwrap().width, 10.0);
}

#[test]
fn shape_props_are_refused_where_they_do_not_apply() {
    let mut e = scene();
    // Un rectangle n'a pas de rayon intérieur ; une vidéo n'a pas de trim path ; un tracé passe
    // par `SetShapePath` ; un trim au-delà de 1 est hors bornes.
    rejects(
        &mut e,
        vec![key(
            "rect",
            PropPath::InnerRadius,
            s(0),
            PropValue::Number(1.0),
        )],
    );
    rejects(
        &mut e,
        vec![key("c1", PropPath::TrimEnd, s(0), PropValue::Number(1.0))],
    );
    rejects(
        &mut e,
        vec![key(
            "rect",
            PropPath::ShapePath,
            s(0),
            PropValue::Number(1.0),
        )],
    );
    rejects(
        &mut e,
        vec![key("rect", PropPath::TrimEnd, s(0), PropValue::Number(1.5))],
    );
}

#[test]
fn an_invalid_shape_is_refused() {
    let mut e = scene();
    rejects(
        &mut e,
        vec![Command::SetShape(SetShape {
            clip: ClipId::new("rect"),
            shape: shape(ShapeGeometry::Star {
                points: 1,
                radius: Animatable::Static(10.0),
                inner_radius: Animatable::Static(5.0),
            }),
        })],
    );
    rejects(&mut e, vec![set_path("rect", square(10.0), None)]);
}

#[test]
fn splitting_a_shape_clip_keeps_its_animation_on_both_sides() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        key("rect", PropPath::TrimEnd, s(0), PropValue::Number(0.0)),
        key("rect", PropPath::TrimEnd, s(4), PropValue::Number(1.0)),
        Command::SplitClip(SplitClip {
            clip: ClipId::new("rect"),
            at: s(2),
            new_id: ClipId::new("rect2"),
        }),
    ]))
    .unwrap();
    let ClipSource::Shape(right) = &clip(&e, "rect2").source else {
        panic!("forme attendue");
    };
    assert_eq!(right.trim.end.value_at(Flicks::ZERO), 0.5);
    assert_eq!(right.trim.end.value_at(s(2)), 1.0);
}

// ---------------------------------------------------------------------------------------
// Comportements
// ---------------------------------------------------------------------------------------

#[test]
fn behavior_params_animate_and_stay_bounded() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::AddBehavior(AddBehavior {
        clips: vec![ClipId::new("rect")],
        behavior: BehaviorId::new("spin"),
        kind: BehaviorKind::Spin,
        params: BTreeMap::new(),
    })]))
    .unwrap();
    let prop = |param: &str| PropPath::Behavior {
        behavior: BehaviorId::new("spin"),
        param: param.into(),
    };
    e.dispatch(&tx(vec![key(
        "rect",
        prop("speed"),
        s(1),
        PropValue::Number(180.0),
    )]))
    .unwrap();
    rejects(
        &mut e,
        vec![key("rect", prop("speed"), s(1), PropValue::Number(1e6))],
    );
    rejects(
        &mut e,
        vec![key("rect", prop("amplitude"), s(1), PropValue::Number(1.0))],
    );
    // Pas sur un calque d'effets, ni deux fois le même id.
    rejects(
        &mut e,
        vec![Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new("adj")],
            behavior: BehaviorId::new("b"),
            kind: BehaviorKind::Float,
            params: BTreeMap::new(),
        })],
    );
    rejects(
        &mut e,
        vec![Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("spin"),
            kind: BehaviorKind::Float,
            params: BTreeMap::new(),
        })],
    );
}

// ---------------------------------------------------------------------------------------
// Caméra
// ---------------------------------------------------------------------------------------

#[test]
fn the_camera_frames_the_tracks_below_it_only() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::SetClipProp(SetClipProp {
        clip: ClipId::new("camera"),
        prop: PropPath::Position,
        value: PropValue::Vec2(vec2(100.0, 0.0)),
    })]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let active = camera::active_camera(seq, s(1)).unwrap();
    assert_eq!(active.track, 0);
    let below = camera::frame_for(seq, 1, clip(&e, "c1"), s(1));
    let moved = below.apply(Vec2::ZERO);
    assert!((moved.x + 100.0).abs() < 1e-3, "{moved:?}");
    // La piste de la caméra elle-même (index 0) n'est pas cadrée.
    assert!(camera::frame_for(seq, 0, clip(&e, "c1"), s(1)).is_identity());
}

#[test]
fn nothing_can_be_parented_to_a_camera_or_an_effect_layer() {
    let mut e = scene();
    for parent in ["camera", "adj"] {
        rejects(
            &mut e,
            vec![Command::SetParent(SetParent {
                clips: vec![ClipId::new("rect")],
                parent: ClipId::new(parent),
                at: None,
            })],
        );
    }
    // Une caméra peut suivre un nul (rail), mais ni effet ni réglage de caméra pour elle.
    rejects(
        &mut e,
        vec![Command::AddEffect(AddEffect {
            clips: vec![ClipId::new("camera")],
            effect: EffectId::new("fx"),
            kind: EffectKind::Vignette,
            preset: None,
            index: None,
        })],
    );
    rejects(
        &mut e,
        vec![Command::SetCameraLink(SetCameraLink {
            clips: vec![ClipId::new("camera")],
            screen_fixed: Some(true),
            depth: None,
        })],
    );
}

#[test]
fn a_parent_cycle_through_received_data_is_still_refused() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::AddNull(AddNull {
        id: ClipId::new("n"),
        track: TrackId::new("v3"),
        at: s(5),
        duration: Some(s(5)),
    })]))
    .unwrap();
    let result = load_tampered(&e, "cycle", |v| {
        clip_json(v, "n")["props"]["parent"] = "rect".into();
        clip_json(v, "rect")["props"]["parent"] = "n".into();
    });
    assert!(result.is_err());
    let to_camera = load_tampered(&e, "camera-parent", |v| {
        clip_json(v, "rect")["props"]["parent"] = "camera".into();
    });
    assert!(to_camera.is_err());
}

#[test]
fn a_camera_zoom_and_a_depth_out_of_range_are_refused() {
    let mut e = scene();
    rejects(
        &mut e,
        vec![Command::SetClipProp(SetClipProp {
            clip: ClipId::new("camera"),
            prop: PropPath::Scale,
            value: PropValue::Number(0.0),
        })],
    );
    rejects(
        &mut e,
        vec![Command::SetCameraLink(SetCameraLink {
            clips: vec![ClipId::new("c1")],
            screen_fixed: None,
            depth: Some(-1.0),
        })],
    );
}

// ---------------------------------------------------------------------------------------
// Calques d'effets et effets de piste
// ---------------------------------------------------------------------------------------

#[test]
fn an_effect_layer_takes_effects_but_no_parent() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::AddEffect(AddEffect {
        clips: vec![ClipId::new("adj")],
        effect: EffectId::new("shake"),
        kind: EffectKind::Shake,
        preset: None,
        index: None,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "adj").props.effects.len(), 1);
    let result = load_tampered(&e, "adj-parent", |v| {
        clip_json(v, "adj")["props"]["parent"] = "rect".into();
    });
    assert!(result.is_err());
}

#[test]
fn track_effects_live_on_video_tracks_with_fixed_values() {
    let mut e = scene();
    let add = |track: &str, effect: &str| {
        Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new(track),
            effect: EffectId::new(effect),
            kind: EffectKind::Vignette,
            preset: None,
            index: None,
        })
    };
    rejects(&mut e, vec![add(AUDIO_TRACK, "fx")]);
    e.dispatch(&tx(vec![add(VIDEO_TRACK, "fx"), add(VIDEO_TRACK, "fx2")]))
        .unwrap();
    rejects(&mut e, vec![add(VIDEO_TRACK, "fx")]);
    e.dispatch(&tx(vec![
        Command::SetTrackEffect(SetTrackEffect {
            track: TrackId::new(VIDEO_TRACK),
            effect: EffectId::new("fx"),
            preset: None,
            params: BTreeMap::from([("amount".to_owned(), 0.8)]),
            options: BTreeMap::new(),
            enabled: None,
            seed: None,
        }),
        Command::MoveTrackEffect(MoveTrackEffect {
            track: TrackId::new(VIDEO_TRACK),
            effect: EffectId::new("fx"),
            index: 1,
        }),
    ]))
    .unwrap();
    let track = &e.project().active().unwrap().tracks[1];
    assert_eq!(track.effects[1].id, EffectId::new("fx"));
    rejects(
        &mut e,
        vec![Command::SetTrackEffect(SetTrackEffect {
            track: TrackId::new(VIDEO_TRACK),
            effect: EffectId::new("fx"),
            preset: None,
            params: BTreeMap::from([("amount".to_owned(), 9.0)]),
            options: BTreeMap::new(),
            enabled: None,
            seed: None,
        })],
    );
    // Un projet reçu avec un paramètre animé sur une piste est refusé.
    let animated = load_tampered(&e, "track-keyframes", |v| {
        v["sequences"][0]["tracks"][1]["effects"][0]["params"]["amount"] = serde_json::json!({"type": "keyframed", "value": [
            {"time": 0, "value": 0.1, "easing": {"type": "linear"}},
            {"time": 705600000, "value": 0.9, "easing": {"type": "linear"}}
        ]});
    });
    assert!(animated.is_err());
}

#[test]
fn the_effects_of_a_locked_track_cannot_change() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::SetTrackState(SetTrackState {
        track: TrackId::new("v3"),
        muted: None,
        solo: None,
        locked: Some(true),
        name: None,
        volume_db: None,
        pan: None,
        role: None,
        ducking: None,
    })]))
    .unwrap();
    rejects(
        &mut e,
        vec![Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new("v3"),
            effect: EffectId::new("fx"),
            kind: EffectKind::Vignette,
            preset: None,
            index: None,
        })],
    );
}

// ---------------------------------------------------------------------------------------
// SVG
// ---------------------------------------------------------------------------------------

#[test]
fn a_vector_media_is_an_image_with_bounded_nodes() {
    let mut e = scene();
    let mark = |media: &str, nodes: u32| {
        Command::SetMediaVector(SetMediaVector {
            media: MediaId::new(media),
            vector: VectorInfo {
                nodes,
                group_depth: 2,
                layers: 1,
            },
        })
    };
    rejects(&mut e, vec![mark(LOGO, 1_000_000)]);
    rejects(&mut e, vec![mark(INTERVIEW, 10)]);
    e.dispatch(&tx(vec![mark(LOGO, 10)])).unwrap();
    assert!(
        e.project()
            .asset(&MediaId::new(LOGO))
            .unwrap()
            .vector
            .is_some()
    );
}

#[test]
fn an_svg_layer_is_only_set_on_an_svg_clip_within_its_layers() {
    let mut e = scene();
    let vector = |layers| {
        Command::SetMediaVector(SetMediaVector {
            media: MediaId::new(LOGO),
            vector: VectorInfo {
                nodes: 10,
                group_depth: 2,
                layers,
            },
        })
    };
    let layer = |clip: &str, layer| {
        Command::SetSvgLayer(SetSvgLayer {
            clip: ClipId::new(clip),
            layer,
        })
    };
    e.dispatch(&tx(vec![
        vector(3),
        add_track("vs", Some(0)),
        Command::AddClip(AddClip {
            id: ClipId::new("svg"),
            media: MediaId::new(LOGO),
            track: TrackId::new("vs"),
            at: s(0),
            source_in: None,
            duration: Some(s(2)),
            mode: None,
        }),
    ]))
    .unwrap();
    rejects(&mut e, vec![layer("svg", Some(3))]);
    e.dispatch(&tx(vec![layer("svg", Some(2))])).unwrap();
    // Le descriptif du fichier ne peut plus contredire un calque posé.
    rejects(&mut e, vec![vector(2)]);
    // Retour à l'image entière.
    e.dispatch(&tx(vec![layer("svg", None)])).unwrap();
    let clip = e
        .project()
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id == ClipId::new("svg"))
        .unwrap()
        .clone();
    assert_eq!(clip.props.svg_layer, None);
}
// ---------------------------------------------------------------------------------------
// Annulation
// ---------------------------------------------------------------------------------------

#[test]
fn every_new_command_is_undone_in_one_step() {
    let commands = vec![
        add_shape(
            "star",
            "v4",
            ShapeGeometry::Star {
                points: 5,
                radius: Animatable::Static(80.0),
                inner_radius: Animatable::Static(30.0),
            },
        ),
        Command::SetShape(SetShape {
            clip: ClipId::new("rect"),
            shape: shape(ShapeGeometry::Polygon {
                sides: 6,
                radius: Animatable::Static(50.0),
            }),
        }),
        path_shape("p", "v4"),
        Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("b"),
            kind: BehaviorKind::Float,
            params: BTreeMap::new(),
        }),
        Command::AddCamera(AddCamera {
            id: ClipId::new("cam2"),
            track: TrackId::new("cam"),
            at: s(10),
            duration: Some(s(2)),
        }),
        Command::SetCameraLink(SetCameraLink {
            clips: vec![ClipId::new("rect")],
            screen_fixed: Some(true),
            depth: None,
        }),
        Command::AddAdjustmentLayer(AddAdjustmentLayer {
            id: ClipId::new("adj2"),
            track: TrackId::new("v3"),
            at: s(5),
            duration: Some(s(1)),
            mode: None,
        }),
        Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx"),
            kind: EffectKind::Flash,
            preset: None,
            index: None,
        }),
        Command::SetMediaVector(SetMediaVector {
            media: MediaId::new(LOGO),
            vector: VectorInfo {
                nodes: 3,
                group_depth: 1,
                layers: 1,
            },
        }),
    ];
    for command in commands {
        let mut e = scene();
        let before = e.project().clone();
        e.dispatch(&tx(vec![command.clone()]))
            .unwrap_or_else(|err| panic!("{command:?}: {err}"));
        assert_ne!(e.project(), &before, "{command:?} changed nothing");
        e.undo().unwrap();
        assert_eq!(
            e.project(),
            &before,
            "{command:?} is not undone in one step"
        );
    }
    // Les commandes qui travaillent sur ce qui existe déjà.
    let mut e = scene();
    e.dispatch(&tx(vec![
        path_shape("p", "v4"),
        Command::AddBehavior(AddBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("b"),
            kind: BehaviorKind::Spin,
            params: BTreeMap::new(),
        }),
        Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx"),
            kind: EffectKind::Vignette,
            preset: None,
            index: None,
        }),
        Command::AddTrackEffect(AddTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx2"),
            kind: EffectKind::Flash,
            preset: None,
            index: None,
        }),
    ]))
    .unwrap();
    let follow_ups = vec![
        set_path("p", square(50.0), Some(s(1))),
        Command::SetBehavior(SetBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("b"),
            params: BTreeMap::from([("speed".to_owned(), 10.0)]),
            enabled: None,
            seed: None,
        }),
        Command::RemoveBehavior(RemoveBehavior {
            clips: vec![ClipId::new("rect")],
            behavior: BehaviorId::new("b"),
        }),
        Command::SetTrackEffect(SetTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx"),
            preset: Some("cinema".into()),
            params: BTreeMap::new(),
            options: BTreeMap::new(),
            enabled: Some(false),
            seed: None,
        }),
        Command::MoveTrackEffect(MoveTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx"),
            index: 1,
        }),
        Command::RemoveTrackEffect(RemoveTrackEffect {
            track: TrackId::new("v2"),
            effect: EffectId::new("fx"),
        }),
    ];
    for command in follow_ups {
        let before = e.project().clone();
        e.dispatch(&tx(vec![command.clone()]))
            .unwrap_or_else(|err| panic!("{command:?}: {err}"));
        assert_ne!(e.project(), &before, "{command:?} changed nothing");
        e.undo().unwrap();
        assert_eq!(
            e.project(),
            &before,
            "{command:?} is not undone in one step"
        );
    }
}

#[test]
fn a_first_svg_clip_does_not_set_the_sequence_format() {
    // Un SVG de 320 × 160 posé en premier : la séquence garde son format (un SVG n'a pas de
    // taille en pixels à lui), une photo de cette taille l'aurait réglée.
    let mut e = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
    let video_track = e.project().active().unwrap().tracks[0].id.clone();
    let before = (
        e.project().active().unwrap().width,
        e.project().active().unwrap().height,
    );
    e.dispatch(&tx(vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new("svg"),
                path: "/logo.svg".into(),
                fingerprint: "fp".into(),
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: MediaId::new("svg"),
            info: MediaInfo {
                kind: MediaKind::Image,
                duration: Flicks::ZERO,
                width: 320,
                height: 160,
                fps: editor_core::Rational::new_unchecked(30, 1),
                audio_streams: 0,
            },
        }),
        Command::SetMediaVector(SetMediaVector {
            media: MediaId::new("svg"),
            vector: VectorInfo {
                nodes: 5,
                group_depth: 1,
                layers: 2,
            },
        }),
        Command::AddClip(AddClip {
            id: ClipId::new("c"),
            media: MediaId::new("svg"),
            track: video_track,
            at: s(0),
            source_in: None,
            duration: None,
            mode: None,
        }),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    assert_eq!((seq.width, seq.height), before);
}
