//! Sauvegarde, journal et déterminisme (knowledge/02, critères d'acceptation).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::{Marker, MarkerColor, Project, PropPath, PropValue};
use editor_core::persist::*;
use editor_core::{Editor, Flicks};
use pretty_assertions::assert_eq;
use std::path::PathBuf;

/// Dossier temporaire propre à chaque test (supprimé au début, pas de dépendance en plus).
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join("editor-core-tests").join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Une session réaliste : montage, annulation, refaire, retour dans l'historique.
fn session() -> Vec<JournalAction> {
    let apply = |commands| JournalAction::Apply {
        transaction: tx(commands),
    };
    vec![
        apply(vec![Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: MediaId::new(INTERVIEW),
                path: "/i.mp4".into(),
                fingerprint: "f".into(),
            }],
        })]),
        apply(vec![Command::SetMediaInfo(SetMediaInfo {
            media: MediaId::new(INTERVIEW),
            info: editor_core::model::MediaInfo {
                kind: editor_core::model::MediaKind::Video,
                duration: s(10),
                width: 1920,
                height: 1080,
                fps: fps30(),
                audio_streams: 1,
            },
        })]),
        apply(vec![add_clip("c1", INTERVIEW, VIDEO_TRACK, s(0))]),
        apply(vec![Command::RippleDeleteRange(RippleDeleteRange {
            tracks: vec![TrackId::new(VIDEO_TRACK), TrackId::new(AUDIO_TRACK)],
            start: s(2),
            end: s(3),
            id_prefix: "silence".into(),
        })]),
        JournalAction::Undo,
        JournalAction::Redo,
        apply(vec![
            Command::SetKeyframe(SetKeyframe {
                clip: ClipId::new("c1"),
                prop: PropPath::Scale,
                time: Flicks::ZERO,
                value: PropValue::Number(1.0),
                easing: Some(editor_core::model::Easing::EaseInOut),
            }),
            Command::AddMarker(AddMarker {
                marker: Marker {
                    id: MarkerId::new("m1"),
                    time: s(1),
                    duration: Flicks::ZERO,
                    label: "Intro".into(),
                    color: MarkerColor::Green,
                    author: Some("Evan".into()),
                    resolved: false,
                    anchor: Default::default(),
                },
            }),
        ]),
        JournalAction::Undo,
        // Snapshots : 0 ouverture, 1 import (le probe n'ajoute pas d'étape), 2 clip, 3 coupe, 4 keyframe.
        JournalAction::GoTo { snapshot: 2 },
    ]
}

fn initial() -> Project {
    Project::new(ProjectId::new("p"), SequenceId::new("s"))
}

#[test]
fn saving_then_loading_gives_the_exact_same_project() {
    let mut editor = Editor::new(initial());
    for action in session() {
        perform(&mut editor, &action).unwrap();
    }
    // On recharge l'état le plus riche (avec keyframes et marqueur).
    editor.redo().unwrap();
    editor.redo().unwrap();

    let path = temp_dir("round_trip").join("projet.editor.json");
    save_project(&path, editor.project()).unwrap();
    assert_eq!(&load_project(&path).unwrap(), editor.project());
}

#[test]
fn saving_leaves_no_temporary_file() {
    let dir = temp_dir("atomic");
    save_project(&dir.join("p.json"), &initial()).unwrap();
    let files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(files, vec!["p.json"]);
}

#[test]
fn a_project_from_a_newer_version_is_refused() {
    let path = temp_dir("too_new").join("p.json");
    let mut project = initial();
    project.format_version = 999;
    std::fs::write(&path, serde_json::to_string(&project).unwrap()).unwrap();
    assert!(matches!(
        load_project(&path),
        Err(PersistError::TooNew { found: 999, .. })
    ));
}

