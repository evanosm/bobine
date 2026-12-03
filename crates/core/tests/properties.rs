//! Test de propriétés (knowledge/02) : une suite ALÉATOIRE de commandes ne viole jamais les
//! invariants, une commande refusée ne change rien, et tout annuler ramène à l'état initial.
//!
//! `proptest` génère des centaines de scénarios ; en cas d'échec, il réduit automatiquement
//! le scénario au plus petit exemple qui casse, et l'affiche.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::apply_transaction;
use editor_core::command::*;
use editor_core::graphics::TextStylePatch;
use editor_core::ids::*;
use editor_core::model::{Project, PropPath, PropValue};
use editor_core::transitions::TransitionKind;
use editor_core::{Editor, Flicks};
use proptest::prelude::*;

/// Une action abstraite. Les clips et pistes sont désignés par un numéro, converti au moment
/// de l'exécution en un objet qui existe (ou pas : les ids inconnus testent aussi les erreurs).
#[derive(Debug, Clone)]
enum Op {
    Add {
        media: u8,
        track: u8,
        at: i64,
    },
    Move {
        clip: u8,
        track: Option<u8>,
        at: i64,
    },
    Trim {
        clip: u8,
        start: bool,
        delta: i64,
        ripple: bool,
    },
    Split {
        clip: u8,
        at: i64,
    },
    Delete {
        clip: u8,
        ripple: bool,
    },
    RippleRange {
        start: i64,
        len: i64,
        all_tracks: bool,
    },
    Enable {
        clip: u8,
        enabled: bool,
    },
    Volume {
        clip: u8,
        db: i8,
    },
    Key {
        clip: u8,
        time: i64,
        value: u8,
    },
    AddTrack {
        video: bool,
    },
    Lock {
        track: u8,
        locked: bool,
    },
    Unlink {
        clip: u8,
    },
    /// Placement en insertion ou en écrasement (M3).
    Place {
        media: u8,
        track: u8,
        at: i64,
        insert: bool,
    },
    Duplicate {
        clip: u8,
        at: i64,
        insert: bool,
    },
    Roll {
        clip: u8,
        delta: i64,
    },
    Slip {
        clip: u8,
        delta: i64,
    },
    Slide {
        clip: u8,
        delta: i64,
    },
    Lift {
        start: i64,
        len: i64,
    },
    /// Changement de format ou de cadence à tout moment (V1).
    Format {
        vertical: bool,
        fps: u8,
        strategy: u8,
    },
    /// Plage favorite sur un média (dérush, V1).
    Favorite {
        media: u8,
        start: i64,
        len: i64,
    },
    /// Texte posé (V3), en place libre, en insertion ou en écrasement.
    Graphic {
        track: u8,
        at: i64,
        mode: u8,
    },
    /// Style d'un texte (V3) : taille et révélation animée.
    TextStyle {
        clip: u8,
        size: u8,
        reveal: u8,
    },
    /// V4 : fondu, transition (pose, réglage, retrait), vitesse, rampe, inverse, arrêt sur
    /// image, recadrage.
    Retouch {
        kind: u8,
        clip: u8,
        value: u8,
    },
    Undo,
    Redo,
}

