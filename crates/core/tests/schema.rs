//! `just schema` lance ce test : il régénère `schema/commands.json`, versionné dans git.
//! La CI vérifie ensuite qu'il est à jour (`git diff --exit-code`).

#![allow(clippy::unwrap_used)] // code de test : un unwrap qui échoue fait échouer le test, c'est voulu

#[test]
fn export_command_schema() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../schema/commands.json");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, editor_core::command_schema_json()).unwrap();
}

#[test]
fn every_command_is_described_in_the_schema() {
    let schema = editor_core::command_schema_json();
    for name in [
        "ImportMedia",
        "SetMediaInfo",
        "AddClip",
        "MoveClip",
        "TrimClip",
        "SplitClip",
        "DeleteClips",
        "RippleDeleteRange",
        "SetClipEnabled",
        "SetClipProp",
        "SetKeyframe",
        "RemoveKeyframe",
        "AddTrack",
        "RemoveTrack",
        "SetTrackState",
        "SetSequenceSettings",
        "LinkClips",
        "UnlinkClips",
        "AddMarker",
        "UpdateMarker",
        "RemoveMarker",
    ] {
        assert!(
            schema.contains(&format!("\"{name}\"")),
            "{name} absent du schéma"
        );
    }
    // Les descriptions en anglais (doc comments) sont bien exportées pour le LLM.
    assert!(schema.contains("1 second = 705600000"));
}
