//! 0.6.4, UX-3 : « Coller les attributs » d'un clip sur d'autres. Les tests décrivent le
//! comportement attendu.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::clip_effects::EffectKind;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;

/// c1 (10 s) à 0, c2 (4 s) à 10 s, sur la piste vidéo.
fn two_clips() -> editor_core::Editor {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::AddClip(AddClip {
        id: ClipId::new("c2"),
        media: MediaId::new(INTERVIEW),
        track: TrackId::new(VIDEO_TRACK),
        at: s(10),
        source_in: None,
        duration: Some(s(4)),
        mode: None,
    })]))
    .unwrap();
    e
}

fn add_effect(clip: &str, effect: &str, kind: EffectKind) -> Command {
    Command::AddEffect(AddEffect {
        clips: vec![ClipId::new(clip)],
        effect: EffectId::new(effect),
        kind,
        preset: None,
        index: None,
    })
}

fn scale_key(clip: &str, time: editor_core::Flicks, value: f32) -> Command {
    Command::SetKeyframe(SetKeyframe {
        clip: ClipId::new(clip),
        prop: PropPath::Scale,
        time,
        value: PropValue::Number(value),
        easing: Some(Easing::Linear),
    })
}

fn paste(clips: &[&str], effects: bool, transform: bool) -> Command {
    Command::PasteAttributes(PasteAttributes {
        source: ClipId::new("c1"),
        clips: clips.iter().map(|c| ClipId::new(*c)).collect(),
        effects,
        transform,
        masks: false,
    })
}

fn effect_ids(e: &editor_core::Editor, id: &str) -> Vec<String> {
    clip(e, id)
        .props
        .effects
        .iter()
        .map(|fx| fx.id.0.clone())
        .collect()
}

#[test]
fn pasting_effects_replaces_the_target_stack_in_one_undo_step() {
    let mut e = two_clips();
    e.dispatch(&tx(vec![
        add_effect("c1", "fx1", EffectKind::GaussianBlur),
        add_effect("c1", "fx2", EffectKind::Vignette),
        add_effect("c2", "old", EffectKind::Shake),
    ]))
    .unwrap();

    e.dispatch(&tx(vec![paste(&["c2"], true, false)])).unwrap();
    assert_eq!(effect_ids(&e, "c2"), ["fx1", "fx2"]);
    // La transformation n'était pas cochée : rien d'autre ne bouge.
    assert_eq!(clip(&e, "c2").props.transform, Transform::default());

    e.undo().unwrap();
    assert_eq!(effect_ids(&e, "c2"), ["old"]);
}

#[test]
fn pasted_keyframes_keep_their_times_and_are_cut_at_the_end_of_a_shorter_clip() {
    let mut e = two_clips();
    e.dispatch(&tx(vec![
        scale_key("c1", s(0), 1.0),
        scale_key("c1", s(8), 2.0),
    ]))
    .unwrap();

    e.dispatch(&tx(vec![paste(&["c2"], false, true)])).unwrap();
    let Animatable::Keyframed(keys) = &clip(&e, "c2").props.transform.scale else {
        panic!("l'échelle collée doit rester animée");
    };
    assert_eq!(keys.first().map(|k| k.time), Some(s(0)));
    // c2 dure 4 s : la courbe s'arrête à sa fin, à la valeur qu'elle a à 4 s sur c1.
    assert_eq!(keys.last().map(|k| k.time), Some(s(4)));
    assert_eq!(keys.last().map(|k| k.value), Some(1.5));
}

#[test]
fn pasting_onto_an_audio_clip_is_refused_and_changes_nothing() {
    let mut e = two_clips();
    e.dispatch(&tx(vec![add_effect("c1", "fx1", EffectKind::GaussianBlur)]))
        .unwrap();
    let before = e.project().clone();
    assert!(
        e.dispatch(&tx(vec![paste(&["c2", "c1.a1"], true, false)]))
            .is_err()
    );
    assert_eq!(e.project(), &before);
}

#[test]
fn pasting_without_any_attribute_is_refused() {
    let mut e = two_clips();
    assert!(e.dispatch(&tx(vec![paste(&["c2"], false, false)])).is_err());
}

#[test]
fn pasting_a_clip_onto_itself_changes_nothing() {
    let mut e = two_clips();
    e.dispatch(&tx(vec![add_effect("c1", "fx1", EffectKind::GaussianBlur)]))
        .unwrap();
    e.dispatch(&tx(vec![paste(&["c1"], true, true)])).unwrap();
    assert_eq!(effect_ids(&e, "c1"), ["fx1"]);
}
