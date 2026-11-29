//! E1 : courbe de vitesse (rampes), arrêt sur image, lecture inverse et son pendant la vitesse.
//! Les tests décrivent le comportement attendu.

mod common;

use common::*;
use editor_core::CommandError;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::persist::{load_project, save_project};
use editor_core::playback::{LayerContent, audio_sources_at, video_layers_at};
use editor_core::speed::{RetimeMode, Speed, SpeedPreset, SpeedSound};
use editor_core::{Editor, Flicks, Rational};

fn key(time: Flicks, value: f32, easing: Easing) -> Keyframe<f32> {
    Keyframe {
        tangents: None,
        time,
        value,
        easing,
    }
}

fn ms(n: i64) -> Flicks {
    Flicks(Flicks::from_seconds(1).0 * n / 1000)
}

/// L'interview (vidéo + son lié `c1.a1`) : `seconds` de média à partir de 0, sur une séquence
/// à la cadence `fps`.
fn interview_at(fps: Rational, seconds: i64) -> Editor {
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
    e.dispatch(&tx(vec![Command::AddClip(AddClip {
        id: ClipId::new("c1"),
        media: MediaId::new(INTERVIEW),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        source_in: Some(s(0)),
        duration: Some(s(seconds)),
        mode: None,
    })]))
    .expect("interview");
    e
}

fn curve(e: &mut Editor, keyframes: Vec<Keyframe<f32>>) -> Result<(), CommandError> {
    e.dispatch(&tx(vec![Command::SetSpeedCurve(SetSpeedCurve {
        clips: vec![ClipId::new("c1")],
        preset: None,
        keyframes: Some(keyframes),
        sound: None,
        ripple: true,
        keep_duration: false,
    })]))
    .map(|_| ())
}

fn preset(e: &mut Editor, preset: SpeedPreset, sound: Option<SpeedSound>) {
    e.dispatch(&tx(vec![Command::SetSpeedCurve(SetSpeedCurve {
        clips: vec![ClipId::new("c1")],
        preset: Some(preset),
        keyframes: None,
        sound,
        ripple: true,
        keep_duration: false,
    })]))
    .expect("préréglage posé");
}

fn shown_at(e: &Editor, time: Flicks) -> Flicks {
    let seq = e.project().active().expect("séquence");
    video_layers_at(seq, time)
        .into_iter()
        .find_map(|layer| match layer.content {
            LayerContent::Media { source_time, .. } => Some(source_time),
            _ => None,
        })
        .expect("une image")
}

fn sound_gain_at(e: &Editor, time: Flicks) -> Option<f32> {
    let seq = e.project().active().expect("séquence");
    audio_sources_at(seq, time).first().map(|a| a.gain)
}

const CADENCES: [(u32, u32); 6] = [
    (24, 1),
    (25, 1),
    (30, 1),
    (60, 1),
    (24_000, 1001),
    (30_000, 1001),
];

