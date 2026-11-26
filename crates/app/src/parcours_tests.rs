//! T3 : le parcours principal de la v1 (docs/socle/user-stories.md, section 1) rejoué de bout en
//! bout SANS l'UI, par la Command API, sur les médias courts versionnés de
//! `crates/media/tests/fixtures`. Chaque étape passe par `Editor::dispatch`, comme l'UI et Bob.
//!
//! Hors de ce test : la transcription et Bob (pas de modèle Whisper ni de LLM en CI ; les silences
//! sont détectés au seuil d'énergie, le repli hors ligne de l'app), l'enregistrement du titre
//! comme modèle (préréglage côté UI) et la publication.

#![allow(clippy::unwrap_used)] // code de test

use crate::export;
use crate::export_settings::builtin_presets;
use crate::import::import_and_append;
use editor_ai::silences::{self, Detection, MediaSpeech, SilenceParams};
use editor_core::command::{
    AddClip, AddTextClip, AddTrack, AddTransition, DuckingChange, ImportMedia, ImportedAsset,
    MoveClip, SetMediaInfo, SetTextAnimators, SetTextStyle, SetTrackState, SetTransitionParams,
    SplitClip,
};
use editor_core::ids::{ClipId, MediaId, ProjectId, SequenceId, TrackId, TransitionId};
use editor_core::model::{Animatable, Clip, ClipSource, Project, TrackKind, TrackRole};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::transitions::{TransitionDirection, TransitionKind};
use editor_core::{Command, Editor, Flicks, Origin, Rational, Transaction};
use editor_media::{AudioDecoder, VideoCodec};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// Un média de test versionné (voir `crates/media/tests/fixtures/README.md`).
fn fixture(name: &str) -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../media/tests/fixtures")
        .join(name);
    assert!(path.exists(), "média de test manquant : {}", path.display());
    path
}

fn transaction(label: &str, commands: Vec<Command>) -> Transaction {
    Transaction {
        label: label.into(),
        origin: Origin::User,
        commands,
    }
}

