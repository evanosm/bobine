//! V4 : fondus, transitions, vitesse constante, recadrage et incrustation. Les tests décrivent
//! le comportement attendu.

mod common;

use common::*;
use editor_core::CommandError;
use editor_core::command::*;
use editor_core::crop::CropPatch;
use editor_core::fades::FadeCurve;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::playback::{audio_sources_at, video_layers_at};
use editor_core::transitions::{TransitionDirection, TransitionKind};
use editor_core::{Editor, Flicks};

fn seq(e: &Editor) -> &Sequence {
    e.project().active().expect("séquence active")
}

fn track<'a>(e: &'a Editor, id: &str) -> &'a Track {
    seq(e).tracks.iter().find(|t| t.id.0 == id).expect("piste")
}

fn clip_at(
    id: &str,
    media: &str,
    track: &str,
    at: Flicks,
    source_in: Flicks,
    duration: Flicks,
) -> Command {
    Command::AddClip(AddClip {
        id: ClipId::new(id),
        media: MediaId::new(media),
        track: TrackId::new(track),
        at,
        source_in: Some(source_in),
        duration: Some(duration),
        mode: None,
    })
}

/// Deux morceaux de l'interview bout à bout, avec de la matière autour de la coupe :
/// `a` = média 1-4 s posé à 0, `b` = média 5-9 s posé à 3 s.
fn two_shots() -> Editor {
    let mut e = editor();
    e.dispatch(&tx(vec![
        clip_at("a", INTERVIEW, VIDEO_TRACK, s(0), s(1), s(3)),
        clip_at("b", INTERVIEW, VIDEO_TRACK, s(3), s(5), s(4)),
    ]))
    .expect("deux plans");
    e
}

fn add_transition(id: &str, from: &str, kind: TransitionKind, duration: Flicks) -> Command {
    Command::AddTransition(AddTransition {
        id: TransitionId::new(id),
        clip: ClipId::new(from),
        kind,
        duration: Some(duration),
        direction: None,
        easing: None,
        with_audio: None,
    })
}

fn fade_out(clip: &str, duration: Flicks) -> Command {
    Command::SetClipFade(SetClipFade {
        clips: vec![ClipId::new(clip)],
        fade_in: None,
        fade_out: Some(FadeChange {
            duration,
            curve: None,
        }),
    })
}

fn db(gain: f32) -> f32 {
    20.0 * gain.log10()
}

// ---------------------------------------------------------------------------------------
// Fondus
// ---------------------------------------------------------------------------------------

#[test]
fn a_one_second_fade_at_the_end_of_the_music_is_one_command() {
    let mut e = editor();
    e.dispatch(&tx(vec![add_clip("m", MUSIC, AUDIO_TRACK, s(0))]))
        .unwrap();
    e.dispatch(&tx(vec![fade_out("m", s(1))])).unwrap();
    let fade = clip(&e, "m").props.fade_out.expect("fondu");
    assert_eq!(fade.duration, s(1));
    // Audio : puissance constante par défaut, −3 dB à mi-fondu.
    assert_eq!(fade.curve, FadeCurve::ConstantPower);
    let half = s(60) - Flicks(s(1).0 / 2);
    let gain = audio_sources_at(seq(&e), half)[0].gain;
    assert!((db(gain) + 3.0).abs() < 0.5, "{} dB", db(gain));
}

#[test]
fn a_video_fade_defaults_to_an_s_curve_and_multiplies_the_opacity() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::SetClipProp(SetClipProp {
            clip: ClipId::new("c1"),
            prop: PropPath::Opacity,
            value: PropValue::Number(0.5),
        }),
        Command::SetClipFade(SetClipFade {
            clips: vec![ClipId::new("c1")],
            fade_in: Some(FadeChange {
                duration: s(2),
                curve: None,
            }),
            fade_out: None,
        }),
    ]))
    .unwrap();
    assert_eq!(
        clip(&e, "c1").props.fade_in.map(|f| f.curve),
        Some(FadeCurve::SCurve)
    );
    // À mi-fondu, la courbe en S vaut 0,5 : 0,5 × 0,5.
    let layers = video_layers_at(seq(&e), s(1));
    assert!((layers[0].opacity - 0.25).abs() < 1e-3);
}