#[test]
fn a_speed_ramp_gives_its_exact_duration_to_the_nearest_frame_at_every_frame_rate() {
    let mut wrong = Vec::new();
    for (num, den) in CADENCES {
        let fps = Rational::new_unchecked(num, den);
        // 1× → 3× en ligne droite sur 2 s : `m` secondes de média sont lues en t, avec
        // t + t²/2 = m, soit t = √(1 + 2m) − 1 (2 s pour 4 s de média).
        let mut e = interview_at(fps, 4);
        let media = clip(&e, "c1").duration;
        curve(
            &mut e,
            vec![
                key(s(0), 1.0, Easing::Linear),
                key(s(2), 3.0, Easing::Linear),
            ],
        )
        .expect("rampe");
        let m = media.as_seconds_f64();
        let exact = (1.0 + 2.0 * m).sqrt() - 1.0;
        let frames = (exact * f64::from(num) / f64::from(den)).round() as i64;
        let expected = Flicks::from_frame(frames, fps);
        if clip(&e, "c1").duration != expected || clip(&e, "c1.a1").duration != expected {
            wrong.push(format!("{num}/{den} : rampe linéaire"));
        }
        // 0,5× tenu 1 s puis 2× : 0,5 s de média la 1re seconde, le reste deux fois plus vite,
        // soit exactement t = 1 + (m − 0,5) / 2 = (m + 1,5) / 2 (2,25 s pour 3 s de média).
        let mut e = interview_at(fps, 3);
        let media = clip(&e, "c1").duration;
        curve(
            &mut e,
            vec![key(s(0), 0.5, Easing::Hold), key(s(1), 2.0, Easing::Hold)],
        )
        .expect("paliers");
        let exact = Flicks((media.0 + ms(1500).0) / 2);
        let expected = Flicks::from_frame(exact.to_frame_nearest(fps), fps);
        if clip(&e, "c1").duration != expected {
            wrong.push(format!("{num}/{den} : paliers"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_preset_keeps_the_media_and_never_reads_past_its_end() {
    for (num, den) in CADENCES {
        let fps = Rational::new_unchecked(num, den);
        for p in SpeedPreset::ALL {
            // Toute l'interview : la matière va jusqu'à la fin du média.
            let mut e = interview_at(fps, 10);
            let media = clip(&e, "c1").duration;
            preset(&mut e, p, None);
            let c1 = clip(&e, "c1");
            let span = c1.source_span();
            assert!(span <= s(10), "{p:?} {num}/{den} : au-delà du média");
            // À une image près (lue à la vitesse de la fin), la même matière.
            let frame = Flicks::from_frame(1, fps);
            let rate_at_end = c1.props.speed.rate_at(c1.duration);
            let tolerance = Flicks((frame.0 as f64 * rate_at_end).ceil() as i64);
            assert!(
                (media - span).0.abs() <= tolerance.0,
                "{p:?} {num}/{den} : matière perdue"
            );
            assert_eq!(c1.duration, clip(&e, "c1.a1").duration, "son lié");
            assert_eq!(
                c1.duration,
                Flicks::from_frame(c1.duration.to_frame_nearest(fps), fps),
                "durée sur une image"
            );
        }
    }
}

#[test]
fn the_frame_shown_at_an_instant_follows_the_curve() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    curve(
        &mut e,
        vec![
            key(s(0), 1.0, Easing::Linear),
            key(s(2), 3.0, Easing::Linear),
        ],
    )
    .expect("rampe");
    // ∫₀¹ (1 + t) dt = 1,5 s de média lu après 1 s ; 4 s après 2 s.
    assert_eq!(shown_at(&e, s(1)), ms(1500));
    assert_eq!(shown_at(&e, ms(500)), ms(625));
    assert_eq!(clip(&e, "c1").local_at_source(ms(1500)), s(1));
}

#[test]
fn an_eased_ramp_is_slow_at_its_ends_and_reads_the_same_media_as_its_straight_version() {
    let mut eased = interview_at(Rational::new_unchecked(30, 1), 4);
    curve(
        &mut eased,
        vec![
            key(s(0), 1.0, Easing::EaseInOut),
            key(s(2), 3.0, Easing::Linear),
        ],
    )
    .expect("rampe adoucie");
    // La courbe en S est symétrique : même matière (4 s), même durée que la rampe droite.
    assert_eq!(clip(&eased, "c1").duration, s(2));
    // Elle démarre plus lentement : moins de média lu à 0,5 s que la droite (0,625 s).
    assert!(shown_at(&eased, ms(500)) < ms(625));
}

#[test]
fn splitting_a_ramped_clip_keeps_each_frame_in_place() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::Impact, None);
    let before: Vec<Flicks> = (1..8).map(|i| shown_at(&e, ms(i * 300))).collect();
    let whole = clip(&e, "c1").source_span();
    e.dispatch(&tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c1"),
        at: ms(1000),
        new_id: ClipId::new("r"),
    })]))
    .expect("coupe");
    let after: Vec<Flicks> = (1..8).map(|i| shown_at(&e, ms(i * 300))).collect();
    for (a, b) in before.iter().zip(&after) {
        assert!((*a - *b).0.abs() <= 1, "{a:?} {b:?}");
    }
    let parts = clip(&e, "c1").source_span() + clip(&e, "r").source_span();
    assert!((whole - parts).0.abs() <= 2);
}

#[test]
fn trimming_the_start_of_a_ramped_clip_keeps_the_curve_on_its_frames() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::SlowMiddle, None);
    let shown = shown_at(&e, s(3));
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::Start,
        delta: s(1),
        ripple: false,
    })]))
    .expect("rognage du début");
    assert_eq!(shown_at(&e, s(3)), shown);
}