fn seconds(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

/// Les clips d'une piste de la séquence active, dans l'ordre du temps.
fn clips_on(editor: &Editor, track: &str) -> Vec<Clip> {
    let sequence = editor.project().active().unwrap();
    let track = sequence
        .tracks
        .iter()
        .find(|t| t.id.0 == track)
        .unwrap_or_else(|| panic!("piste {track} absente"));
    let mut clips: Vec<Clip> = track.clips.iter().cloned().collect();
    clips.sort_by_key(|c| c.timeline_start);
    clips
}

fn duration(editor: &Editor) -> Flicks {
    editor.project().active().unwrap().duration()
}

/// Importe un rush comme le fait l'app au dépôt d'un fichier : probe, empreinte, puis UNE
/// transaction qui l'importe et le pose en fin de séquence.
fn import_rush(editor: &mut Editor, name: &str) {
    let path = fixture(name);
    let info = editor_media::probe(&path).unwrap().to_media_info();
    let fingerprint = editor_media::fingerprint(&path).unwrap();
    let tx = import_and_append(
        editor.project(),
        &path.display().to_string(),
        &fingerprint,
        info,
    );
    editor.dispatch(&tx).unwrap();
}

/// Son d'un média en 16 kHz mono, comme l'analyse des silences de l'app (`ai_tasks`).
fn speech_samples(path: &Path) -> Vec<f32> {
    let mut decoder = AudioDecoder::open(path, 0, 16_000, 1).unwrap();
    let mut samples = Vec::new();
    while let Some(chunk) = decoder.next_chunk().unwrap() {
        samples.extend(chunk.samples);
    }
    samples
}

#[test]
fn le_parcours_principal_va_de_l_import_a_l_export_youtube() {
    let mut editor = Editor::new(Project::new(ProjectId::new("p"), SequenceId::new("s")));
    let one_frame = Flicks(FLICKS_PER_SECOND / 30);

    // --- 1. Import des rushes : la composition prend le format du premier (US-2.2). ---------
    // Le flash fait 320x180 à 30 i/s, loin du 1920x1080 d'une séquence neuve.
    import_rush(&mut editor, "sync-flash-beep.mp4"); // 6 s, image + son
    import_rush(&mut editor, "camera-1080p-h264-aac.mp4"); // 3 s, image + son
    let sequence = editor.project().active().unwrap();
    assert_eq!((sequence.width, sequence.height), (320, 180));
    assert_eq!(sequence.fps, Rational::new_unchecked(30, 1));
    assert_eq!(duration(&editor), Flicks::from_seconds(9));
    let video = clips_on(&editor, "s.v1");
    let sound = clips_on(&editor, "s.a1");
    assert_eq!(video.len(), 2);
    assert_eq!(sound.len(), 2, "chaque rush garde son son, lié à l'image");
    assert!(video[0].link.is_some() && video[0].link == sound[0].link);
    let (flash, camera) = (video[0].id.clone(), video[1].id.clone());

    // --- 2. Silences : proposition, deux coupes retirées, application en UNE transaction. ---
    // La voix : deux prises (rushes audio) posées après les images sur la piste son. Chacune a
    // deux blancs de 1,5 s, donc quatre coupes proposées.
    let voice_path = fixture("speech-fr-silences.wav");
    import_rush(&mut editor, "speech-fr-silences.wav");
    import_rush(&mut editor, "speech-fr-silences.wav");
    let takes: Vec<Clip> = clips_on(&editor, "s.a1").split_off(2);
    assert_eq!(takes.len(), 2);
    assert_eq!(takes[0].timeline_start, Flicks::from_seconds(9));
    let take_ids: Vec<ClipId> = takes.iter().map(|c| c.id.clone()).collect();

    // Seuil d'énergie (le repli de l'app sans modèle VAD), puis le plan pur de `editor_ai`.
    let samples = speech_samples(&voice_path);
    let speech = silences::rms_speech(&samples, 16_000, -40.0);
    let params = SilenceParams {
        detection: Detection::Rms {
            threshold_db: -40.0,
        },
        ..SilenceParams::defaults("fr")
    };
    let analysis = MediaSpeech {
        duration: samples.len() as f64 / 16_000.0,
        speech: speech.clone(),
        words: None,
    };
    let to_remove = silences::spans_to_remove(&analysis, &params);
    let plan = silences::plan(
        editor.project().active().unwrap(),
        &take_ids,
        &|_| to_remove.clone(),
        params.mode,
        "sil",
    );
    assert!(
        plan.commands.len() >= 3,
        "il faut au moins trois coupes proposées pour en retirer deux ({:?})",
        plan.cuts
    );

    // L'utilisateur décoche la première et la dernière coupe (comme `toggleCommand` de l'UI).
    let last = plan.commands.len() - 1;
    let kept: Vec<Command> = plan
        .commands
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != 0 && *i != last)
        .map(|(_, c)| c.clone())
        .collect();
    let removed: Flicks = kept
        .iter()
        .map(|c| match c {
            Command::RippleDeleteRange(r) => r.end - r.start,
            other => panic!("coupe inattendue : {other:?}"),
        })
        .fold(Flicks::ZERO, |a, b| a + b);
    assert!(removed > Flicks::ZERO);

    let before_silences = editor.project().clone();
    let duration_before = duration(&editor);
    editor
        .dispatch(&transaction("Supprimer les silences", kept))
        .unwrap();
    assert_eq!(duration(&editor), duration_before - removed);
    assert!(clips_on(&editor, "s.a1").len() > 3, "la voix est coupée");

    // Un seul annuler ramène l'état d'avant ; rétablir pour continuer le montage.
    editor.undo().unwrap();
    assert_eq!(editor.project(), &before_silences);
    editor.redo().unwrap();
    assert_eq!(duration(&editor), duration_before - removed);
    let voice_clips: Vec<Clip> = clips_on(&editor, "s.a1")
        .into_iter()
        .filter(|c| c.timeline_start >= Flicks::from_seconds(9))
        .collect();
    let voice_start = voice_clips[0].timeline_start;
    let voice_end = duration(&editor);

    // --- 3. Retouche : couper un plan, en déplacer un autre, poser une musique sous la voix. --
    // Le flash est coupé en trois plans (à 2 s et 4 s) ; son son lié est coupé avec lui.
    editor
        .dispatch(&transaction(
            "Couper",
            vec![
                Command::SplitClip(SplitClip {
                    clip: flash.clone(),
                    at: Flicks::from_seconds(2),
                    new_id: ClipId::new("flash-2"),
                }),
                Command::SplitClip(SplitClip {
                    clip: ClipId::new("flash-2"),
                    at: Flicks::from_seconds(4),
                    new_id: ClipId::new("flash-3"),
                }),
            ],
        ))
        .unwrap();
    assert_eq!(clips_on(&editor, "s.v1").len(), 4);
    let flash_sound = clips_on(&editor, "s.a1");
    assert_eq!(
        flash_sound[1].timeline_start,
        Flicks::from_seconds(2),
        "le son lié est coupé avec l'image"
    );

    // Le plan de la caméra passe après la voix ; son son lié le suit.
    editor
        .dispatch(&transaction(
            "Déplacer",
            vec![Command::MoveClip(MoveClip {
                clip: camera.clone(),
                track: None,
                at: voice_end,
            })],
        ))
        .unwrap();
    let moved = clips_on(&editor, "s.v1").pop().unwrap();
    assert_eq!(
        (moved.id.clone(), moved.timeline_start),
        (camera, voice_end)
    );
    let moved_sound = clips_on(&editor, "s.a1").pop().unwrap();
    assert_eq!(moved_sound.link, moved.link);
    assert_eq!(moved_sound.timeline_start, voice_end);
    assert_eq!(duration(&editor), voice_end + Flicks::from_seconds(3));

    // Une musique sur une nouvelle piste son, sous la voix.
    let music_path = fixture("sine-440.mp3");
    let music_info = editor_media::probe(&music_path).unwrap().to_media_info();
    editor
        .dispatch(&transaction(
            "Ajouter une musique",
            vec![
                Command::ImportMedia(ImportMedia {
                    assets: vec![ImportedAsset {
                        id: MediaId::new("music"),
                        path: music_path.display().to_string(),
                        fingerprint: editor_media::fingerprint(&music_path).unwrap(),
                    }],
                }),
                Command::SetMediaInfo(SetMediaInfo {
                    media: MediaId::new("music"),
                    info: music_info,
                }),
                Command::AddTrack(AddTrack {
                    id: TrackId::new("s.a2"),
                    kind: TrackKind::Audio,
                    index: None,
                    name: None,
                }),
                Command::AddClip(AddClip {
                    id: ClipId::new("music-1"),
                    media: MediaId::new("music"),
                    track: TrackId::new("s.a2"),
                    at: voice_start,
                    source_in: None,
                    duration: None,
                    mode: None,
                }),
            ],
        ))
        .unwrap();

    // Ducking : un réglage de la piste de musique, calculé en direct par le mixeur (pas de
    // keyframes) ; la piste de l'interview prend le rôle Voix qui le pilote.
    let track_state = |track: &str, role, ducking| {
        Command::SetTrackState(SetTrackState {
            track: TrackId::new(track),
            muted: None,
            solo: None,
            locked: None,
            name: None,
            volume_db: None,
            pan: None,
            role,
            ducking,
        })
    };
    editor
        .dispatch(&transaction(
            "Baisser la musique sous la voix",
            vec![
                track_state("s.a1", Some(TrackRole::Voice), None),
                track_state(
                    "s.a2",
                    None,
                    Some(DuckingChange {
                        enabled: Some(true),
                        ..DuckingChange::default()
                    }),
                ),
            ],
        ))
        .unwrap();
    let music = clips_on(&editor, "s.a2").pop().unwrap();
    assert!(matches!(music.props.volume_db, Animatable::Static(_)));
    let music_track = &editor.project().active().unwrap().tracks[2];
    assert!(music_track.ducking.enabled && music_track.ducking.amount_db == -12.0);

    // --- 4. Deux transitions posées, puis réglées (durée, direction). ----------------------
    editor
        .dispatch(&transaction(
            "Transitions",
            vec![
                Command::AddTransition(AddTransition {
                    id: TransitionId::new("fondu"),
                    clip: flash.clone(),
                    kind: TransitionKind::Crossfade,
                    duration: None,
                    direction: None,
                    easing: None,
                    with_audio: None,
                }),
                Command::AddTransition(AddTransition {
                    id: TransitionId::new("pousse"),
                    clip: ClipId::new("flash-2"),
                    kind: TransitionKind::Push,
                    duration: None,
                    direction: None,
                    easing: None,
                    with_audio: None,
                }),
            ],
        ))
        .unwrap();
    editor
        .dispatch(&transaction(
            "Régler les transitions",
            vec![
                Command::SetTransitionParams(SetTransitionParams {
                    transition: TransitionId::new("fondu"),
                    kind: None,
                    duration: Some(Flicks::from_seconds(1)),
                    direction: None,
                    easing: None,
                }),
                Command::SetTransitionParams(SetTransitionParams {
                    transition: TransitionId::new("pousse"),
                    kind: None,
                    duration: Some(seconds(0.6)),
                    direction: Some(TransitionDirection::Up),
                    easing: None,
                }),
            ],
        ))
        .unwrap();
    {
        let sequence = editor.project().active().unwrap();
        let v1 = sequence.tracks.iter().find(|t| t.id.0 == "s.v1").unwrap();
        let find = |id: &str| v1.transitions.iter().find(|t| t.id.0 == id).unwrap();
        assert_eq!(find("fondu").duration, Flicks::from_seconds(1));
        assert_eq!(find("fondu").to, ClipId::new("flash-2"));
        assert_eq!(find("pousse").duration, seconds(0.6));
        assert_eq!(find("pousse").direction, TransitionDirection::Up);
        assert_eq!(find("pousse").to, ClipId::new("flash-3"));
    }

    // --- 5. Un titre animé en ouverture : texte, animateur de mots, réglage du style. -------
    // Les animateurs s'écrivent en JSON, comme les envoient l'UI et Bob (champs par défaut).
    let animators = serde_json::from_value(serde_json::json!([{
        "id": "entree",
        "name": "Entrée",
        "unit": "word",
        "shape": "ramp_down",
        "start": {"type": "static", "value": 0},
        "end": {"type": "static", "value": 40},
        "offset": {"type": "keyframed", "value": [
            {"time": 0, "value": -40, "easing": {"type": "linear"}},
            {"time": FLICKS_PER_SECOND * 4 / 5, "value": 100, "easing": {"type": "linear"}}
        ]},
        "opacity": {"type": "static", "value": 0},
        "position": {"type": "static", "value": {"x": 0, "y": 60}}
    }]))
    .unwrap();
    let style = serde_json::from_value(serde_json::json!({"font_size": 64})).unwrap();
    editor
        .dispatch(&transaction(
            "Titre animé",
            vec![
                Command::AddTrack(AddTrack {
                    id: TrackId::new("s.v2"),
                    kind: TrackKind::Video,
                    index: None,
                    name: None,
                }),
                Command::AddTextClip(AddTextClip {
                    id: ClipId::new("titre"),
                    track: TrackId::new("s.v2"),
                    at: Flicks::ZERO,
                    duration: Some(Flicks::from_seconds(2)),
                    text: "Jour 1".into(),
                    style: None,
                    position: None,
                    mode: None,
                }),
                Command::SetTextAnimators(SetTextAnimators {
                    clip: ClipId::new("titre"),
                    animators,
                }),
                Command::SetTextStyle(SetTextStyle {
                    clips: vec![ClipId::new("titre")],
                    style,
                }),
            ],
        ))
        .unwrap();
    let title = clips_on(&editor, "s.v2").pop().unwrap();
    let ClipSource::Text(text) = &title.source else {
        panic!("le titre n'est pas un clip texte");
    };
    assert_eq!(text.animators.len(), 1);
    assert_eq!(text.style.font_size, 64.0);
    assert_eq!(title.timeline_start, Flicks::ZERO);

    // --- 6. Export YouTube 1080p : fichier lisible, de la durée de la séquence. ------------
    let encoders = editor_media::available_video_encoders();
    assert!(
        encoders.iter().any(|e| e.codec == VideoCodec::H264),
        "aucun encodeur H.264 utilisable sur cette machine (encodeurs testés : {:?}) : \
         l'export YouTube est impossible, le parcours ne peut pas aller au bout",
        encoders.iter().map(|e| &e.name).collect::<Vec<_>>()
    );
    let youtube = builtin_presets()
        .into_iter()
        .find(|p| p.id == "builtin:youtube-1080p")
        .unwrap()
        .settings;
    let frozen = export::freeze(editor.project(), &youtube, None, &encoders).unwrap();
    let sequence_duration = duration(&editor);
    assert_eq!(frozen.range, (Flicks::ZERO, sequence_duration));

    let out = std::env::temp_dir().join(format!(
        "bobine-parcours-{}.mp4",
        editor_core::ids::new_id()
    ));
    let result = {
        // Un test GPU à la fois (voir `GPU_TESTS`).
        let _gpu = crate::GPU_TESTS.lock().unwrap_or_else(|e| e.into_inner());
        export::run(
            &frozen.timeline,
            &frozen.settings,
            &frozen.resolved,
            frozen.range,
            &out,
            &AtomicBool::new(false),
            &mut |_| {},
        )
    };
    // Le fichier est lu (puis supprimé) avant toute assertion qui pourrait l'abandonner.
    let probed = result.and_then(|()| editor_media::probe(&out).map_err(|e| e.to_string()));
    let _ = std::fs::remove_file(&out);
    let probed = probed.unwrap();

    let video = probed
        .video
        .as_ref()
        .expect("l'export n'a pas de piste vidéo");
    assert_eq!((video.width, video.height), (1920, 1080));
    assert_eq!(probed.audio_stream_count, 1, "une seule piste son");
    let gap = Flicks((probed.duration - sequence_duration).0.abs());
    assert!(
        gap <= one_frame,
        "export de {:.3} s pour une séquence de {:.3} s",
        probed.duration.as_seconds_f64(),
        sequence_duration.as_seconds_f64()
    );
}