#[test]
fn fades_longer_than_the_clip_are_refused() {
    let mut e = editor_with_interview();
    let result = e.dispatch(&tx(vec![Command::SetClipFade(SetClipFade {
        clips: vec![ClipId::new("c1")],
        fade_in: Some(FadeChange {
            duration: s(6),
            curve: None,
        }),
        fade_out: Some(FadeChange {
            duration: s(5),
            curve: None,
        }),
    })]));
    assert!(matches!(result, Err(CommandError::OutOfRange { .. })));
}

#[test]
fn fades_shrink_when_the_clip_is_trimmed() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipFade(SetClipFade {
        clips: vec![ClipId::new("c1")],
        fade_in: Some(FadeChange {
            duration: s(4),
            curve: None,
        }),
        fade_out: Some(FadeChange {
            duration: s(4),
            curve: None,
        }),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::End,
        delta: s(-6),
        ripple: false,
    })]))
    .unwrap();
    let c = clip(&e, "c1");
    let (fade_in, fade_out) = c.fade_lengths();
    assert!(fade_in + fade_out <= c.duration);
}

#[test]
fn a_fade_of_zero_removes_it_and_undo_brings_it_back() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![fade_out("c1", s(1))])).unwrap();
    e.dispatch(&tx(vec![fade_out("c1", Flicks::ZERO)])).unwrap();
    assert_eq!(clip(&e, "c1").props.fade_out, None);
    e.undo().unwrap();
    assert!(clip(&e, "c1").props.fade_out.is_some());
}

#[test]
fn splitting_keeps_the_fade_in_on_the_left_and_the_fade_out_on_the_right() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipFade(SetClipFade {
        clips: vec![ClipId::new("c1")],
        fade_in: Some(FadeChange {
            duration: s(1),
            curve: None,
        }),
        fade_out: Some(FadeChange {
            duration: s(1),
            curve: None,
        }),
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: s(5),
        new_id: ClipId::new("r"),
    })]))
    .unwrap();
    assert!(clip(&e, "c1").props.fade_in.is_some());
    assert!(clip(&e, "c1").props.fade_out.is_none());
    assert!(clip(&e, "r").props.fade_in.is_none());
    assert!(clip(&e, "r").props.fade_out.is_some());
}

// ---------------------------------------------------------------------------------------
// Transitions
// ---------------------------------------------------------------------------------------

#[test]
fn a_crossfade_sits_on_the_cut_and_shows_both_clips() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    // Rien n'a bougé : la transition est posée sur la coupe.
    assert_eq!(clip(&e, "a").end(), s(3));
    assert_eq!(clip(&e, "b").timeline_start, s(3));
    // Au milieu (la coupe) : les deux plans, celui qui arrive au-dessus à moitié opaque.
    let layers = video_layers_at(seq(&e), s(3));
    let ids: Vec<&str> = layers.iter().map(|l| l.clip.0.as_str()).collect();
    assert_eq!(ids, vec!["a", "b"]);
    assert!((layers[1].opacity - 0.5).abs() < 0.05);
    // Le plan `a` lit sa matière APRÈS son point de sortie (4 s du média à 3 s de timeline).
    let Some(editor_core::playback::LayerContent::Media { source_time, .. }) =
        layers.first().map(|l| &l.content)
    else {
        panic!("calque média attendu");
    };
    assert_eq!(*source_time, s(4));
}

