//! 0.5-H : objet nul et parenté. Les tests décrivent le comportement attendu
//! (docs/milestones/0.5.md, section 0.5-H).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::persist::{PersistError, load_project, save_project};
use editor_core::playback::{VideoLayer, video_layers_at};
use editor_core::{Editor, Flicks};

fn ms(millis: i64) -> Flicks {
    Flicks(editor_core::time::FLICKS_PER_SECOND / 1000 * millis)
}

fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}

fn layer(e: &Editor, clip: &str, time: Flicks) -> VideoLayer {
    video_layers_at(e.project().active().unwrap(), time)
        .into_iter()
        .find(|l| l.clip.0 == clip)
        .unwrap_or_else(|| panic!("pas de calque {clip}"))
}

/// Centre du calque à l'écran (ancre nulle) : sa position passée par le repère des parents.
fn world(e: &Editor, clip: &str, time: Flicks) -> (Vec2, f32, f32) {
    let l = layer(e, clip, time);
    (
        l.parent.apply(l.position),
        l.scale * l.parent.scale,
        l.rotation + l.parent.rotation,
    )
}

fn assert_close(a: (Vec2, f32, f32), b: (Vec2, f32, f32)) {
    let near = |x: f32, y: f32| (x - y).abs() < 1e-2;
    assert!(
        near(a.0.x, b.0.x) && near(a.0.y, b.0.y) && near(a.1, b.1) && near(a.2, b.2),
        "{a:?} != {b:?}"
    );
}

fn key(clip: &str, prop: PropPath, time: Flicks, value: PropValue) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new(clip),
        prop,
        time,
        value,
        easing: Some(Easing::Linear),
    })
}

fn set_parent(clips: &[&str], parent: &str, at: Option<Flicks>) -> Command {
    Command::SetParent(SetParent {
        clips: clips.iter().map(|c| ClipId::new(*c)).collect(),
        parent: ClipId::new(parent),
        at,
    })
}

fn add_null(id: &str, track: &str, at: Flicks, duration: Flicks) -> Command {
    Command::AddNull(AddNull {
        id: ClipId::new(id),
        track: TrackId::new(track),
        at,
        duration: Some(duration),
    })
}

/// Interview sur V1, un titre en (100, 0) sur V2, un nul sur V3 : tous de 0 à 10 s.
/// Le nul va de (0, 0) à (300, 0) et tourne de 0 à 90° entre 0 et 2 s.
fn scene() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::AddTrack(AddTrack {
            id: TrackId::new("v2"),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }),
        Command::AddTrack(AddTrack {
            id: TrackId::new("v3"),
            kind: TrackKind::Video,
            index: None,
            name: None,
        }),
        Command::AddTextClip(AddTextClip {
            id: ClipId::new("title"),
            track: TrackId::new("v2"),
            at: s(0),
            duration: Some(s(10)),
            text: "Jour 1".into(),
            style: None,
            position: Some(vec2(100.0, 0.0)),
            mode: None,
        }),
        add_null("n", "v3", s(0), s(10)),
        key(
            "n",
            PropPath::Position,
            s(0),
            PropValue::Vec2(vec2(0.0, 0.0)),
        ),
        key(
            "n",
            PropPath::Position,
            s(2),
            PropValue::Vec2(vec2(300.0, 0.0)),
        ),
        key("n", PropPath::Rotation, s(0), PropValue::Number(0.0)),
        key("n", PropPath::Rotation, s(2), PropValue::Number(90.0)),
    ]))
    .unwrap();
    e
}

#[test]
fn a_null_is_never_drawn() {
    let e = scene();
    let layers = video_layers_at(e.project().active().unwrap(), s(1));
    assert!(layers.iter().all(|l| l.clip.0 != "n"));
    assert!(layers.iter().any(|l| l.clip.0 == "title"));
}

#[test]
fn a_null_must_sit_on_a_video_track() {
    let mut e = scene();
    let refused = e.dispatch(&tx(vec![add_null("n2", AUDIO_TRACK, s(20), s(1))]));
    assert!(refused.is_err());
}

#[test]
fn a_child_follows_its_animated_null_at_several_instants() {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    // À 0 le nul est au repos : le titre n'a pas bougé.
    assert_close(world(&e, "title", s(0)), (vec2(100.0, 0.0), 1.0, 0.0));
    // À 1 s : nul en (150, 0), tourné de 45°.
    let (sin, cos) = 45f32.to_radians().sin_cos();
    assert_close(
        world(&e, "title", s(1)),
        (vec2(150.0 + 100.0 * cos, 100.0 * sin), 1.0, 45.0),
    );
    // À 2 s puis après la dernière keyframe : nul en (300, 0), tourné de 90°.
    for t in [s(2), s(5)] {
        assert_close(world(&e, "title", t), (vec2(300.0, 100.0), 1.0, 90.0));
    }
    // Annulable.
    e.undo().unwrap();
    assert_eq!(clip(&e, "title").props.parent, None);
    assert_close(world(&e, "title", s(1)), (vec2(100.0, 0.0), 1.0, 0.0));
}