/// Enregistre `initial()`, modifie son JSON par `edit`, puis tente de le rouvrir.
fn load_tampered(
    name: &str,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<(), PersistError> {
    let path = temp_dir(name).join("p.json");
    let mut value = serde_json::to_value(initial()).unwrap();
    edit(&mut value);
    std::fs::write(&path, value.to_string()).unwrap();
    load_project(&path).map(|_| ())
}

#[test]
fn a_shared_project_with_a_zero_frame_rate_denominator_is_refused() {
    let result = load_tampered("zero_den", |v| v["settings"]["fps"]["den"] = 0.into());
    assert!(matches!(result, Err(PersistError::Json { .. })));
    let result = load_tampered("zero_num", |v| v["settings"]["fps"]["num"] = 0.into());
    assert!(matches!(result, Err(PersistError::Invalid { .. })));
}

#[test]
fn a_shared_project_with_a_giant_size_or_no_sample_rate_is_refused() {
    let result = load_tampered("giant", |v| v["settings"]["width"] = 100_000.into());
    assert!(matches!(result, Err(PersistError::Invalid { .. })));
    let result = load_tampered("no_rate", |v| v["settings"]["sample_rate"] = 0.into());
    assert!(matches!(result, Err(PersistError::Invalid { .. })));
}

#[test]
fn a_shared_project_with_a_huge_time_is_refused() {
    let result = load_tampered("huge_time", |v| {
        v["settings"]["still_image_duration"] = i64::MAX.into();
    });
    assert!(matches!(result, Err(PersistError::Invalid { .. })));
}

#[test]
fn a_shared_project_whose_fingerprint_is_a_path_is_refused() {
    for fingerprint in ["../../x", "/abs/path", "a\\b"] {
        let result = load_tampered("bad_fingerprint", |v| {
            v["media"] = serde_json::json!([{
                "id": "m1",
                "path": "/i.mp4",
                "fingerprint": fingerprint,
                "info": null,
            }]);
        });
        assert!(
            matches!(result, Err(PersistError::Invalid { .. })),
            "{fingerprint}: {result:?}"
        );
    }
}

#[test]
fn a_shared_project_that_breaks_an_invariant_is_refused() {
    let path = temp_dir("broken_invariant").join("p.json");
    let mut editor = Editor::new(initial());
    for action in session() {
        if let JournalAction::Apply { transaction } = action {
            let _ = editor.dispatch(&transaction);
        }
    }
    let mut value = serde_json::to_value(editor.project()).unwrap();
    // Durée nulle sur le premier clip trouvé.
    let mut changed = false;
    for track in value["sequences"][0]["tracks"].as_array_mut().unwrap() {
        if let Some(first) = track["clips"].as_array_mut().and_then(|c| c.first_mut()) {
            first["duration"] = 0.into();
            changed = true;
            break;
        }
    }
    assert!(changed, "la session doit poser au moins un clip");
    std::fs::write(&path, value.to_string()).unwrap();
    assert!(matches!(
        load_project(&path),
        Err(PersistError::Invalid { .. })
    ));
}

#[test]
fn a_project_path_that_is_a_folder_is_refused_without_reading() {
    let dir = temp_dir("folder_project");
    assert!(matches!(load_project(&dir), Err(PersistError::Io { .. })));
}

#[test]
fn read_limited_refuses_folders_big_files_and_wrong_extensions() {
    let dir = temp_dir("read_limited");
    let file = dir.join("look.cube");
    std::fs::write(&file, b"0123456789").unwrap();
    assert_eq!(read_limited(&file, 10, &["cube"]).unwrap().len(), 10);
    assert!(read_limited(&file, 9, &["cube"]).is_err());
    assert!(read_limited(&file, 10, &["ttf"]).is_err());
    assert!(read_limited(&dir, 10, &[]).is_err());
    #[cfg(unix)]
    assert!(read_limited(std::path::Path::new("/dev/zero"), 10, &[]).is_err());
}

#[test]
fn replaying_the_journal_from_scratch_gives_the_same_final_state() {
    let path = temp_dir("replay").join("history.jsonl");
    let mut live = Editor::new(initial());
    for (i, action) in session().into_iter().enumerate() {
        let entry = JournalEntry {
            timestamp_ms: 1_700_000_000_000 + i as u64,
            parent_snapshot: live.current_snapshot(),
            action,
        };
        perform(&mut live, &entry.action).unwrap();
        append_journal(&path, &entry).unwrap();
    }

    let replayed = replay(initial(), &read_journal(&path).unwrap()).unwrap();
    assert_eq!(replayed.project(), live.project());
    assert_eq!(replayed.history(), live.history());
    assert_eq!(replayed.current_snapshot(), live.current_snapshot());
}

#[test]
fn a_truncated_last_journal_line_is_ignored() {
    let path = temp_dir("truncated").join("history.jsonl");
    let entry = JournalEntry {
        timestamp_ms: 1,
        parent_snapshot: 0,
        action: JournalAction::Undo,
    };
    append_journal(&path, &entry).unwrap();
    // Simule un crash au milieu de l'écriture de la ligne suivante.
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{\"timestamp_ms\": 2, \"parent_sn");
    std::fs::write(&path, text).unwrap();
    assert_eq!(read_journal(&path).unwrap(), vec![entry]);
}

#[test]
fn the_journal_is_readable_json_lines() {
    let path = temp_dir("format").join("history.jsonl");
    append_journal(
        &path,
        &JournalEntry {
            timestamp_ms: 5,
            parent_snapshot: 0,
            action: JournalAction::Redo,
        },
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        text,
        "{\"timestamp_ms\":5,\"parent_snapshot\":0,\"action\":\"redo\"}\n"
    );
}
