//! Projet de référence au format 4 (`tests/fixtures/projet-v4-complet.json`) : un élément de chaque
//! domaine retiré en 0.3 (phase 1 du refresh) et des éléments conservés. Le fichier est FIGÉ : il
//! ne se régénère plus (la Command API ne sait plus construire les éléments supprimés). On vérifie
//! qu'il s'ouvre au format courant, que chaque lot de suppression y retire ses éléments en le
//! disant, et que ce qui reste est intact. Chaque lot de suppression complète ces tests.

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

use editor_core::model::*;
use editor_core::persist::{load_project, load_project_reporting, save_project};
use editor_core::speed::Speed;
use std::path::PathBuf;

const VIDEO_TRACK: &str = "s.v1";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/projet-v4-complet.json")
}

fn all_clips(project: &Project) -> Vec<&Clip> {
    project
        .sequences
        .iter()
        .flat_map(|seq| seq.tracks.iter())
        .flat_map(|t| t.clips.iter())
        .collect()
}

fn clip_by_id<'a>(project: &'a Project, id: &str) -> &'a Clip {
    all_clips(project)
        .into_iter()
        .find(|c| c.id.0 == id)
        .unwrap_or_else(|| panic!("clip {id} absent du projet de référence"))
}

/// Le projet de référence rouvert puis réenregistré, en texte : ce qui n'y figure plus a été retiré.
fn reopened_and_saved_text() -> String {
    let project = load_project(&fixture_path()).unwrap();
    // Un nom par appel : les tests tournent en parallèle dans le même processus.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out = std::env::temp_dir().join(format!("bobine-ref-{}-{n}.bobine", std::process::id()));
    save_project(&out, &project).unwrap();
    let text = std::fs::read_to_string(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    text
}

#[test]
fn the_frozen_reference_project_is_format_4_and_opens_at_the_current_format() {
    let text = std::fs::read_to_string(fixture_path()).unwrap();
    let raw: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(raw["format_version"], 4);
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    assert_eq!(project.format_version, FORMAT_VERSION);
    assert!(!removed.is_empty(), "la migration dit ce qu'elle retire");
}

#[test]
fn opening_the_reference_project_removes_tracking_and_lists_it() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let tracking = removed.iter().find(|r| r.domain == "tracking").unwrap();
    assert_eq!(
        tracking.count, 2,
        "les coins du pivot et l'effet Stabiliser"
    );
    let saved = reopened_and_saved_text();
    assert!(!saved.contains("corners"), "coins de suivi");
    assert!(!saved.contains("stabilize"), "effet Stabiliser");
    let saved = reopened_and_saved_text();
    assert!(!saved.contains("stabilize"), "effet Stabiliser");
    // Les clips qui les portaient restent là.
    assert!(clip_by_id(&project, "title").id.0 == "title");
    assert!(clip_by_id(&project, "c2").id.0 == "c2");
}

#[test]
fn opening_the_reference_project_removes_caption_tracks_and_lists_them() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let captions = removed.iter().find(|r| r.domain == "captions").unwrap();
    assert_eq!(captions.count, 1, "la page de la piste de sous-titres");
    let saved = reopened_and_saved_text();
    assert!(
        !saved.contains("caption"),
        "piste, style ou page de sous-titres"
    );
    assert!(
        !project
            .active()
            .unwrap()
            .tracks
            .iter()
            .any(|t| t.id.0 == "cap"),
        "piste cap retirée"
    );
    // Les pistes voisines et leurs clips restent intacts.
    assert!(clip_by_id(&project, "c1").id.0 == "c1");
    assert!(clip_by_id(&project, "title").id.0 == "title");
}

#[test]
fn opening_the_reference_project_removes_shapes_vector_images_gifs_and_stickers() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let shapes = removed.iter().find(|r| r.domain == "shapes").unwrap();
    assert_eq!(
        shapes.count, 6,
        "forme, sticker, clips SVG et GIF, et les deux médias"
    );
    let saved = reopened_and_saved_text();
    assert!(!saved.contains("\"type\": \"shape\""), "clip forme");
    assert!(!saved.contains("vector.svg") && !saved.contains("anim.gif"));
    assert!(!saved.contains("\"emoji\""), "sticker emoji");
    for gone in ["shape", "sticker", "svg", "gif"] {
        assert!(
            all_clips(&project).iter().all(|c| c.id.0 != gone),
            "clip {gone} retiré"
        );
    }
    assert!(
        project
            .media
            .iter()
            .all(|m| m.id.0 != "vector" && m.id.0 != "anim")
    );
    // Les médias et les clips voisins restent intacts (le texte animé compris).
    assert!(project.media.iter().any(|m| m.id.0 == "interview"));
    assert!(project.media.iter().any(|m| m.id.0 == "logo"));
    assert!(matches!(
        clip_by_id(&project, "title").source,
        ClipSource::Text(_)
    ));
}