#[test]
fn a_freeze_frame_holds_the_frame_and_pushes_the_rest_without_sound() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 6);
    e.dispatch(&tx(vec![Command::FreezeFrame(FreezeFrame {
        clip: ClipId::new("c1"),
        at: s(2),
        new_id: ClipId::new("still"),
        duration: Some(s(1)),
    })]))
    .expect("arrêt sur image");
    let still = clip(&e, "still");
    assert_eq!(still.props.speed, Speed::Freeze);
    assert_eq!((still.timeline_start, still.duration), (s(2), s(1)));
    // La même image pendant toute la seconde figée.
    assert_eq!(shown_at(&e, s(2)), s(2));
    assert_eq!(shown_at(&e, ms(2900)), s(2));
    // Le son s'arrête pendant l'arrêt, puis la suite reprend où elle en était.
    assert_eq!(sound_gain_at(&e, ms(2500)), None);
    assert_eq!(shown_at(&e, ms(3500)), ms(2500));
    assert!(sound_gain_at(&e, ms(3500)).is_some());
    let end = e.project().active().and_then(|seq| {
        seq.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .map(|c| c.end())
            .max()
    });
    assert_eq!(end, Some(s(7)));
}

#[test]
fn a_freeze_frame_refuses_an_instant_outside_the_clip_and_a_change_of_speed() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 6);
    let outside = e.dispatch(&tx(vec![Command::FreezeFrame(FreezeFrame {
        clip: ClipId::new("c1"),
        at: s(7),
        new_id: ClipId::new("still"),
        duration: None,
    })]));
    assert!(matches!(outside, Err(CommandError::NotInsideClip { .. })));
    e.dispatch(&tx(vec![Command::FreezeFrame(FreezeFrame {
        clip: ClipId::new("c1"),
        at: s(1),
        new_id: ClipId::new("still"),
        duration: None,
    })]))
    .expect("arrêt de 3 s par défaut");
    assert_eq!(clip(&e, "still").duration, s(3));
    let retimed = e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("still")],
        rate: 2.0,
        ripple: true,
    })]));
    assert!(matches!(retimed, Err(CommandError::WrongClipKind { .. })));
}

#[test]
fn a_reversed_clip_plays_its_media_from_the_end_with_its_sound() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    e.dispatch(&tx(vec![Command::ReverseClip(ReverseClip {
        clips: vec![ClipId::new("c1")],
        reversed: true,
    })]))
    .expect("lecture inverse");
    assert!(clip(&e, "c1.a1").props.reversed, "le son lié recule aussi");
    assert_eq!(shown_at(&e, s(0)), s(4) - Flicks(1));
    assert_eq!(shown_at(&e, s(3)), s(1) - Flicks(1));
    assert_eq!(clip(&e, "c1").material_range(), (s(0), s(4)));
    // Rogner la fin garde le début du clip (les dernières images du média).
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::End,
        delta: Flicks(0) - s(1),
        ripple: false,
    })]))
    .expect("rognage de la fin");
    assert_eq!(shown_at(&e, s(0)), s(4) - Flicks(1));
    // Remis à l'endroit : même matière, lue du début.
    e.dispatch(&tx(vec![Command::ReverseClip(ReverseClip {
        clips: vec![ClipId::new("c1")],
        reversed: false,
    })]))
    .expect("à l'endroit");
    assert_eq!(clip(&e, "c1").material_range(), (s(1), s(4)));
    assert_eq!(shown_at(&e, s(0)), s(1));
}

#[test]
fn a_reversed_clip_cannot_stretch_before_the_start_of_its_media() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    e.dispatch(&tx(vec![Command::ReverseClip(ReverseClip {
        clips: vec![ClipId::new("c1")],
        reversed: true,
    })]))
    .expect("lecture inverse");
    // La fin d'un clip inversé montre le début du média : rien au-delà.
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::End,
        delta: s(3),
        ripple: false,
    })]))
    .expect("rognage arrêté au bord");
    assert_eq!(clip(&e, "c1").duration, s(4));
}

#[test]
fn the_sound_is_cut_during_a_fast_edit_ramp_and_follows_a_slow_motion_by_default() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::Impact, None);
    assert_eq!(clip(&e, "c1.a1").props.speed_sound, SpeedSound::Mute);
    let middle = Flicks(clip(&e, "c1").duration.0 / 2);
    assert_eq!(sound_gain_at(&e, middle), Some(0.0));

    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::SlowMiddle, None);
    assert_eq!(clip(&e, "c1.a1").props.speed_sound, SpeedSound::Follow);
    let middle = Flicks(clip(&e, "c1").duration.0 / 2);
    assert!(sound_gain_at(&e, middle).is_some_and(|g| g > 0.9));
}

