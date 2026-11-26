//! T2 : un geste coûte moins d'une image. Sur un projet d'une heure et 500 clips, appliquer une
//! transaction ET sérialiser le projet pour l'UI (l'événement `ProjectChanged`) tiennent sous 16 ms.
//!
//! Le budget ne vaut qu'en release (`just bench-dispatch`, lancé par la CI) : en debug le test
//! mesure et affiche sans échouer.

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::{Editor, Flicks};
use std::time::{Duration, Instant};

const RUSH: &str = "rush";
const CLIPS_PER_TRACK: i64 = 250;
const BUDGET: Duration = Duration::from_millis(16);

/// Un rush d'une heure découpé en 250 plans de 14,4 s, chacun avec son son lié : 500 clips, 1 h.
fn hour_long_project() -> Editor {
    let mut editor = editor();
    editor
        .dispatch(&tx(vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![ImportedAsset {
                    id: MediaId::new(RUSH),
                    path: "/media/rush".into(),
                    fingerprint: "fp-rush".into(),
                }],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(RUSH),
                info: MediaInfo {
                    kind: MediaKind::Video,
                    duration: s(3600),
                    width: 1920,
                    height: 1080,
                    fps: fps30(),
                    audio_streams: 1,
                },
            }),
        ]))
        .expect("import du rush");
    let shot = frames(432); // 14,4 s
    let commands = (0..CLIPS_PER_TRACK)
        .map(|i| {
            Command::AddClip(AddClip {
                id: ClipId::new(format!("c{i}")),
                media: MediaId::new(RUSH),
                track: TrackId::new(VIDEO_TRACK),
                at: Flicks(shot.0 * i),
                source_in: Some(Flicks(shot.0 * i)),
                duration: Some(shot),
                mode: None,
            })
        })
        .collect();
    editor.dispatch(&tx(commands)).expect("500 clips");
    editor
}

fn clip_count(editor: &Editor) -> usize {
    editor
        .project()
        .active()
        .map(|seq| seq.tracks.iter().map(|t| t.clips.len()).sum())
        .unwrap_or(0)
}

/// Durée d'un geste : la transaction, puis la sérialisation du projet envoyé à l'UI.
fn gesture(editor: &mut Editor, transaction: &Transaction) -> Duration {
    let started = Instant::now();
    editor.dispatch(transaction).expect("geste appliqué");
    let json = serde_json::to_string(editor.project()).expect("projet sérialisé");
    std::hint::black_box(json);
    started.elapsed()
}

/// Médiane de 15 répétitions (le geste est annulé entre deux mesures).
fn median(editor: &mut Editor, transaction: &Transaction) -> Duration {
    let mut times: Vec<Duration> = (0..15)
        .map(|_| {
            let time = gesture(editor, transaction);
            editor.undo().expect("annulation");
            time
        })
        .collect();
    times.sort();
    times[times.len() / 2]
}

fn check(name: &str, time: Duration) {
    eprintln!("geste « {name} » sur 1 h et 500 clips : {time:?}");
    if cfg!(debug_assertions) {
        return;
    }
    assert!(
        time < BUDGET,
        "« {name} » prend {time:?}, au-delà du budget de {BUDGET:?}"
    );
}

#[test]
fn a_gesture_on_an_hour_long_project_of_500_clips_stays_under_one_frame() {
    let mut editor = hour_long_project();
    assert_eq!(clip_count(&editor), 500);
    let last = format!("c{}", CLIPS_PER_TRACK - 1);

    let moved = tx(vec![Command::MoveClip(MoveClip {
        clip: ClipId::new(&last),
        track: None,
        at: s(3700),
    })]);
    check("déplacer", median(&mut editor, &moved));

    let split = tx(vec![Command::SplitClip(SplitClip {
        clip: ClipId::new("c125"),
        at: Flicks(frames(432).0 * 125 + frames(100).0),
        new_id: ClipId::new("cut"),
    })]);
    check("couper", median(&mut editor, &split));

    let ripple = tx(vec![Command::DeleteClips(DeleteClips {
        clips: vec![ClipId::new("c10")],
        ripple: true,
    })]);
    check("supprimer en refermant", median(&mut editor, &ripple));

    let trim = tx(vec![Command::TrimClip(TrimClip {
        clip: ClipId::new("c3"),
        edge: Edge::End,
        delta: Flicks(-frames(30).0),
        ripple: true,
    })]);
    check("rogner en refermant", median(&mut editor, &trim));
}
