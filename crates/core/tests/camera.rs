//! Caméra 2D à la lecture (0.6-C) : ce que `video_layers_at` donne au rendu. Le repère de la
//! caméra est composé APRÈS celui des parents (`VideoLayer.parent`), donc le lecteur et l'export
//! le dessinent par le même chemin que la parenté. L'image elle-même est vérifiée par la
//! référence `14-camera` de l'app.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::camera::{self, AddCamera, SetCameraLink};
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::parenting::ParentFrame;
use editor_core::playback::{VideoLayer, video_layers_at};
use editor_core::transitions::TransitionKind;
use editor_core::{Editor, Flicks};

fn add_track(id: &str, index: u32) -> Command {
    Command::AddTrack(AddTrack {
        id: TrackId::new(id),
        kind: TrackKind::Video,
        index: Some(index),
        name: None,
    })
}

fn set(clip: &str, prop: PropPath, value: PropValue) -> Command {
    Command::SetClipProp(SetClipProp {
        clip: ClipId::new(clip),
        prop,
        value,
    })
}

fn link(clip: &str, screen_fixed: Option<bool>, depth: Option<f32>) -> Command {
    Command::SetCameraLink(SetCameraLink {
        clips: vec![ClipId::new(clip)],
        screen_fixed,
        depth,
    })
}

fn layer(e: &Editor, id: &str, t: Flicks) -> VideoLayer {
    video_layers_at(e.project().active().unwrap(), t)
        .into_iter()
        .find(|l| l.clip.0 == id)
        .unwrap_or_else(|| panic!("calque {id} absent"))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-3
}

/// De haut en bas : `top` (logo au-dessus de la caméra), `cam` (caméra regardant x = 100,
/// zoom 2), `mid` (image fixe `still`), `s.v1` (interview).
fn scene() -> Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        add_track("mid", 0),
        add_track("cam", 0),
        add_track("top", 0),
        add_clip("still", LOGO, "mid", s(0)),
        add_clip("title", LOGO, "top", s(0)),
        Command::AddCamera(AddCamera {
            id: ClipId::new("camera"),
            track: TrackId::new("cam"),
            at: s(0),
            duration: Some(s(5)),
        }),
        set(
            "camera",
            PropPath::Position,
            PropValue::Vec2(Vec2 { x: 100.0, y: 0.0 }),
        ),
        set("camera", PropPath::Scale, PropValue::Number(2.0)),
    ]))
    .unwrap();
    e
}

#[test]
fn a_layer_under_the_camera_is_seen_through_it() {
    let e = scene();
    let frame = layer(&e, "c1", s(1)).parent;
    // Le point regardé (100, 0) vient au centre, tout paraît deux fois plus grand.
    let looked = frame.apply(Vec2 { x: 100.0, y: 0.0 });
    assert!(close(looked.x, 0.0) && close(looked.y, 0.0));
    assert!(close(frame.scale, 2.0));
}

#[test]
fn a_layer_above_the_camera_stays_fixed_to_the_screen() {
    let e = scene();
    assert!(layer(&e, "title", s(1)).parent.is_identity());
}

#[test]
fn a_screen_fixed_layer_ignores_the_camera_and_a_far_one_moves_less() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        link("still", Some(true), None),
        link("c1", None, Some(1.0)),
    ]))
    .unwrap();
    assert!(layer(&e, "still", s(1)).parent.is_identity());
    let far = layer(&e, "c1", s(1)).parent;
    // f = 1/2 : déplacement de moitié, zoom 2^(1/2).
    assert!(close(far.offset.x, -50.0 * 2f32.sqrt()));
    assert!(close(far.scale, 2f32.sqrt()));
}

#[test]
fn the_camera_comes_after_the_parent_chain() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::AddNull(AddNull {
            id: ClipId::new("rig"),
            track: TrackId::new("mid"),
            at: s(5),
            duration: Some(s(1)),
        }),
        set(
            "rig",
            PropPath::Position,
            PropValue::Vec2(Vec2 { x: 40.0, y: 0.0 }),
        ),
        Command::SetParent(SetParent {
            clips: vec![ClipId::new("c1")],
            parent: ClipId::new("rig"),
            at: None,
        }),
    ]))
    .unwrap();
    let seq = e.project().active().unwrap();
    let c1 = clip(&e, "c1");
    let parents = editor_core::parenting::chain_at(seq, c1, s(1));
    let cam = camera::frame_for(seq, 3, c1, s(1));
    assert_eq!(layer(&e, "c1", s(1)).parent, parents.then(cam));
    assert!(!parents.is_identity());
}