#[test]
fn a_cut_sound_comes_back_where_the_speed_is_normal_again() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::SlowMiddle, Some(SpeedSound::Mute));
    let duration = clip(&e, "c1").duration;
    // 100 % aux deux bouts : le son y est ; 30 % au milieu : coupé.
    assert!(sound_gain_at(&e, ms(5)).is_some_and(|g| g > 0.9));
    assert_eq!(sound_gain_at(&e, Flicks(duration.0 / 2)), Some(0.0));
    e.dispatch(&tx(vec![Command::SetSpeedSound(SetSpeedSound {
        clips: vec![ClipId::new("c1")],
        sound: SpeedSound::Follow,
    })]))
    .expect("son suivi");
    assert!(sound_gain_at(&e, Flicks(duration.0 / 2)).is_some_and(|g| g > 0.9));
}

#[test]
fn a_speed_curve_is_undone_in_one_step() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    let before = e.project().clone();
    preset(&mut e, SpeedPreset::RampUp, None);
    assert_ne!(e.project(), &before);
    e.undo().expect("annulation");
    assert_eq!(e.project(), &before);
    e.redo().expect("rétablir");
    assert!(matches!(clip(&e, "c1").props.speed, Speed::Curve { .. }));
}

#[test]
fn a_speed_curve_needs_a_preset_or_valid_keyframes() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let both = e.dispatch(&tx(vec![Command::SetSpeedCurve(SetSpeedCurve {
        clips: vec![ClipId::new("c1")],
        preset: Some(SpeedPreset::Impact),
        keyframes: Some(vec![]),
        sound: None,
        ripple: true,
        keep_duration: false,
    })]));
    assert!(both.is_err());
    let zero = curve(
        &mut e,
        vec![
            key(s(0), 0.0, Easing::Linear),
            key(s(1), 1.0, Easing::Linear),
        ],
    );
    assert!(zero.is_err(), "pas de vitesse nulle hors arrêt sur image");
    let fast = curve(
        &mut e,
        vec![
            key(s(0), 1.0, Easing::Linear),
            key(s(1), 20.0, Easing::Linear),
        ],
    );
    assert!(fast.is_err());
    let unsorted = curve(
        &mut e,
        vec![
            key(s(1), 1.0, Easing::Linear),
            key(s(0), 2.0, Easing::Linear),
        ],
    );
    assert!(unsorted.is_err());
}

#[test]
fn a_speed_curve_is_refused_on_a_text_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("title"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: Some(s(2)),
        text: "Bonjour".into(),
        style: None,
        position: None,
        mode: None,
    })]))
    .expect("titre");
    let result = e.dispatch(&tx(vec![Command::SetSpeedCurve(SetSpeedCurve {
        clips: vec![ClipId::new("title")],
        preset: Some(SpeedPreset::Impact),
        keyframes: None,
        sound: None,
        ripple: true,
        keep_duration: false,
    })]));
    assert!(matches!(result, Err(CommandError::WrongClipKind { .. })));
}

/// Enregistre le projet, modifie le JSON du clip `c1` par `edit`, puis tente de le rouvrir.
fn reopen_tampered(e: &Editor, name: &str, edit: impl FnOnce(&mut serde_json::Value)) -> bool {
    let dir = std::env::temp_dir().join("editor-core-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dossier");
    let path = dir.join("p.json");
    save_project(&path, e.project()).expect("enregistré");
    let mut value: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&path).expect("lu")).expect("JSON");
    let clip = value["sequences"][0]["tracks"][0]["clips"][0].clone();
    assert_eq!(clip["id"], "c1");
    edit(&mut value["sequences"][0]["tracks"][0]["clips"][0]);
    std::fs::write(&path, value.to_string()).expect("écrit");
    load_project(&path).is_ok()
}

/// Une retouche du JSON d'un clip.
type Edit = Box<dyn FnOnce(&mut serde_json::Value)>;