#[test]
fn a_child_keeps_its_picture_at_the_instant_it_is_parented() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        key("n", PropPath::Scale, s(0), PropValue::Number(2.0)),
        set_parent(&["title"], "n", Some(s(1))),
    ]))
    .unwrap();
    // À 1 s, le titre est exactement où il était avant d'être lié.
    assert_close(world(&e, "title", s(1)), (vec2(100.0, 0.0), 1.0, 0.0));
    // À 2 s, il a suivi le nul : 45° de plus et 150 px plus à droite autour du nul.
    let (_, _, rotation) = world(&e, "title", s(2));
    assert!((rotation - 45.0).abs() < 1e-3);
}

#[test]
fn a_parent_outside_the_child_range_keeps_its_first_or_last_value() {
    let mut e = scene();
    // Le nul ne dure que d'1 à 2 s : avant, sa première valeur ; après, sa dernière.
    e.dispatch(&tx(vec![
        Command::DeleteClips(DeleteClips {
            clips: vec![ClipId::new("n")],
            ripple: false,
        }),
        add_null("m", "v3", s(1), s(1)),
        key(
            "m",
            PropPath::Position,
            s(0),
            PropValue::Vec2(vec2(0.0, 0.0)),
        ),
        key(
            "m",
            PropPath::Position,
            s(1),
            PropValue::Vec2(vec2(50.0, 0.0)),
        ),
        set_parent(&["title"], "m", Some(s(0))),
    ]))
    .unwrap();
    assert_close(world(&e, "title", s(0)), (vec2(100.0, 0.0), 1.0, 0.0));
    assert_close(world(&e, "title", s(8)), (vec2(150.0, 0.0), 1.0, 0.0));
}

#[test]
fn a_clip_cannot_become_its_own_ancestor() {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    assert!(
        e.dispatch(&tx(vec![set_parent(&["n"], "title", None)]))
            .is_err()
    );
    assert!(
        e.dispatch(&tx(vec![set_parent(&["n"], "n", None)]))
            .is_err()
    );
}

#[test]
fn a_chain_deeper_than_sixteen_levels_is_refused() {
    let mut e = scene();
    let mut commands = Vec::new();
    for i in 0..17 {
        commands.push(add_null(&format!("k{i}"), "v3", s(20 + i), s(1)));
        if i > 0 {
            commands.push(set_parent(
                &[&format!("k{}", i - 1)],
                &format!("k{i}"),
                None,
            ));
        }
    }
    commands.push(set_parent(&["title"], "k0", None));
    assert!(e.dispatch(&tx(commands)).is_err());
}

#[test]
fn audio_clips_have_no_parent() {
    let mut e = scene();
    let audio = clip(&e, "c1.a1").id.clone();
    let refused = e.dispatch(&tx(vec![Command::SetParent(SetParent {
        clips: vec![audio],
        parent: ClipId::new("n"),
        at: None,
    })]));
    assert!(refused.is_err());
}

#[test]
fn deleting_an_animated_parent_keeps_the_child_picture_at_every_frame() {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    let times = [s(0), ms(500), s(1), ms(1500), s(2), s(9)];
    let before: Vec<_> = times.iter().map(|t| world(&e, "title", *t)).collect();
    e.dispatch(&tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("n")],
        ripple: false,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "title").props.parent, None);
    for (t, expected) in times.iter().zip(before) {
        assert_close(world(&e, "title", *t), expected);
    }
    // Une keyframe par image sur la durée du titre (10 s à 30 i/s).
    let Animatable::Keyframed(keys) = &clip(&e, "title").props.transform.position else {
        panic!("position animée attendue");
    };
    assert_eq!(keys.len(), 301);
    e.undo().unwrap();
    assert_eq!(clip(&e, "title").props.parent, Some(ClipId::new("n")));
}

#[test]
fn clearing_a_fixed_parent_converts_the_values_exactly() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::ClearAnimation(ClearAnimation {
            clip: ClipId::new("n"),
            prop: None,
            at: None,
        }),
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new("n"),
            prop: PropPath::Position,
            value: PropValue::Vec2(vec2(40.0, 60.0)),
        }),
        set_parent(&["title"], "n", None),
        // Le nul bouge APRÈS la liaison : le titre le suit.
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new("n"),
            prop: PropPath::Position,
            value: PropValue::Vec2(vec2(140.0, 60.0)),
        }),
    ]))
    .unwrap();
    assert_close(world(&e, "title", s(3)), (vec2(200.0, 0.0), 1.0, 0.0));
    e.dispatch(&tx(vec![Command::ClearParent(ClearParent {
        clips: vec![ClipId::new("title")],
    })]))
    .unwrap();
    let title = clip(&e, "title");
    assert_eq!(title.props.parent, None);
    assert_eq!(
        title.props.transform.position,
        Animatable::Static(vec2(200.0, 0.0))
    );
}