#[test]
fn an_effect_layer_does_not_follow_the_camera() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::AddAdjustmentLayer(AddAdjustmentLayer {
        id: ClipId::new("fx"),
        track: TrackId::new("mid"),
        at: s(5),
        duration: Some(s(2)),
        mode: None,
    })]))
    .unwrap();
    // Le calque d'effets est sous la caméra (piste `mid`) mais traite l'image déjà cadrée.
    assert!(layer(&e, "fx", s(6)).parent.is_identity());
}

#[test]
fn a_hidden_camera_track_or_a_disabled_camera_frames_nothing() {
    let mut e = scene();
    e.dispatch(&tx(vec![Command::SetClipEnabled(SetClipEnabled {
        clips: vec![ClipId::new("camera")],
        enabled: false,
    })]))
    .unwrap();
    assert!(layer(&e, "c1", s(1)).parent.is_identity());
}

#[test]
fn outside_the_camera_clip_nothing_is_framed() {
    let e = scene();
    assert!(layer(&e, "c1", s(6)).parent.is_identity());
}

#[test]
fn an_animated_camera_eases_like_any_keyframe() {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("camera"),
            prop: PropPath::Scale,
            time: s(0),
            value: PropValue::Number(1.0),
            easing: Some(Easing::Linear),
        }),
        Command::SetKeyframe(SetKeyframe {
            clip: ClipId::new("camera"),
            prop: PropPath::Scale,
            time: s(4),
            value: PropValue::Number(3.0),
            easing: None,
        }),
    ]))
    .unwrap();
    // Linéaire : zoom 2 au milieu.
    assert!(close(layer(&e, "c1", s(2)).parent.scale, 2.0));
    // Le rayon de rendu d'un texte ou d'une image compte le zoom de la caméra.
    let at_end: ParentFrame = layer(&e, "c1", s(4)).parent;
    assert!(close(at_end.scale, 3.0));
}

/// `scene()` plus une seconde caméra juste après la première (regard x = 300, zoom 8) et une
/// transition linéaire de 2 s sur la coupe (de 4 s à 6 s).
fn two_cameras(easing: Easing) -> Editor {
    let mut e = scene();
    e.dispatch(&tx(vec![
        Command::AddCamera(AddCamera {
            id: ClipId::new("camera2"),
            track: TrackId::new("cam"),
            at: s(5),
            duration: Some(s(5)),
        }),
        set(
            "camera2",
            PropPath::Position,
            PropValue::Vec2(Vec2 { x: 300.0, y: 0.0 }),
        ),
        set("camera2", PropPath::Scale, PropValue::Number(8.0)),
        Command::AddTransition(AddTransition {
            id: TransitionId::new("cut"),
            clip: ClipId::new("camera"),
            kind: TransitionKind::Crossfade,
            duration: Some(s(2)),
            direction: None,
            easing: Some(easing),
            with_audio: None,
        }),
    ]))
    .unwrap();
    e
}

#[test]
fn a_transition_between_two_cameras_moves_the_frame_from_one_to_the_other() {
    let e = two_cameras(Easing::Linear);
    // Au milieu : regard à mi-chemin (200), zoom à mi-chemin sur l'échelle log (√(2 × 8) = 4).
    let mid = layer(&e, "c1", s(5)).parent;
    let looked = mid.apply(Vec2 { x: 200.0, y: 0.0 });
    assert!(close(looked.x, 0.0) && close(looked.y, 0.0), "{looked:?}");
    assert!(close(mid.scale, 4.0), "{}", mid.scale);
    // Aux bords de la transition : chaque caméra seule.
    assert!(close(layer(&e, "c1", s(4)).parent.scale, 2.0));
    assert!(close(layer(&e, "c1", s(6)).parent.scale, 8.0));
    // Le clip nommé change à la coupe.
    let seq = e.project().active().unwrap();
    let before = camera::active_camera(seq, s(5) - Flicks(1)).unwrap();
    assert_eq!(before.clip.0, "camera");
    assert_eq!(camera::active_camera(seq, s(5)).unwrap().clip.0, "camera2");
}

#[test]
fn a_camera_transition_follows_its_easing() {
    let linear = two_cameras(Easing::Linear);
    let eased = two_cameras(Easing::EaseIn);
    let quarter = s(4) + Flicks(s(2).0 / 4);
    // Ease-in : à un quart de la transition, le zoom a moins avancé qu'en linéaire.
    let a = layer(&linear, "c1", quarter).parent.scale;
    let b = layer(&eased, "c1", quarter).parent.scale;
    assert!(b < a && b > 2.0, "{a} {b}");
}