#[test]
fn a_received_project_with_a_hostile_speed_curve_is_refused() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::Impact, None);
    assert!(
        reopen_tampered(&e, "speed_ok", |_| {}),
        "le projet sain se rouvre"
    );
    let hostile: [(&str, Edit); 5] = [
        (
            "speed_zero",
            Box::new(|c| c["props"]["speed"]["keyframes"][1]["value"] = 0.0.into()),
        ),
        (
            "speed_huge",
            Box::new(|c| c["props"]["speed"]["keyframes"][0]["value"] = 1e30.into()),
        ),
        (
            "speed_unsorted",
            Box::new(|c| c["props"]["speed"]["keyframes"][2]["time"] = 0.into()),
        ),
        (
            "speed_single",
            Box::new(|c| {
                c["props"]["speed"]["keyframes"] = serde_json::json!([
                    {"time": 0, "value": 1.0, "easing": {"type": "linear"}}
                ])
            }),
        ),
        (
            // Une rampe trop lente pour la durée gardée lirait après la fin du média.
            "speed_beyond_media",
            Box::new(|c| c["duration"] = (Flicks::from_seconds(9).0).into()),
        ),
    ];
    for (name, edit) in hostile {
        assert!(!reopen_tampered(&e, name, edit), "{name} accepté");
    }
}

#[test]
fn a_received_project_with_a_reversed_clip_past_the_media_start_is_refused() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    e.dispatch(&tx(vec![Command::ReverseClip(ReverseClip {
        clips: vec![ClipId::new("c1")],
        reversed: true,
    })]))
    .expect("lecture inverse");
    assert!(reopen_tampered(&e, "reverse_ok", |_| {}));
    assert!(!reopen_tampered(&e, "reverse_hostile", |c| {
        c["source_in"] = (Flicks::from_seconds(1).0).into()
    }));
}

#[test]
fn a_project_saved_before_e1_loads_with_forward_playback_and_followed_sound() {
    let e = interview_at(Rational::new_unchecked(30, 1), 4);
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("before_e1");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dossier");
    let path = dir.join("p.json");
    save_project(&path, e.project()).expect("enregistré");
    let text = std::fs::read_to_string(&path).expect("lu");
    // Les valeurs par défaut ne s'écrivent pas : le fichier est celui d'avant E1.
    assert!(
        !text.contains("reversed") && !text.contains("speed_sound") && !text.contains("retime")
    );
    let loaded = load_project(&path).expect("rouvert");
    let c1 = loaded.sequences[0].tracks[0].clips[0].clone();
    assert!(!c1.props.reversed);
    assert_eq!(c1.props.speed_sound, SpeedSound::Follow);
    assert_eq!(c1.props.retime, RetimeMode::Repeat);
}

fn set_retime(e: &mut Editor, clip: &str, mode: RetimeMode) -> Result<(), CommandError> {
    e.dispatch(&tx(vec![Command::SetRetime(SetRetime {
        clips: vec![ClipId::new(clip)],
        mode,
    })]))
    .map(|_| ())
}

fn speed(e: &mut Editor, rate: f32) {
    e.dispatch(&tx(vec![Command::SetClipSpeed(SetClipSpeed {
        clips: vec![ClipId::new("c1")],
        rate,
        ripple: true,
    })]))
    .expect("vitesse");
}

/// `blend_until` du calque vidéo à `time` : `Some` = images mélangées par le rendu.
fn blend_until_at(e: &Editor, time: Flicks) -> Option<Flicks> {
    let seq = e.project().active().expect("séquence");
    video_layers_at(seq, time)
        .into_iter()
        .find_map(|layer| match layer.content {
            LayerContent::Media { blend_until, .. } => blend_until,
            _ => None,
        })
}

#[test]
fn frame_blending_is_set_on_a_media_clip_and_reaches_its_slow_motion_layers() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    speed(&mut e, 0.5);
    assert_eq!(blend_until_at(&e, s(1)), None, "images répétées par défaut");
    set_retime(&mut e, "c1", RetimeMode::Blend).expect("mélange posé");
    assert_eq!(clip(&e, "c1").props.retime, RetimeMode::Blend);
    // La matière du clip (4 s de média) borne l'image suivante mêlée.
    assert_eq!(blend_until_at(&e, s(1)), Some(s(4)));
}