#[test]
fn a_project_at_the_current_format_reports_nothing_removed() {
    let project = load_project(&fixture_path()).unwrap();
    let out = std::env::temp_dir().join(format!("bobine-ref5-{}.bobine", std::process::id()));
    save_project(&out, &project).unwrap();
    let (_, removed) = load_project_reporting(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    assert!(removed.is_empty());
}

#[test]
fn unknown_fields_in_a_project_never_make_it_fail_to_open() {
    let text = std::fs::read_to_string(fixture_path()).unwrap();
    let mut raw: serde_json::Value = serde_json::from_str(&text).unwrap();
    raw["plugins"] = serde_json::json!({"figine": true});
    raw["sequences"][0]["tracks"][0]["clips"][0]["props"]["champ_inconnu"] = serde_json::json!(1);
    let out =
        std::env::temp_dir().join(format!("bobine-ref-inconnu-{}.bobine", std::process::id()));
    std::fs::write(&out, raw.to_string()).unwrap();
    let opened = load_project(&out);
    std::fs::remove_file(&out).unwrap();
    assert!(opened.is_ok());
}

#[test]
fn the_reference_project_still_holds_the_elements_that_stay() {
    let p = load_project(&fixture_path()).unwrap();
    let main = p.active().unwrap();
    let c1 = clip_by_id(&p, "c1");
    let video_clips = main
        .tracks
        .iter()
        .find(|t| t.id.0 == VIDEO_TRACK)
        .unwrap()
        .clips
        .len();
    assert!(video_clips >= 6, "{video_clips} clips sur la piste vidéo");
    assert!(matches!(
        clip_by_id(&p, "c1.a1").source,
        ClipSource::Media { .. }
    ));
    assert!(
        main.tracks.iter().any(|t| !t.transitions.is_empty()),
        "transition fondu"
    );
    assert!(
        matches!(c1.props.transform.scale, Animatable::Keyframed(_)),
        "keyframes"
    );
    let audio = clip_by_id(&p, "c1.a1");
    assert_eq!(audio.props.volume_db, Animatable::Static(-6.0));
    assert!(audio.props.fade_in.is_some(), "fondu audio");
    let title = clip_by_id(&p, "title");
    match &title.source {
        ClipSource::Text(text) => assert_eq!(text.animators.len(), 1, "texte animé"),
        other => panic!("{other:?}"),
    }
    assert!(
        clip_by_id(&p, "c6").props.speed != Speed::default(),
        "vitesse constante"
    );
}

#[test]
fn opening_the_reference_project_removes_nested_clips_and_adjustment_layers_and_lists_them() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let nesting = removed.iter().find(|r| r.domain == "nesting").unwrap();
    assert_eq!(nesting.count, 2, "calque de réglage et clip imbriqué");
    for gone in ["adj", "nest"] {
        assert!(
            all_clips(&project).iter().all(|c| c.id.0 != gone),
            "clip {gone} retiré"
        );
    }
    // La séquence imbriquée reste une composition du projet ; les transitions et clips voisins aussi.
    assert!(project.sequences.iter().any(|s| s.id.0 == "inner"));
    assert!(project.sequences.len() >= 2);
    assert!(
        project
            .active()
            .unwrap()
            .tracks
            .iter()
            .any(|t| !t.transitions.is_empty()),
        "fondu"
    );
    assert!(matches!(
        clip_by_id(&project, "c1").source,
        ClipSource::Media { .. }
    ));
}

/// Le projet de référence modifié par `change`, réécrit puis ouvert (le fichier figé ne bouge pas).
fn opened_after(
    change: impl FnOnce(&mut serde_json::Value),
) -> (Project, Vec<editor_core::persist::Removed>) {
    let text = std::fs::read_to_string(fixture_path()).unwrap();
    let mut raw: serde_json::Value = serde_json::from_str(&text).unwrap();
    change(&mut raw);
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out =
        std::env::temp_dir().join(format!("bobine-ref-mod-{}-{n}.bobine", std::process::id()));
    std::fs::write(&out, raw.to_string()).unwrap();
    let opened = load_project_reporting(&out).unwrap();
    std::fs::remove_file(&out).unwrap();
    opened
}

