//! Compositions HyperFrames (0.9, lot 2a) : un média vidéo qui déclare ses réglages, des valeurs
//! par clip validées contre eux, gardées à l'enregistrement.
#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

mod common;

use common::*;
use editor_core::command::*;
use editor_core::composition::{CompositionInfo, CompositionValue, CompositionValues};
use editor_core::ids::*;

fn declared() -> CompositionInfo {
    serde_json::from_str(
        r##"{"variables": [
          {"id": "title", "label": "Titre", "type": "string", "default": "Bonjour"},
          {"id": "enter", "label": "Entrée", "type": "enum",
           "options": [{"value": "pop", "label": "Pop"}, {"value": "fade", "label": "Fondu"}], "default": "pop"}
        ]}"##,
    )
    .unwrap()
}

fn mark(media: &str) -> Command {
    Command::SetMediaComposition(SetMediaComposition {
        media: MediaId::new(media),
        composition: declared(),
    })
}

fn set(clip: &str, json: &str) -> Command {
    let values: CompositionValues = serde_json::from_str(json).unwrap();
    Command::SetCompositionValues(SetCompositionValues {
        clip: ClipId::new(clip),
        values,
    })
}

#[test]
fn a_composition_clip_keeps_values_valid_for_its_declared_settings() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![mark(INTERVIEW)])).unwrap();
    e.dispatch(&tx(vec![set(
        "c1",
        r#"{"title": "Assurance auto", "enter": "fade"}"#,
    )]))
    .unwrap();
    let values = clip(&e, "c1").props.composition_values.clone().unwrap();
    assert_eq!(values["enter"], CompositionValue::Text("fade".into()));

    for bad in [
        r#"{"enter": "rebond"}"#,
        r#"{"inconnu": 1}"#,
        r#"{"title": 3}"#,
    ] {
        assert!(
            e.dispatch(&tx(vec![set("c1", bad)])).is_err(),
            "{bad} accepté"
        );
    }
    // `{}` remet les valeurs par défaut.
    e.dispatch(&tx(vec![set("c1", "{}")])).unwrap();
    assert!(clip(&e, "c1").props.composition_values.is_none());
}

#[test]
fn settings_are_refused_on_a_clip_that_is_not_a_composition() {
    let mut e = editor_with_interview();
    assert!(
        e.dispatch(&tx(vec![set("c1", r#"{"title": "x"}"#)]))
            .is_err()
    );
}

#[test]
fn a_composition_is_a_video_media() {
    let mut e = editor();
    // Le logo est une image fixe : pas une composition.
    assert!(e.dispatch(&tx(vec![mark(LOGO)])).is_err());
    e.dispatch(&tx(vec![mark(INTERVIEW)])).unwrap();
}

#[test]
fn a_project_with_a_composition_survives_saving() {
    let mut e = editor_with_interview();
    e.dispatch(&tx(vec![
        mark(INTERVIEW),
        set("c1", r#"{"title": "Salut"}"#),
    ]))
    .unwrap();
    let dir = std::env::temp_dir()
        .join("editor-core-tests")
        .join("hf-compositions");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.json");
    std::fs::write(&path, serde_json::to_string(e.project()).unwrap()).unwrap();
    let loaded = editor_core::persist::load_project(&path).unwrap();
    assert_eq!(&loaded, e.project());
}