#[test]
fn the_linked_sound_gets_a_constant_power_crossfade() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Push,
        s(1),
    )]))
    .unwrap();
    let audio = &track(&e, AUDIO_TRACK).transitions;
    assert_eq!(audio.len(), 1);
    assert_eq!(audio[0].id.0, "t.a1");
    assert_eq!(audio[0].kind, TransitionKind::Crossfade);
    // À la coupe, chaque son est à −3 dB.
    let sources = audio_sources_at(seq(&e), s(3));
    assert_eq!(sources.len(), 2);
    for source in sources {
        assert!((db(source.gain) + 3.0).abs() < 0.2, "{}", db(source.gain));
    }
}

/// Trois plans ENTIERS : `a` finit avec le média (rien après), `b` commence au début du
/// sien (rien avant), `c` suit `b`. Sans marge autour de la coupe a/b.
fn whole_clips() -> Editor {
    let mut e = editor();
    e.dispatch(&tx(vec![
        clip_at("a", INTERVIEW, VIDEO_TRACK, s(0), s(7), s(3)),
        clip_at("b", INTERVIEW, VIDEO_TRACK, s(3), s(0), s(4)),
        clip_at("c", INTERVIEW, VIDEO_TRACK, s(7), s(2), s(2)),
    ]))
    .expect("trois plans");
    e
}

fn half(seconds_tenths: i64) -> Flicks {
    Flicks(s(1).0 * seconds_tenths / 10)
}

#[test]
fn a_transition_between_whole_clips_takes_its_seconds_inside_them() {
    let mut e = whole_clips();
    let before = seq(&e).duration();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    // `a` finit 0,5 s plus tôt, son début ne bouge pas.
    assert_eq!(clip(&e, "a").timeline_start, s(0));
    assert_eq!(clip(&e, "a").source_in, s(7));
    assert_eq!(clip(&e, "a").end(), s(3) - half(5));
    // `b` commence 0,5 s plus loin dans son média, collé à `a`, et finit 1 s plus tôt.
    assert_eq!(clip(&e, "b").source_in, half(5));
    assert_eq!(clip(&e, "b").timeline_start, s(3) - half(5));
    assert_eq!(clip(&e, "b").end(), s(7) - s(1));
    // Ce qui suit recule de 1 s.
    assert_eq!(clip(&e, "c").timeline_start, s(6));
    assert_eq!(seq(&e).duration(), before - s(1));
    // Le son lié reste synchrone avec sa vidéo.
    for id in ["a", "b", "c"] {
        let audio = clip(&e, &format!("{id}.a1"));
        let video = clip(&e, id);
        assert_eq!(audio.timeline_start, video.timeline_start, "{id}");
        assert_eq!(audio.duration, video.duration, "{id}");
        assert_eq!(audio.source_in, video.source_in, "{id}");
    }
    assert_eq!(track(&e, AUDIO_TRACK).transitions.len(), 1);
}

#[test]
fn the_middle_of_the_transition_mixes_the_original_end_of_a_and_start_of_b() {
    let mut e = whole_clips();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    let cut = clip(&e, "a").end();
    let layers = video_layers_at(seq(&e), cut);
    assert_eq!(layers.len(), 2);
    let source = |i: usize| match &layers[i].content {
        editor_core::playback::LayerContent::Media { source_time, .. } => *source_time,
        _ => panic!("calque média attendu"),
    };
    // Au milieu : `a` en est à 9,5 s de son média (la fin d'origine, 10 s, vient 0,5 s après),
    // `b` à 0,5 s (son début d'origine, 0 s, est passé 0,5 s avant).
    assert_eq!(source(0), s(10) - half(5));
    assert_eq!(source(1), half(5));
}

#[test]
fn clips_with_enough_media_do_not_move() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    assert_eq!(clip(&e, "a").end(), s(3));
    assert_eq!(clip(&e, "b").timeline_start, s(3));
    assert_eq!(clip(&e, "b").source_in, s(5));
}

