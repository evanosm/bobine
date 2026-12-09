//! « Ouvrir un média » tant que le panneau Médias et la timeline (M3) n'existent pas :
//! importe le fichier et le place à la fin de la séquence, en UNE transaction (une seule
//! étape d'annulation). C'est un raccourci : il ne fait rien que l'UI ne pourra faire
//! elle-même avec `dispatch`.

use editor_core::command::{AddClip, AddTrack, ImportMedia, ImportedAsset, SetMediaInfo};
use editor_core::ids::{ClipId, MediaId, TrackId, new_id};
use editor_core::model::{MediaInfo, MediaKind, Project, TrackKind};
#[cfg(test)]
use editor_core::svg::VectorInfo;
use editor_core::{Command, Origin, Transaction};

/// Transaction qui importe `path` et le place en fin de séquence. Les pistes manquantes
/// (une piste audio par flux audio de la source) sont créées dans la même transaction.
pub fn import_and_append(
    project: &Project,
    path: &str,
    fingerprint: &str,
    info: MediaInfo,
) -> Transaction {
    import_and_append_with(project, path, fingerprint, info, Default::default())
}

/// `import_and_append`, avec les faits lus dans le fichier (SVG, page HyperFrames) envoyés dans la
/// même transaction, comme le fait l'import du panneau Médias.
pub fn import_and_append_with(
    project: &Project,
    path: &str,
    fingerprint: &str,
    info: MediaInfo,
    facts: crate::library::MediaFacts,
) -> Transaction {
    let media = MediaId::new(new_id());
    let mut commands = vec![
        Command::ImportMedia(ImportMedia {
            assets: vec![ImportedAsset {
                id: media.clone(),
                path: path.to_owned(),
                fingerprint: fingerprint.to_owned(),
            }],
        }),
        Command::SetMediaInfo(SetMediaInfo {
            media: media.clone(),
            info: info.clone(),
        }),
    ];
    commands.extend(facts.commands(&media));

    let tracks: Vec<(TrackId, TrackKind)> = project
        .active()
        .map(|s| s.tracks.iter().map(|t| (t.id.clone(), t.kind)).collect())
        .unwrap_or_default();
    let count = |kind| tracks.iter().filter(|(_, k)| *k == kind).count();
    let first = |kind| {
        tracks
            .iter()
            .find(|(_, k)| *k == kind)
            .map(|(id, _)| id.clone())
    };

    let main_kind = if info.kind == MediaKind::Audio {
        TrackKind::Audio
    } else {
        TrackKind::Video
    };
    let target = first(main_kind).unwrap_or_else(|| {
        let id = TrackId::new(new_id());
        commands.push(add_track(&id, main_kind));
        id
    });
    // Une piste audio par flux audio de la vidéo (chacun devient un clip lié).
    let audio_needed = if info.kind == MediaKind::Video {
        info.audio_streams as usize
    } else {
        0
    };
    for _ in count(TrackKind::Audio)..audio_needed {
        commands.push(add_track(&TrackId::new(new_id()), TrackKind::Audio));
    }

    // Fin de la séquence : toutes les pistes y sont libres.
    let at = project
        .active()
        .map_or(editor_core::Flicks::ZERO, |s| s.duration());
    commands.push(Command::AddClip(AddClip {
        id: ClipId::new(new_id()),
        media,
        track: target,
        at,
        source_in: None,
        duration: None,
        mode: None,
    }));

    Transaction {
        label: "history.importAndPlace".into(),
        origin: Origin::User,
        commands,
    }
}

fn add_track(id: &TrackId, kind: TrackKind) -> Command {
    Command::AddTrack(AddTrack {
        id: id.clone(),
        kind,
        index: None,
        name: None,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::{Editor, Flicks, Rational};

    fn video(seconds: i64, audio_streams: u32) -> MediaInfo {
        MediaInfo {
            kind: MediaKind::Video,
            duration: Flicks::from_seconds(seconds),
            width: 1920,
            height: 1080,
            fps: Rational::new_unchecked(30, 1),
            audio_streams,
        }
    }

    fn editor() -> Editor {
        Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")))
    }

    fn open(e: &mut Editor, info: MediaInfo) {
        let tx = import_and_append(e.project(), "/f.mp4", "fp", info);
        e.dispatch(&tx).unwrap();
    }

    #[test]
    fn an_opened_svg_keeps_its_vector_description() {
        let mut e = editor();
        let info = MediaInfo {
            kind: MediaKind::Image,
            ..video(0, 0)
        };
        let vector = VectorInfo {
            nodes: 4,
            group_depth: 1,
            layers: 2,
        };
        let facts = crate::library::MediaFacts {
            vector: Some(vector),
            ..Default::default()
        };
        let tx = import_and_append_with(e.project(), "/logo.svg", "fp", info, facts);
        e.dispatch(&tx).unwrap();
        assert_eq!(e.project().media[0].vector, Some(vector));
    }
    #[test]
    fn opened_files_are_placed_one_after_the_other() {
        let mut e = editor();
        open(&mut e, video(3, 1));
        open(&mut e, video(2, 1));
        let seq = e.project().active().unwrap();
        assert_eq!(seq.duration(), Flicks::from_seconds(5));
    }

    #[test]
    fn opening_a_file_is_a_single_undo_step() {
        let mut e = editor();
        open(&mut e, video(3, 1));
        e.undo().unwrap();
        assert!(e.project().media.is_empty());
    }

    #[test]
    fn a_video_with_two_audio_streams_gets_a_second_audio_track() {
        let mut e = editor();
        open(&mut e, video(3, 2));
        let seq = e.project().active().unwrap();
        let audio_tracks = seq
            .tracks
            .iter()
            .filter(|t| t.kind == TrackKind::Audio)
            .count();
        assert_eq!(audio_tracks, 2);
    }

    #[test]
    fn an_audio_file_goes_on_an_audio_track() {
        let mut e = editor();
        let music = MediaInfo {
            kind: MediaKind::Audio,
            width: 0,
            height: 0,
            ..video(10, 1)
        };
        open(&mut e, music);
        let seq = e.project().active().unwrap();
        let audio = seq
            .tracks
            .iter()
            .find(|t| t.kind == TrackKind::Audio)
            .unwrap();
        assert_eq!(audio.clips.len(), 1);
    }
}