fn clip_json<'a>(raw: &'a mut serde_json::Value, id: &str) -> &'a mut serde_json::Value {
    let sequences = raw["sequences"].as_array_mut().unwrap();
    sequences
        .iter_mut()
        .flat_map(|s| s["tracks"].as_array_mut().unwrap().iter_mut())
        .flat_map(|t| t["clips"].as_array_mut().unwrap().iter_mut())
        .find(|c| c["id"] == id)
        .unwrap()
}

#[test]
fn opening_the_reference_project_removes_effects_masks_and_the_equalizer_and_lists_them() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let effects = removed.iter().find(|r| r.domain == "effects").unwrap();
    assert_eq!(
        effects.count, 5,
        "flou, LUT, clé chroma, égaliseur et le masque du visage"
    );
    let saved = reopened_and_saved_text();
    for gone in [
        "gaussian_blur",
        "chroma_key",
        "equalizer",
        "look.cube",
        "face",
    ] {
        assert!(!saved.contains(gone), "{gone} retiré");
    }
    // Les clips qui les portaient restent là, intacts.
    assert!(matches!(
        clip_by_id(&project, "c1").source,
        ClipSource::Media { .. }
    ));
    assert!(matches!(
        clip_by_id(&project, "c1.a1").source,
        ClipSource::Media { .. }
    ));
    assert!(
        project
            .active()
            .unwrap()
            .tracks
            .iter()
            .any(|t| !t.transitions.is_empty()),
        "fondu enchaîné"
    );
}

#[test]
fn opening_a_project_keeps_the_voice_cleaning_as_a_setting_of_the_clip() {
    let (project, removed) = opened_after(|raw| {
        let clip = clip_json(raw, "c1.a1");
        clip["props"]["effects"] = serde_json::json!([{
            "id": "nr", "kind": "noise_reduction", "enabled": true, "seed": 0,
            "params": {"amount": {"type": "static", "value": 0.6}}, "options": {}
        }]);
    });
    assert_eq!(clip_by_id(&project, "c1.a1").props.clean_voice, 0.6);
    // La réduction de bruit n'est pas comptée parmi ce qui est retiré.
    let effects = removed.iter().find(|r| r.domain == "effects").unwrap();
    assert_eq!(effects.count, 5);
}

#[test]
fn a_disabled_noise_reduction_opens_as_a_voice_left_untouched() {
    let (project, _) = opened_after(|raw| {
        let clip = clip_json(raw, "c1.a1");
        clip["props"]["effects"] = serde_json::json!([{
            "id": "nr", "kind": "noise_reduction", "enabled": false, "seed": 0,
            "params": {"amount": {"type": "static", "value": 0.6}}, "options": {}
        }]);
    });
    assert_eq!(clip_by_id(&project, "c1.a1").props.clean_voice, 0.0);
}

#[test]
fn opening_a_project_keeps_the_blur_transition_the_crop_and_drops_the_border_and_shadow() {
    let (project, removed) = opened_after(|raw| {
        let c1 = clip_json(raw, "c1");
        c1["props"]["crop"] = serde_json::json!({
            "left": 0.1, "top": 0.0, "right": 0.2, "bottom": 0.0, "radius": 0.5
        });
        c1["props"]["pip"]["border"]["enabled"] = serde_json::json!(true);
        for seq in raw["sequences"].as_array_mut().unwrap() {
            for track in seq["tracks"].as_array_mut().unwrap() {
                for t in track["transitions"].as_array_mut().unwrap() {
                    if t["id"] == "t1" {
                        t["kind"] = serde_json::json!("blur");
                    }
                }
            }
        }
    });
    let effects = removed.iter().find(|r| r.domain == "effects").unwrap();
    assert_eq!(effects.count, 6, "avec la bordure activée");
    let c1 = clip_by_id(&project, "c1");
    assert_eq!(c1.props.crop.left, 0.1);
    assert_eq!(c1.props.crop.radius, 0.5);
    let blur = project
        .active()
        .unwrap()
        .tracks
        .iter()
        .flat_map(|t| t.transitions.iter())
        .any(|t| t.kind == editor_core::transitions::TransitionKind::Blur);
    assert!(blur, "la transition Flou est gardée");
}