#[test]
fn only_the_missing_part_is_taken_when_one_side_has_some_media() {
    let mut e = editor();
    // 1 s de matière après `a` (assez pour sa moitié), aucune avant `b` : `b` seul donne 0,5 s.
    e.dispatch(&tx(vec![
        clip_at("a", INTERVIEW, VIDEO_TRACK, s(0), s(5), s(4)),
        clip_at("b", INTERVIEW, VIDEO_TRACK, s(4), s(0), s(3)),
    ]))
    .unwrap();
    let a = clip(&e, "a").source_in + clip(&e, "a").duration;
    assert_eq!(a, s(9));
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    assert_eq!(clip(&e, "a").end(), s(4));
    assert_eq!(clip(&e, "b").source_in, half(5));
    assert_eq!(clip(&e, "b").timeline_start, s(4));
    assert_eq!(clip(&e, "b").end(), s(7) - half(5));
}

#[test]
fn a_clip_too_short_to_give_its_part_gets_a_shorter_transition() {
    let mut e = editor();
    // `b` ne dure que 0,5 s et n'a pas de matière avant : il peut donner 0,25 s au plus.
    e.dispatch(&tx(vec![
        clip_at("a", INTERVIEW, VIDEO_TRACK, s(0), s(5), s(3)),
        clip_at("b", INTERVIEW, VIDEO_TRACK, s(3), s(0), half(5)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(4),
    )]))
    .unwrap();
    let duration = track(&e, VIDEO_TRACK).transitions[0].duration;
    assert!(duration < s(4) && duration >= Flicks::from_frame(1, fps30()));
    assert!(clip(&e, "b").duration >= Flicks::from_frame(1, fps30()));
}

#[test]
fn one_undo_restores_positions_trims_and_the_missing_transition() {
    let mut e = whole_clips();
    let before = e.project().clone();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    e.undo().unwrap();
    assert_eq!(e.project(), &before);
}

#[test]
fn a_transition_disappears_with_its_cut_and_follows_a_split() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Wipe,
        s(1),
    )]))
    .unwrap();
    // Couper `a` : la transition part maintenant de sa moitié droite.
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("a"),
        at: s(1),
        new_id: ClipId::new("a2"),
    })]))
    .unwrap();
    let t = &track(&e, VIDEO_TRACK).transitions[0];
    assert_eq!((t.from.0.as_str(), t.to.0.as_str()), ("a2", "b"));
    // Déplacer `b` ailleurs : plus de coupe, plus de transition (son fondu audio non plus).
    e.dispatch(&tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new("b"),
        track: None,
        at: s(20),
    })]))
    .unwrap();
    assert!(track(&e, VIDEO_TRACK).transitions.is_empty());
    assert!(track(&e, AUDIO_TRACK).transitions.is_empty());
    e.undo().unwrap();
    assert_eq!(track(&e, VIDEO_TRACK).transitions.len(), 1);
}

#[test]
fn trimming_into_the_transition_shortens_it() {
    let mut e = editor();
    // `a` = média 6-9 s : 1 s de matière après sa fin, donc 2 s de transition au plus.
    e.dispatch(&tx(vec![
        clip_at("a", INTERVIEW, VIDEO_TRACK, s(0), s(6), s(3)),
        clip_at("b", INTERVIEW, VIDEO_TRACK, s(3), s(2), s(4)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(2),
    )]))
    .unwrap();
    // Rouler la coupe d'une demi-seconde : `a` n'a plus que 0,5 s de matière après sa fin.
    e.dispatch(&tx(vec![Command::RollEdit(RollEdit {
        clip: ClipId::new("a"),
        delta: Flicks(s(1).0 / 2),
    })]))
    .unwrap();
    let t = &track(&e, VIDEO_TRACK).transitions[0];
    assert_eq!(t.duration, s(1));
}