#[test]
fn frame_blending_does_nothing_at_normal_speed_on_a_freeze_frame_or_backwards() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    set_retime(&mut e, "c1", RetimeMode::Blend).expect("mélange posé");
    assert_eq!(blend_until_at(&e, s(1)), None, "100 % : rien à mélanger");
    speed(&mut e, 0.5);
    e.dispatch(&tx(vec![Command::ReverseClip(ReverseClip {
        clips: vec![ClipId::new("c1")],
        reversed: true,
    })]))
    .expect("inversé");
    assert_eq!(
        blend_until_at(&e, s(1)),
        None,
        "à l'envers : images répétées"
    );
}

#[test]
fn frame_blending_is_refused_on_a_text_clip() {
    let mut e = editor();
    e.dispatch(&tx(vec![Command::AddTextClip(AddTextClip {
        id: ClipId::new("title"),
        track: TrackId::new(VIDEO_TRACK),
        at: s(0),
        duration: Some(s(2)),
        text: "Bonjour".into(),
        style: None,
        position: None,
        mode: None,
    })]))
    .expect("titre");
    let result = set_retime(&mut e, "title", RetimeMode::Blend);
    assert!(matches!(result, Err(CommandError::WrongClipKind { .. })));
}

#[test]
fn frame_blending_is_undone_in_one_step_and_saved_with_the_project() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let before = e.project().clone();
    set_retime(&mut e, "c1", RetimeMode::Blend).expect("mélange posé");
    e.undo().expect("annulation");
    assert_eq!(e.project(), &before);
    e.redo().expect("rétablir");
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("frame_blend");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dossier");
    let path = dir.join("p.json");
    save_project(&path, e.project()).expect("enregistré");
    let loaded = load_project(&path).expect("rouvert");
    let c1 = &loaded.sequences[0].tracks[0].clips[0];
    assert_eq!(c1.props.retime, RetimeMode::Blend);
}

// 0.6.5 : caler une image sur un temps fort, durée gardée, étirer, rogner la fin.

fn pin(e: &mut Editor, frame_at: Flicks, to: Flicks) -> Result<(), CommandError> {
    e.dispatch(&tx(vec![Command::PinSpeedFrame(PinSpeedFrame {
        clip: ClipId::new("c1"),
        frame_at,
        to,
    })]))
    .map(|_| ())
}

/// L'image montrée à `time` est celle qui commence à `frame` (à une image de 30 i/s près).
fn same_frame(shown: Flicks, frame: Flicks) -> bool {
    shown >= frame && shown - frame < Flicks::from_frame(1, Rational::new_unchecked(30, 1))
}

#[test]
fn pinning_a_frame_puts_it_on_the_beat_and_keeps_the_clip_length() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let impact = shown_at(&e, s(3));
    let span = clip(&e, "c1").source_span();
    pin(&mut e, s(3), ms(2500)).expect("épingle posée");
    assert!(same_frame(shown_at(&e, ms(2500)), impact));
    assert_eq!(clip(&e, "c1").duration, s(4));
    // La fin garde son image : même matière lue, jamais plus.
    let after = clip(&e, "c1").source_span();
    assert!(after <= span && span - after < ms(1), "{span:?} {after:?}");
    // Le son lié suit la même courbe.
    assert_eq!(clip(&e, "c1.a1").props.speed, clip(&e, "c1").props.speed);
    assert_eq!(clip(&e, "c1").props.speed.pins(), &[ms(2500)]);
}

#[test]
fn a_second_pin_does_not_move_the_first() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let impact = shown_at(&e, s(3));
    pin(&mut e, s(3), ms(2500)).expect("première épingle");
    let early = shown_at(&e, s(1));
    pin(&mut e, s(1), ms(600)).expect("seconde épingle");
    assert!(same_frame(shown_at(&e, ms(600)), early));
    assert!(same_frame(shown_at(&e, ms(2500)), impact));
    assert_eq!(clip(&e, "c1").duration, s(4));
}

#[test]
fn pinning_an_existing_pin_moves_it_with_its_frame() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let impact = shown_at(&e, s(3));
    pin(&mut e, s(3), ms(2500)).expect("épingle");
    pin(&mut e, ms(2500), s(2)).expect("épingle déplacée");
    assert!(same_frame(shown_at(&e, s(2)), impact));
    assert_eq!(clip(&e, "c1").props.speed.pins(), &[s(2)]);
}