#[test]
fn opening_the_reference_project_removes_parenting_pivots_and_the_camera_and_lists_them() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let motion = removed.iter().find(|r| r.domain == "motion").unwrap();
    assert_eq!(motion.count, 3, "parent du titre, pivot et caméra");
    let ids: Vec<&str> = all_clips(&project)
        .iter()
        .map(|c| c.id.0.as_str())
        .collect();
    for gone in ["nul", "cam"] {
        assert!(!ids.contains(&gone), "{gone} retiré");
    }
    let saved = reopened_and_saved_text();
    assert!(!saved.contains("\"parent\""), "plus de champ parent");
    // Le point d'ancrage (remis le 2026-11-24) est gardé, décalé comme dans le projet 4.
    assert_eq!(
        clip_by_id(&project, "c2").props.transform.anchor,
        editor_core::model::Vec2 { x: 120.0, y: -80.0 }
    );
    // Le titre qui avait un parent, le clip à l'ancre décalée et leur transformation de base restent.
    assert!(matches!(
        clip_by_id(&project, "title").source,
        ClipSource::Text(_)
    ));
    assert!(matches!(
        clip_by_id(&project, "c1").props.transform.scale,
        Animatable::Keyframed(_)
    ));
    assert!(matches!(
        clip_by_id(&project, "c2").source,
        ClipSource::Media { .. }
    ));
}

#[test]
fn opening_the_reference_project_drops_ramps_reverse_playback_and_freeze_frames_and_lists_them() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    let speed = removed.iter().find(|r| r.domain == "speed").unwrap();
    assert_eq!(
        speed.count, 5,
        "rampe (vidéo et son), lecture inverse (vidéo et son), arrêt sur image"
    );
    let ids: Vec<&str> = all_clips(&project)
        .iter()
        .map(|c| c.id.0.as_str())
        .collect();
    assert!(!ids.contains(&"freeze"), "l'arrêt sur image est retiré");
    let saved = reopened_and_saved_text();
    for gone in ["\"ramp\"", "\"freeze\"", "\"reversed\""] {
        assert!(!saved.contains(gone), "{gone} retiré");
    }
    // La rampe devient la vitesse constante qui lit la même matière sur la même durée.
    let c3 = clip_by_id(&project, "c3");
    let Speed::Constant { rate } = c3.props.speed else {
        panic!("vitesse constante attendue");
    };
    assert!((0.1..=10.0).contains(&rate));
    let span = c3.source_span().as_seconds_f64();
    let wanted = c3.duration.as_seconds_f64() * 1.38; // ≈ moyenne de la rampe : 3,0 / 0,6 / 0,6 / 3,0
    assert!(
        (span - wanted).abs() / wanted < 0.1,
        "{span} s lus, {wanted} s attendus"
    );
    // La vitesse constante et les clips qui lisaient à l'envers restent.
    assert!(clip_by_id(&project, "c6").props.speed != Speed::default());
    assert!(matches!(
        clip_by_id(&project, "c4").source,
        ClipSource::Media { .. }
    ));
}

#[test]
fn opening_the_reference_project_keeps_the_track_mix_settings_and_the_clip_audio_settings() {
    let (project, removed) = load_project_reporting(&fixture_path()).unwrap();
    assert!(
        removed.iter().all(|r| r.domain != "mixer"),
        "rien à retirer côté mixage : le volume, la balance et le rôle d'une piste sont gardés"
    );
    let track = project
        .active()
        .unwrap()
        .tracks
        .iter()
        .find(|t| t.id.0 == "a2")
        .unwrap();
    assert_eq!((track.volume_db, track.pan), (-9.0, 0.25));
    let audio = clip_by_id(&project, "c1.a1");
    assert_eq!(audio.props.volume_db, Animatable::Static(-6.0));
    assert!(audio.props.fade_in.is_some());
}

#[test]
fn opening_the_reference_project_drops_the_tracks_left_empty_by_the_removals() {
    let project = load_project(&fixture_path()).unwrap();
    let ids: Vec<&str> = project
        .active()
        .unwrap()
        .tracks
        .iter()
        .map(|t| t.id.0.as_str())
        .collect();
    for gone in ["adj.track", "cam.track", "v3", "v4", "v5"] {
        assert!(!ids.contains(&gone), "la piste vide {gone} est retirée");
    }
    for kept in [VIDEO_TRACK, "v2", "a2"] {
        assert!(ids.contains(&kept), "la piste {kept} garde ses clips");
    }
}