#[test]
fn transition_params_change_and_audio_follows_the_duration() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SetTransitionParams(
        SetTransitionParams {
            transition: TransitionId::new("t"),
            kind: Some(TransitionKind::Slide),
            duration: Some(Flicks(s(1).0 / 2)),
            direction: Some(TransitionDirection::Up),
            easing: None,
        },
    )]))
    .unwrap();
    let video = &track(&e, VIDEO_TRACK).transitions[0];
    assert_eq!(video.kind, TransitionKind::Slide);
    assert_eq!(video.direction, TransitionDirection::Up);
    assert_eq!(
        track(&e, AUDIO_TRACK).transitions[0].duration,
        video.duration
    );
    e.dispatch(&tx(vec![Command::RemoveTransition(RemoveTransition {
        transitions: vec![TransitionId::new("t")],
    })]))
    .unwrap();
    assert!(track(&e, VIDEO_TRACK).transitions.is_empty());
    assert!(track(&e, AUDIO_TRACK).transitions.is_empty());
}

#[test]
fn a_dip_to_black_darkens_then_shows_the_next_clip() {
    let mut e = two_shots();
    e.dispatch(&tx(vec![add_transition(
        "t",
        "a",
        TransitionKind::DipToBlack,
        s(2),
    )]))
    .unwrap();
    let before = video_layers_at(seq(&e), Flicks(s(3).0 - s(1).0 / 2));
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].clip.0, "a");
    assert!(before[0].tint[3] > 0.2);
    let after = video_layers_at(seq(&e), Flicks(s(3).0 + s(1).0 / 2));
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].clip.0, "b");
}

#[test]
fn audio_tracks_only_take_crossfades() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        clip_at("m1", MUSIC, AUDIO_TRACK, s(0), s(5), s(5)),
        clip_at("m2", MUSIC, AUDIO_TRACK, s(5), s(20), s(5)),
    ]))
    .unwrap();
    let push = e.dispatch(&tx(vec![add_transition(
        "t",
        "m1",
        TransitionKind::Push,
        s(1),
    )]));
    assert!(matches!(push, Err(CommandError::OutOfRange { .. })));
    e.dispatch(&tx(vec![add_transition(
        "t",
        "m1",
        TransitionKind::Crossfade,
        s(1),
    )]))
    .unwrap();
}

// ---------------------------------------------------------------------------------------
// Vitesse
// ---------------------------------------------------------------------------------------

#[test]
fn double_speed_halves_the_clip_and_its_sound_with_ripple() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![add_clip("next", LOGO, VIDEO_TRACK, s(10))]))
        .unwrap();
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate: 2.0,
        ripple: true,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "c1").duration, s(5));
    assert_eq!(clip(&e, "c1.a1").duration, s(5));
    assert_eq!(clip(&e, "next").timeline_start, s(5));
    // 1 s de timeline = 2 s de média, image et son.
    assert_eq!(clip(&e, "c1").source_time_at(s(1)), s(2));
    assert_eq!(audio_sources_at(seq(&e), s(1))[0].source_time, s(2));
}

#[test]
fn slow_motion_without_ripple_stops_at_the_next_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![
        clip_at("c1", INTERVIEW, VIDEO_TRACK, s(0), s(0), s(4)),
        add_clip("next", LOGO, VIDEO_TRACK, s(6)),
    ]))
    .unwrap();
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate: 0.5,
        ripple: false,
    })]))
    .unwrap();
    assert_eq!(clip(&e, "c1").duration, s(6));
    assert_eq!(clip(&e, "next").timeline_start, s(6));
}

#[test]
fn speeds_outside_10_to_1000_percent_are_refused() {
    let mut e = editor_with_interview();
    for rate in [0.05, 11.0, f32::NAN] {
        let result = e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
            clips: vec![ClipId::new("c1")],
            rate,
            ripple: true,
        })]));
        assert!(result.is_err(), "{rate}");
    }
}

#[test]
fn trimming_a_fast_clip_moves_its_media_at_its_speed() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate: 2.0,
        ripple: true,
    })]))
    .unwrap();
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::Start,
        delta: s(1),
        ripple: false,
    })]))
    .unwrap();
    // 1 s de timeline à 200 % = 2 s de média.
    assert_eq!(clip(&e, "c1").source_in, s(2));
}