/// Les temps sont en frames (30 fps) pour rester dans des valeurs utiles.
fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..3u8, 0..4u8, 0..600i64).prop_map(|(media, track, at)| Op::Add { media, track, at }),
        2 => (0..8u8, proptest::option::of(0..4u8), 0..600i64).prop_map(|(clip, track, at)| Op::Move { clip, track, at }),
        2 => (0..8u8, any::<bool>(), -90..90i64, any::<bool>()).prop_map(|(clip, start, delta, ripple)| Op::Trim { clip, start, delta, ripple }),
        2 => (0..8u8, 0..600i64).prop_map(|(clip, at)| Op::Split { clip, at }),
        1 => (0..8u8, any::<bool>()).prop_map(|(clip, ripple)| Op::Delete { clip, ripple }),
        2 => (0..600i64, 1..120i64, any::<bool>()).prop_map(|(start, len, all_tracks)| Op::RippleRange { start, len, all_tracks }),
        1 => (0..8u8, any::<bool>()).prop_map(|(clip, enabled)| Op::Enable { clip, enabled }),
        1 => (0..8u8, -60..12i8).prop_map(|(clip, db)| Op::Volume { clip, db }),
        1 => (0..8u8, 0..300i64, 50..200u8).prop_map(|(clip, time, value)| Op::Key { clip, time, value }),
        1 => any::<bool>().prop_map(|video| Op::AddTrack { video }),
        1 => (0..4u8, any::<bool>()).prop_map(|(track, locked)| Op::Lock { track, locked }),
        1 => (0..8u8).prop_map(|clip| Op::Unlink { clip }),
        2 => (0..3u8, 0..4u8, 0..600i64, any::<bool>()).prop_map(|(media, track, at, insert)| Op::Place { media, track, at, insert }),
        1 => (0..8u8, 0..600i64, any::<bool>()).prop_map(|(clip, at, insert)| Op::Duplicate { clip, at, insert }),
        1 => (0..8u8, -60..60i64).prop_map(|(clip, delta)| Op::Roll { clip, delta }),
        1 => (0..8u8, -60..60i64).prop_map(|(clip, delta)| Op::Slip { clip, delta }),
        1 => (0..8u8, -60..60i64).prop_map(|(clip, delta)| Op::Slide { clip, delta }),
        1 => (0..600i64, 1..120i64).prop_map(|(start, len)| Op::Lift { start, len }),
        1 => (any::<bool>(), 0..3u8, 0..3u8).prop_map(|(vertical, fps, strategy)| Op::Format { vertical, fps, strategy }),
        1 => (0..3u8, 0..300i64, 1..60i64).prop_map(|(media, start, len)| Op::Favorite { media, start, len }),
        2 => (0..4u8, 0..600i64, 0..3u8).prop_map(|(track, at, mode)| Op::Graphic { track, at, mode }),
        1 => (0..8u8, 1..200u8, 0..=100u8).prop_map(|(clip, size, reveal)| Op::TextStyle { clip, size, reveal }),
        4 => (0..6u8, 0..8u8, 0..=255u8).prop_map(|(kind, clip, value)| Op::Retouch { kind, clip, value }),
        1 => Just(Op::Undo),
        1 => Just(Op::Redo),
    ]
}

fn all_clips(p: &Project) -> Vec<ClipId> {
    p.active()
        .map(|s| {
            s.tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .map(|c| c.id.clone())
                .collect()
        })
        .unwrap_or_default()
}

fn all_tracks(p: &Project) -> Vec<TrackId> {
    p.active()
        .map(|s| s.tracks.iter().map(|t| t.id.clone()).collect())
        .unwrap_or_default()
}

/// Choisit le n-ième objet existant, ou un id inexistant si la liste est vide.
fn pick<T: Clone>(items: &[T], n: u8, missing: T) -> T {
    if items.is_empty() {
        missing
    } else {
        items[n as usize % items.len()].clone()
    }
}