#[test]
fn cutting_a_child_keeps_the_parent_on_both_halves() {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    let before = [world(&e, "title", ms(500)), world(&e, "title", ms(1500))];
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("title"),
        at: s(1),
        new_id: ClipId::new("title.r"),
    })]))
    .unwrap();
    assert_eq!(clip(&e, "title.r").props.parent, Some(ClipId::new("n")));
    assert_close(world(&e, "title", ms(500)), before[0]);
    assert_close(world(&e, "title.r", ms(1500)), before[1]);
}

#[test]
fn a_copy_made_with_its_parent_follows_the_copy_of_the_parent() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        set_parent(&["title"], "n", None),
        Command::DuplicateClip(DuplicateClip {
            clip: ClipId::new("title"),
            new_id: ClipId::new("title2"),
            at: s(20),
            track: None,
            mode: None,
        }),
        Command::DuplicateSequence(DuplicateSequence {
            sequence: SequenceId::new("s"),
            new_id: SequenceId::new("s2"),
            name: None,
        }),
    ]))
    .unwrap();
    // La séquence copiée (devenue active) suit les ids dérivés, la copie seule du titre
    // comprise : elle avait gardé le parent du titre.
    assert_eq!(clip(&e, "s2.title").props.parent, Some(ClipId::new("s2.n")));
    assert_eq!(
        clip(&e, "s2.title2").props.parent,
        Some(ClipId::new("s2.n"))
    );
}

// ---------------------------------------------------------------------------------------
// Fichiers : migration et projet reçu
// ---------------------------------------------------------------------------------------

fn temp_file(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join(format!("parenting-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("p.json")
}

#[test]
fn a_project_with_nulls_and_parents_reopens_identical() {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    let path = temp_file("roundtrip");
    save_project(&path, e.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), e.project());
}

#[test]
fn a_format_6_project_opens_at_the_current_format_unchanged() {
    let e = editor_with_interview();
    let mut value = serde_json::to_value(e.project()).unwrap();
    value["format_version"] = 6.into();
    let path = temp_file("v6");
    std::fs::write(&path, value.to_string()).unwrap();
    let loaded = load_project(&path).unwrap();
    assert_eq!(loaded.format_version, FORMAT_VERSION);
    assert_eq!(&loaded, e.project());
}

/// Enregistre la scène liée, modifie son JSON par `edit`, puis tente de la rouvrir.
fn load_tampered(
    name: &str,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<(), PersistError> {
    let mut e = scene();
    e.dispatch(&tx(vec![set_parent(&["title"], "n", None)]))
        .unwrap();
    let mut value = serde_json::to_value(e.project()).unwrap();
    edit(&mut value);
    let path = temp_file(name);
    std::fs::write(&path, value.to_string()).unwrap();
    load_project(&path).map(|_| ())
}

/// Le clip `id` dans le JSON brut d'un projet.
fn raw_clip<'a>(value: &'a mut serde_json::Value, id: &str) -> &'a mut serde_json::Value {
    value["sequences"][0]["tracks"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .flat_map(|t| t["clips"].as_array_mut().unwrap().iter_mut())
        .find(|c| c["id"] == id)
        .unwrap()
}

#[test]
fn a_shared_project_with_a_parent_loop_is_refused() {
    let result = load_tampered("loop", |v| {
        raw_clip(v, "n")["props"]["parent"] = "title".into();
    });
    assert!(
        matches!(result, Err(PersistError::Invalid { .. })),
        "{result:?}"
    );
}

#[test]
fn a_shared_project_with_a_missing_parent_is_refused() {
    let result = load_tampered("missing", |v| {
        raw_clip(v, "title")["props"]["parent"] = "nobody".into();
    });
    assert!(
        matches!(result, Err(PersistError::Invalid { .. })),
        "{result:?}"
    );
}

#[test]
fn a_shared_project_with_an_audio_clip_parented_is_refused() {
    let result = load_tampered("audio", |v| {
        raw_clip(v, "c1.a1")["props"]["parent"] = "n".into();
    });
    assert!(
        matches!(result, Err(PersistError::Invalid { .. })),
        "{result:?}"
    );
}

#[test]
fn a_shared_project_with_a_null_on_an_audio_track_is_refused() {
    let result = load_tampered("null_audio", |v| {
        let tracks = v["sequences"][0]["tracks"].as_array_mut().unwrap();
        let audio = tracks.iter().position(|t| t["kind"] == "audio").unwrap();
        tracks[audio]["clips"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({
                "id": "ghost",
                "source": {"type": "null"},
                "link": null,
                "timeline_start": 705_600_000_i64 * 20,
                "source_in": 0,
                "duration": 705_600_000,
                "enabled": true,
                "props": {
                    "volume_db": {"type": "static", "value": 0.0},
                    "opacity": {"type": "static", "value": 1.0},
                    "transform": {
                        "position": {"type": "static", "value": {"x": 0.0, "y": 0.0}},
                        "scale": {"type": "static", "value": 1.0},
                        "rotation": {"type": "static", "value": 0.0}
                    }
                }
            }));
    });
    assert!(
        matches!(result, Err(PersistError::Invalid { .. })),
        "{result:?}"
    );
}