#[test]
fn speed_is_refused_on_a_text_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("t"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: None,
        text: "Hi".into(),
        style: None,
        position: None,
        mode: None,
    })]))
    .unwrap();
    let result = e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("t")],
        rate: 2.0,
        ripple: true,
    })]));
    assert!(matches!(result, Err(CommandError::WrongClipKind { .. })));
}

// ---------------------------------------------------------------------------------------
// Recadrage
// ---------------------------------------------------------------------------------------

#[test]
fn crop_and_rounded_corners_reach_the_rendered_layer() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetCrop(SetCrop {
        clips: vec![ClipId::new("c1")],
        crop: CropPatch {
            left: Some(0.1),
            right: Some(0.2),
            radius: Some(0.5),
            ..Default::default()
        },
    })]))
    .unwrap();
    let layer = &video_layers_at(seq(&e), s(1))[0];
    assert_eq!(layer.crop.left, 0.1);
    assert_eq!(layer.crop.radius, 0.5);
}

#[test]
fn a_crop_that_hides_everything_is_refused() {
    let mut e = editor_with_interview();
    let result = e.dispatch(&tx(vec![Command::SetCrop(SetCrop {
        clips: vec![ClipId::new("c1")],
        crop: CropPatch {
            left: Some(0.6),
            right: Some(0.6),
            ..Default::default()
        },
    })]));
    assert!(matches!(result, Err(CommandError::OutOfRange { .. })));
}

// ---------------------------------------------------------------------------------------
// Fichier : un projet d'avant V4 se charge sans migration
// ---------------------------------------------------------------------------------------

#[test]
fn a_project_saved_before_v4_loads_with_default_fades_speed_and_transitions() {
    let e = two_shots();
    let mut json: serde_json::Value = serde_json::to_value(e.project()).unwrap();
    // Retire tous les champs ajoutés en V4.
    for sequence in json["sequences"].as_array_mut().unwrap() {
        sequence.as_object_mut().unwrap().remove("micro_fades");
        for track in sequence["tracks"].as_array_mut().unwrap() {
            track.as_object_mut().unwrap().remove("transitions");
            for clip in track["clips"].as_array_mut().unwrap() {
                let props = clip["props"].as_object_mut().unwrap();
                for field in ["fade_in", "fade_out", "crop", "speed", "reversed"] {
                    props.remove(field);
                }
            }
        }
    }
    let loaded: Project = serde_json::from_value(json).unwrap();
    assert_eq!(&loaded, e.project());
    assert_eq!(loaded.format_version, FORMAT_VERSION);
}

#[test]
fn the_blur_transition_blurs_both_clips_most_at_its_middle() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        Command::TrimClip(TrimClip {
            clip: ClipId::new("c1"),
            edge: Edge::End,
            delta: Flicks(0) - s(5),
            ripple: false,
        }),
        // Le second plan part de 2 s dans le média : de la matière avant la coupe.
        Command::AddClip(AddClip {
            id: ClipId::new("c2"),
            media: MediaId::new(INTERVIEW),
            track: TrackId::new(VIDEO_TRACK),
            at: s(5),
            source_in: Some(s(2)),
            duration: Some(s(5)),
            mode: None,
        }),
    ]))
    .unwrap();
    let added = e.dispatch(&tx(vec![Command::AddTransition(AddTransition {
        id: TransitionId::new("t"),
        clip: ClipId::new("c1"),
        kind: editor_core::transitions::TransitionKind::Blur,
        duration: Some(s(1)),
        direction: None,
        easing: Some(Easing::Linear),
        with_audio: None,
    })]));
    added.unwrap();
    let seq = e.project().active().unwrap();
    let radius = |t: Flicks| {
        video_layers_at(seq, t)
            .iter()
            .map(|l| l.blur)
            .fold(0.0f32, f32::max)
    };
    let middle = radius(s(5));
    assert!((middle - 40.0).abs() < 1.0, "rayon au milieu : {middle}");
    assert!(radius(s(5) - Flicks(editor_core::time::FLICKS_PER_SECOND * 2 / 5)) < middle);
}

