//! Fixtures partagées par les tests d'intégration de `editor-core`.
#![allow(dead_code)] // chaque fichier de test n'utilise qu'une partie des outils

use editor_core::command::*;
use editor_core::ids::*;
use editor_core::model::*;
use editor_core::{Editor, Flicks, Rational};

pub const VIDEO_TRACK: &str = "s.v1";
pub const AUDIO_TRACK: &str = "s.a1";
/// Vidéo de 10 s à 30 fps, 1920×1080, avec une piste audio.
pub const INTERVIEW: &str = "interview";
/// Musique de 60 s, audio seul.
pub const MUSIC: &str = "music";
/// Image fixe.
pub const LOGO: &str = "logo";

pub fn s(seconds: i64) -> Flicks {
    Flicks::from_seconds(seconds)
}

/// Une frame à 30 fps.
pub fn frames(n: i64) -> Flicks {
    Flicks::from_frame(n, fps30())
}

pub fn fps30() -> Rational {
    Rational::new_unchecked(30, 1)
}

pub fn tx(commands: Vec<Command>) -> Transaction {
    Transaction {
        label: "test".into(),
        origin: Origin::User,
        commands,
    }
}

/// Éditeur avec les trois médias importés et analysés, timeline vide.
pub fn editor() -> Editor {
    let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
    let import = |id: &str| ImportedAsset {
        id: MediaId::new(id),
        path: format!("/media/{id}"),
        fingerprint: format!("fp-{id}"),
    };
    let info = |kind, seconds, audio_streams| MediaInfo {
        kind,
        duration: s(seconds),
        width: if kind == MediaKind::Audio { 0 } else { 1920 },
        height: if kind == MediaKind::Audio { 0 } else { 1080 },
        fps: fps30(),
        audio_streams,
    };
    editor
        .dispatch(&tx(vec![
            Command::ImportMedia(ImportMedia {
                assets: vec![import(INTERVIEW), import(MUSIC), import(LOGO)],
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(INTERVIEW),
                info: info(MediaKind::Video, 10, 1),
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(MUSIC),
                info: info(MediaKind::Audio, 60, 1),
            }),
            Command::SetMediaInfo(SetMediaInfo {
                media: MediaId::new(LOGO),
                info: info(MediaKind::Image, 0, 0),
            }),
        ]))
        .expect("fixture : import des médias");
    editor
}

pub fn add_clip(id: &str, media: &str, track: &str, at: Flicks) -> Command {
    Command::AddClip(AddClip {
        id: ClipId::new(id),
        media: MediaId::new(media),
        track: TrackId::new(track),
        at,
        source_in: None,
        duration: None,
        mode: None,
    })
}

/// Éditeur avec l'interview (10 s, vidéo + audio lié) posée à 0.
pub fn editor_with_interview() -> Editor {
    let mut editor = editor();
    editor
        .dispatch(&tx(vec![add_clip("c1", INTERVIEW, VIDEO_TRACK, s(0))]))
        .expect("fixture : clip");
    editor
}

pub fn clip<'a>(editor: &'a Editor, id: &str) -> &'a Clip {
    editor
        .project()
        .active()
        .and_then(|seq| {
            seq.tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id.0 == id)
        })
        .unwrap_or_else(|| panic!("clip {id} introuvable"))
}

pub fn has_clip(editor: &Editor, id: &str) -> bool {
    editor.project().active().is_some_and(|seq| {
        seq.tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .any(|c| c.id.0 == id)
    })
}

/// Ids des clips d'une piste, dans l'ordre.
pub fn track_clips(editor: &Editor, track: &str) -> Vec<String> {
    editor
        .project()
        .active()
        .and_then(|seq| seq.tracks.iter().find(|t| t.id.0 == track))
        .map(|t| t.clips.iter().map(|c| c.id.0.clone()).collect())
        .unwrap_or_default()
}