fn to_command(p: &Project, op: &Op, step: usize) -> Option<Command> {
    let clips = all_clips(p);
    let tracks = all_tracks(p);
    let clip = |n| pick(&clips, n, ClipId::new("missing"));
    let track = |n| pick(&tracks, n, TrackId::new("missing"));
    let f = frames;
    Some(match op {
        Op::Add {
            media,
            track: t,
            at,
        } => {
            let media = [INTERVIEW, MUSIC, LOGO][*media as usize];
            add_clip(&format!("c{step}"), media, &track(*t).0, f(*at))
        }
        Op::Move {
            clip: c,
            track: t,
            at,
        } => Command::MoveClip(MoveClip {
            clip: clip(*c),
            track: t.map(track),
            at: f(*at),
        }),
        Op::Trim {
            clip: c,
            start,
            delta,
            ripple,
        } => Command::TrimClip(TrimClip {
            clip: clip(*c),
            edge: if *start { Edge::Start } else { Edge::End },
            delta: f(*delta),
            ripple: *ripple,
        }),
        Op::Split { clip: c, at } => Command::SplitClip(SplitClip {
            clip: clip(*c),
            at: f(*at),
            new_id: ClipId::new(format!("s{step}")),
        }),
        Op::Delete { clip: c, ripple } => Command::DeleteClips(DeleteClips {
            clips: vec![clip(*c)],
            ripple: *ripple,
        }),
        Op::RippleRange {
            start,
            len,
            all_tracks,
        } => Command::RippleDeleteRange(RippleDeleteRange {
            tracks: if *all_tracks {
                tracks.clone()
            } else {
                tracks.iter().take(1).cloned().collect()
            },
            start: f(*start),
            end: f(start + len),
            id_prefix: format!("r{step}"),
        }),
        Op::Enable { clip: c, enabled } => Command::SetClipEnabled(SetClipEnabled {
            clips: vec![clip(*c)],
            enabled: *enabled,
        }),
        Op::Volume { clip: c, db } => Command::SetClipProp(SetClipProp {
            clip: clip(*c),
            prop: PropPath::VolumeDb,
            value: PropValue::Number(f32::from(*db)),
        }),
        Op::Key {
            clip: c,
            time,
            value,
        } => Command::SetKeyframe(SetKeyframe {
            clip: clip(*c),
            prop: PropPath::Scale,
            time: f(*time),
            value: PropValue::Number(f32::from(*value) / 100.0),
            easing: None,
        }),
        Op::AddTrack { video } => Command::AddTrack(AddTrack {
            id: TrackId::new(format!("t{step}")),
            kind: if *video {
                editor_core::model::TrackKind::Video
            } else {
                editor_core::model::TrackKind::Audio
            },
            index: None,
            name: None,
        }),
        Op::Lock { track: t, locked } => Command::SetTrackState(SetTrackState {
            track: track(*t),
            muted: None,
            solo: None,
            locked: Some(*locked),
            name: None,
            volume_db: None,
            pan: None,
            role: None,
            ducking: None,
        }),
        Op::Unlink { clip: c } => Command::UnlinkClips(UnlinkClips {
            clips: vec![clip(*c)],
        }),
        Op::Place {
            media,
            track: t,
            at,
            insert,
        } => Command::AddClip(AddClip {
            id: ClipId::new(format!("p{step}")),
            media: MediaId::new([INTERVIEW, MUSIC, LOGO][*media as usize]),
            track: track(*t),
            at: f(*at),
            source_in: None,
            duration: Some(f(45)),
            mode: Some(if *insert {
                EditMode::Insert
            } else {
                EditMode::Overwrite
            }),
        }),
        Op::Graphic { track: t, at, mode } => {
            let mode = [EditMode::Free, EditMode::Insert, EditMode::Overwrite][*mode as usize];
            Command::AddTextClip(AddTextClip {
                id: ClipId::new(format!("g{step}")),
                track: track(*t),
                at: f(*at),
                duration: Some(f(40)),
                text: "un deux".into(),
                style: None,
                position: None,
                mode: Some(mode),
            })
        }
        Op::TextStyle {
            clip: c,
            size,
            reveal,
        } => {
            // Une fois sur deux une révélation (keyframe), sinon une taille.
            if reveal % 2 == 0 {
                Command::SetKeyframe(SetKeyframe {
                    clip: clip(*c),
                    prop: PropPath::TextReveal,
                    time: f(i64::from(*reveal) % 30),
                    value: PropValue::Number(f32::from(*reveal) / 100.0),
                    easing: None,
                })
            } else {
                Command::SetTextStyle(SetTextStyle {
                    clips: vec![clip(*c)],
                    style: TextStylePatch {
                        font_size: Some(f32::from(*size)),
                        ..Default::default()
                    },
                })
            }
        }
        Op::Duplicate {
            clip: c,
            at,
            insert,
        } => Command::DuplicateClip(DuplicateClip {
            clip: clip(*c),
            new_id: ClipId::new(format!("d{step}")),
            at: f(*at),
            track: None,
            mode: Some(if *insert {
                EditMode::Insert
            } else {
                EditMode::Overwrite
            }),
        }),
        Op::Roll { clip: c, delta } => Command::RollEdit(RollEdit {
            clip: clip(*c),
            delta: f(*delta),
        }),
        Op::Slip { clip: c, delta } => Command::SlipClip(SlipClip {
            clip: clip(*c),
            delta: f(*delta),
        }),
        Op::Slide { clip: c, delta } => Command::SlideClip(SlideClip {
            clip: clip(*c),
            delta: f(*delta),
        }),
        Op::Lift { start, len } => Command::LiftRange(LiftRange {
            tracks: tracks.clone(),
            start: f(*start),
            end: f(start + len),
            id_prefix: format!("l{step}"),
        }),
        Op::Format {
            vertical,
            fps,
            strategy,
        } => Command::SetSequenceSettings(SetSequenceSettings {
            width: Some(if *vertical { 1080 } else { 1920 }),
            height: Some(if *vertical { 1920 } else { 1080 }),
            fps: Some(match fps {
                0 => editor_core::Rational::new_unchecked(30, 1),
                1 => editor_core::Rational::new_unchecked(25, 1),
                _ => editor_core::Rational::new_unchecked(24000, 1001),
            }),
            auto_settings: None,
            conform: Some(match strategy {
                0 => ConformStrategy::Fit,
                1 => ConformStrategy::Fill,
                _ => ConformStrategy::KeepPixelSize,
            }),
            micro_fades: None,
        }),
        Op::Favorite { media, start, len } => Command::SetMediaRange(SetMediaRange {
            media: MediaId::new([INTERVIEW, MUSIC, LOGO][*media as usize % 3]),
            id: RangeId::new(format!("r{step}")),
            kind: editor_core::model::MediaRangeKind::Favorite,
            start: f(*start),
            end: f(start + len),
            label: None,
            group: None,
            by_ai: false,
        }),
        Op::Retouch {
            kind,
            clip: c,
            value,
        } => {
            let v = *value;
            match kind {
                0 => Command::SetClipFade(SetClipFade {
                    clips: vec![clip(*c)],
                    fade_in: Some(FadeChange {
                        duration: f(i64::from(v % 90)),
                        curve: None,
                    }),
                    fade_out: (v % 2 == 0).then(|| FadeChange {
                        duration: f(i64::from(v % 45)),
                        curve: Some(editor_core::fades::FadeCurve::Linear),
                    }),
                }),
                1 => Command::AddTransition(AddTransition {
                    id: TransitionId::new(format!("x{step}")),
                    clip: clip(*c),
                    kind: [
                        TransitionKind::Crossfade,
                        TransitionKind::Push,
                        TransitionKind::Wipe,
                        TransitionKind::DipToBlack,
                    ][usize::from(v % 4)],
                    duration: Some(f(i64::from(v % 40) + 1)),
                    direction: None,
                    easing: None,
                    with_audio: Some(v % 3 != 0),
                }),
                2 => {
                    let transitions: Vec<TransitionId> = p
                        .active()
                        .map(|s| {
                            s.tracks
                                .iter()
                                .flat_map(|t| t.transitions.iter())
                                .map(|t| t.id.clone())
                                .collect()
                        })
                        .unwrap_or_default();
                    let id = pick(&transitions, v, TransitionId::new("missing"));
                    if v % 2 == 0 {
                        Command::RemoveTransition(RemoveTransition {
                            transitions: vec![id],
                        })
                    } else {
                        Command::SetTransitionParams(SetTransitionParams {
                            transition: id,
                            kind: None,
                            duration: Some(f(i64::from(v % 60) + 1)),
                            direction: None,
                            easing: None,
                        })
                    }
                }
                3 => Command::SetClipSpeed(SetClipSpeed {
                    clips: vec![clip(*c)],
                    rate: [0.1, 0.5, 1.5, 2.0, 10.0, 0.25][usize::from(v % 6)],
                    ripple: v % 2 == 0,
                }),
                4 => Command::SetCrop(SetCrop {
                    clips: vec![clip(*c)],
                    crop: editor_core::crop::CropPatch {
                        left: Some(f32::from(v % 50) / 100.0),
                        top: Some(f32::from(v % 30) / 100.0),
                        radius: Some(f32::from(v) / 255.0),
                        ..Default::default()
                    },
                }),
                _ => Command::SetClipFade(SetClipFade {
                    clips: vec![clip(*c)],
                    fade_in: None,
                    fade_out: Some(FadeChange {
                        duration: f(i64::from(v)),
                        curve: None,
                    }),
                }),
            }
        }
        Op::Undo | Op::Redo => return None,
    })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 300, ..ProptestConfig::default() })]

    #[test]
    fn random_edits_never_break_invariants_and_undo_all_restores_the_start(ops in proptest::collection::vec(op(), 1..40)) {
        // État initial : médias déjà importés, historique vide.
        let mut editor = Editor::new(editor().project().clone());
        let start = editor.project().clone();

        for (step, op) in ops.iter().enumerate() {
            match op {
                Op::Undo => { let _ = editor.undo(); }
                Op::Redo => { let _ = editor.redo(); }
                _ => {
                    let Some(command) = to_command(editor.project(), op, step) else { continue };
                    let before = editor.project().clone();
                    let transaction = tx(vec![command]);
                    match editor.dispatch(&transaction) {
                        Ok(_) => {
                            // L'état obtenu doit être valide : rejouer une transaction neutre
                            // dessus repasse toute la vérification des invariants.
                            let noop = tx(vec![Command::SetClipEnabled(SetClipEnabled { clips: vec![], enabled: true })]);
                            prop_assert!(apply_transaction(editor.project(), &noop).is_ok(), "état invalide après {:?}", op);
                        }
                        Err(_) => prop_assert_eq!(editor.project(), &before, "un échec a modifié le projet : {:?}", op),
                    }
                }
            }
        }

        while editor.can_undo() {
            editor.undo().unwrap();
        }
        prop_assert_eq!(editor.project(), &start);
    }

    #[test]
    fn clip_positions_are_always_on_frame_boundaries(ops in proptest::collection::vec(op(), 1..25)) {
        let mut editor = editor();
        for (step, op) in ops.iter().enumerate() {
            if let Some(command) = to_command(editor.project(), op, step) {
                let _ = editor.dispatch(&tx(vec![command]));
            }
        }
        let seq = editor.project().active().unwrap().clone();
        for clip in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
            let aligned = |t: Flicks| Flicks::from_frame(t.to_frame_floor(seq.fps), seq.fps) == t;
            prop_assert!(aligned(clip.timeline_start), "{} commence hors frame", clip.id);
            prop_assert!(aligned(clip.duration), "{} dure un nombre non entier de frames", clip.id);
        }
    }
}