#[test]
fn a_sped_up_clip_shows_the_same_image_on_both_sides_of_a_split() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate: 2.0,
        ripple: true,
    })]))
    .unwrap();
    let before = clip(&e, "c1").source_time_at(s(3));
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: s(2),
        new_id: ClipId::new("r"),
    })]))
    .unwrap();
    assert_eq!(clip(&e, "r").source_time_at(s(1)), before);
}

// ---------------------------------------------------------------------------------------
// Durée après un changement de vitesse (0.5-C : arrondie à l'image inférieure avant)
// ---------------------------------------------------------------------------------------

/// Éditeur dont la séquence est à `fps`, avec `n` images de cette cadence de l'interview
/// posées à 0.
fn clip_of_frames(fps: editor_core::Rational, n: i64) -> Editor {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::SetSequenceSettings(
        SetSequenceSettings {
            width: None,
            height: None,
            fps: Some(fps),
            auto_settings: Some(false),
            conform: None,
            micro_fades: None,
        },
    )]))
    .expect("cadence de la séquence");
    e.dispatch(&tx(vec![clip_at(
        "c1",
        INTERVIEW,
        VIDEO_TRACK,
        s(0),
        s(0),
        Flicks::from_frame(n, fps),
    )]))
    .expect("clip de n images");
    e
}

fn set_speed(e: &mut Editor, rate: f32) {
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate,
        ripple: true,
    })]))
    .expect("nouvelle vitesse");
}

/// `n` images lues à `num/den` × : l'image la plus proche de `n × den / num` (une moitié
/// arrondie au-dessus), calculée en entiers.
fn nearest_frames(n: i64, num: i64, den: i64) -> i64 {
    (2 * n * den + num) / (2 * num)
}

#[test]
fn a_new_speed_gives_the_duration_rounded_to_the_nearest_frame() {
    let rates: [(f32, i64, i64); 5] = [
        (0.5, 1, 2),
        (0.33, 33, 100),
        (2.0, 2, 1),
        (1.5, 3, 2),
        (0.8, 4, 5),
    ];
    let cadences = [
        (24, 1),
        (25, 1),
        (30, 1),
        (60, 1),
        (24_000, 1001),
        (30_000, 1001),
    ];
    let mut wrong = Vec::new();
    for (num, den) in cadences {
        let fps = editor_core::Rational::new_unchecked(num, den);
        for n in [1, 7, 33, 100, 149] {
            for (rate, r_num, r_den) in rates {
                let mut e = clip_of_frames(fps, n);
                set_speed(&mut e, rate);
                let got = clip(&e, "c1").duration;
                let expected = Flicks::from_frame(nearest_frames(n, r_num, r_den).max(1), fps);
                if got != expected {
                    wrong.push(format!(
                        "{num}/{den} i/s, {n} images à {rate} : {} images au lieu de {}",
                        got.to_frame_nearest(fps),
                        expected.to_frame_nearest(fps)
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn slowing_down_then_back_to_normal_speed_gives_back_the_same_duration() {
    let fps = editor_core::Rational::new_unchecked(30_000, 1001);
    for n in [33, 100, 149] {
        let mut e = clip_of_frames(fps, n);
        set_speed(&mut e, 0.33);
        set_speed(&mut e, 1.0);
        assert_eq!(
            clip(&e, "c1").duration,
            Flicks::from_frame(n, fps),
            "{n} images"
        );
    }
}

#[test]
fn a_slowed_clip_that_ends_on_the_media_end_stops_at_its_last_whole_frame() {
    // Toute l'interview (300 images) à 0,7 × : 428,57 images ; la 429e lirait après la fin
    // du média.
    let mut e = editor_with_interview();
    set_speed(&mut e, 0.7);
    assert_eq!(clip(&e, "c1").duration, frames(428));
    let c1 = clip(&e, "c1");
    assert!(c1.source_in + c1.source_span() <= s(10));
}