#[test]
fn a_pin_that_needs_an_impossible_speed_is_refused() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let before = clip(&e, "c1").clone();
    // 3,9 s de média en 0,1 s : 39 fois plus vite.
    assert!(pin(&mut e, ms(3900), ms(100)).is_err());
    assert!(pin(&mut e, s(5), s(1)).is_err(), "hors du clip");
    assert_eq!(*clip(&e, "c1"), before);
}

#[test]
fn a_curve_edited_with_keep_duration_keeps_the_clip_length() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let keep = |keyframes: Vec<Keyframe<f32>>| {
        Command::SetSpeedCurve(SetSpeedCurve {
            clips: vec![ClipId::new("c1")],
            preset: None,
            keyframes: Some(keyframes),
            sound: None,
            ripple: true,
            keep_duration: true,
        })
    };
    e.dispatch(&tx(vec![keep(vec![
        key(s(0), 1.0, Easing::Linear),
        key(s(4), 2.0, Easing::Linear),
    ])]))
    .expect("courbe à durée gardée");
    assert_eq!(clip(&e, "c1").duration, s(4));
    assert_eq!(clip(&e, "c1").source_span(), s(6));
    // 10 fois plus vite sur 4 s : 40 s de média, le fichier en a 10.
    let too_far = e.dispatch(&tx(vec![keep(vec![
        key(s(0), 10.0, Easing::Linear),
        key(s(4), 10.0, Easing::Linear),
    ])]));
    assert!(too_far.is_err());
}

#[test]
fn a_preset_with_keep_duration_keeps_both_the_length_and_the_media() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    e.dispatch(&tx(vec![Command::SetSpeedCurve(SetSpeedCurve {
        clips: vec![ClipId::new("c1")],
        preset: Some(SpeedPreset::Impact),
        keyframes: None,
        sound: None,
        ripple: true,
        keep_duration: true,
    })]))
    .expect("préréglage à durée gardée");
    assert_eq!(clip(&e, "c1").duration, s(4));
    let span = clip(&e, "c1").source_span();
    assert!((span - s(4)).0.abs() < ms(1).0, "{span:?}");
}

#[test]
fn stretching_a_ramped_clip_keeps_its_media_and_its_shape() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::Impact, None);
    let before = clip(&e, "c1").clone();
    let half = shown_at(&e, Flicks(before.duration.0 / 2));
    let longer = Flicks(before.duration.0 * 2);
    e.dispatch(&tx(vec![Command::StretchClip(StretchClip {
        clip: ClipId::new("c1"),
        duration: longer,
        ripple: true,
    })]))
    .expect("clip étiré");
    let after = clip(&e, "c1");
    assert_eq!(after.duration, longer);
    assert!(after.source_span() <= before.source_span());
    assert!((before.source_span() - after.source_span()) < ms(1));
    let moved = shown_at(&e, Flicks(longer.0 / 2));
    assert!((moved - half).0.abs() < ms(1).0, "{half:?} {moved:?}");
    assert_eq!(clip(&e, "c1.a1").duration, longer);
}

#[test]
fn stretching_past_the_speed_limits_is_refused() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 4);
    let result = e.dispatch(&tx(vec![Command::StretchClip(StretchClip {
        clip: ClipId::new("c1"),
        duration: s(80),
        ripple: true,
    })]));
    assert!(result.is_err(), "4 s de média sur 80 s : 5 %");
}

#[test]
fn trimming_the_end_of_a_ramped_clip_cuts_its_curve_and_keeps_its_frames() {
    let mut e = interview_at(Rational::new_unchecked(30, 1), 10);
    preset(&mut e, SpeedPreset::Impact, None);
    let duration = clip(&e, "c1").duration;
    let before: Vec<Flicks> = (1..5).map(|i| shown_at(&e, ms(i * 300))).collect();
    e.dispatch(&tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c1"),
        edge: Edge::End,
        delta: Flicks(-(duration.0 / 2)),
        ripple: false,
    })]))
    .expect("fin rognée");
    let after: Vec<Flicks> = (1..5).map(|i| shown_at(&e, ms(i * 300))).collect();
    assert_eq!(before, after);
    let trimmed = clip(&e, "c1");
    let Speed::Curve { keyframes, .. } = &trimmed.props.speed else {
        panic!("toujours une courbe");
    };
    // Au plus un point après la fin : celui qui termine le segment coupé.
    let past = keyframes
        .iter()
        .filter(|k| k.time > trimmed.duration)
        .count();
    assert!(past <= 1, "{keyframes:?}");
}
