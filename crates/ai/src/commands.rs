//! Les commandes vues par Bob et par un client MCP, à la demande (perception-v1 §8).
//!
//! Le schéma complet des commandes (`schema/commands.json`, ~80 Ko) coûtait ~24 000 tokens à
//! CHAQUE appel. Le modèle reçoit à la place :
//! - un catalogue d'une ligne par commande (nom, champs, première phrase de la doc) dans la
//!   description de l'outil de proposition, avec un `input_schema` léger ;
//! - `describe_commands(names)`, qui rend le schéma exact des seules commandes demandées ;
//! - en cas d'erreur, le schéma de LA commande mal formée, pour qu'il se corrige en un tour.
//!
//! La validation reste stricte : chaque commande est désérialisée en `Command` côté Rust.
//! Tout ce qui est servi est déterministe (ordre du schéma, clés triées) : le cache de prompt
//! le relit d'une requête à l'autre.

use editor_core::{Command, Flicks, Rational};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::OnceLock;

/// Nom de l'outil qui rend le schéma exact de quelques commandes.
pub const DESCRIBE_COMMANDS: &str = "describe_commands";

/// Commandes réservées à l'application : chacune lit un fichier local ou en dérive. Bob a accès à
/// TOUT le reste (décision du 2026-12-02) ; un fichier n'entre que par un outil construit en Rust
/// (`place_sound`, `use_media`, kit de marque).
/// `SetMediaVector` (0.6) : le descriptif d'un SVG vient de la lecture du fichier par l'app.
/// `SetSvgLayer` (0.6-D) : posé par « Décomposer en calques », depuis ce même descriptif.
/// `SetMediaComposition` (0.9) : les réglages déclarés viennent de la lecture de la page par l'app.
/// `SetEffectLut` (FX-3) : chemin d'un fichier `.cube` ; une LUT de l'utilisateur se reprend par
/// `PasteAttributes` (pile d'effets).
/// `RelinkMedia` : pointe un média vers un chemin local ; un agent qui le devine ferait lire un fichier privé (audit du 2026-11-29).
pub const FORBIDDEN: [&str; 8] = [
    "ImportMedia",
    "SetMediaInfo",
    "ImportFonts",
    "SetMediaVector",
    "SetSvgLayer",
    "SetMediaComposition",
    "SetEffectLut",
    "RelinkMedia",
];

/// Boîte à outils : commandes avancées citées par leur seul NOM dans le catalogue, rangées par
/// famille. Bob en lit le schéma par `describe_commands` (une erreur le lui rend aussi) : tout
/// Bobine lui est ouvert sans payer une ligne entière par commande à chaque demande
/// (`request_size.rs`). Une commande d'usage courant garde sa ligne complète.
pub const TOOLBOX: [(&str, &[&str]); 10] = [
    (
        "masks",
        &[
            "AddMask",
            "RemoveMask",
            "SetMask",
            "SetMaskPath",
            "SetMaskParent",
        ],
    ),
    (
        "rigs (parent, camera, behaviors)",
        &[
            "AddNull",
            "SetParent",
            "ClearParent",
            "AddCamera",
            "SetCameraLink",
            "AddBehavior",
            "RemoveBehavior",
            "SetBehavior",
        ],
    ),
    (
        "keyframes",
        &[
            "SetKeyframeTangents",
            "MoveKeyframes",
            "ScaleKeyframes",
            "PasteKeyframes",
            "ReverseKeyframes",
            "StaggerKeyframes",
        ],
    ),
    (
        "speed",
        &[
            "SetSpeedSound",
            "SetRetime",
            "PinSpeedFrame",
            "UnpinSpeedFrame",
            "StretchClip",
            "ReverseClip",
        ],
    ),
    (
        "trim and paste",
        &[
            "RollEdit",
            "SlipClip",
            "SlideClip",
            "LiftRange",
            "PasteClips",
            "PasteAttributes",
            "ReplaceClipMedia",
        ],
    ),
    (
        "effects order and track effects",
        &[
            "MoveEffect",
            "DuplicateEffect",
            "AddTrackEffect",
            "RemoveTrackEffect",
            "SetTrackEffect",
            "MoveTrackEffect",
        ],
    ),
    (
        "groups layout",
        &[
            "SetAutoLayout",
            "SetGroupBackground",
            "SetLayoutItem",
            "ReorderLayoutItem",
            "Ungroup",
        ],
    ),
    (
        "captions and text",
        &[
            "SplitCaption",
            "MergeCaptions",
            "ShiftCaptions",
            "SetCaptionStyle",
            "SetTextAnimators",
            "SetTextPath",
        ],
    ),
    ("transitions", &["SetTransitionParams", "RemoveTransition"]),
    (
        "sequences, media, markers",
        &[
            "RenameSequence",
            "DuplicateSequence",
            "DeleteSequence",
            "SetMediaRange",
            "RemoveMediaRange",
            "RemoveMedia",
            "UpdateMarker",
            "RemoveMarker",
        ],
    ),
];

fn in_toolbox(name: &str) -> bool {
    TOOLBOX.iter().any(|(_, names)| names.contains(&name))
}

/// Longueur maximale du résumé d'une commande dans le catalogue, en caractères.
const SUMMARY_CHARS: usize = 100;

/// Schéma de la transaction proposée : celui de `Transaction` (core), sans `origin` (toujours
/// `ai`) ni les commandes réservées, et sans les définitions devenues inutiles. Calculé une
/// fois (`OnceLock` : une valeur globale initialisée au premier appel).
pub fn proposal_schema() -> &'static Value {
    static SCHEMA: OnceLock<Value> = OnceLock::new();
    SCHEMA.get_or_init(build_proposal_schema)
}

fn build_proposal_schema() -> Value {
    let mut schema: Value =
        serde_json::from_str(&editor_core::command_schema_json()).unwrap_or(Value::Null);
    if let Some(root) = schema.as_object_mut() {
        root.remove("$schema");
        root.remove("title");
    }
    if let Some(props) = schema["properties"].as_object_mut() {
        props.remove("origin");
    }
    schema["required"] = json!(["label", "commands"]);
    if let Some(variants) = schema
        .pointer_mut("/$defs/Command/oneOf")
        .and_then(Value::as_array_mut)
    {
        variants.retain(|v| !FORBIDDEN.contains(&variant_name(v)));
    }
    prune_definitions(&mut schema);
    schema
}

/// Nom d'une variante de `Command` dans le schéma (`properties.type.const`).
fn variant_name(variant: &Value) -> &str {
    variant
        .pointer("/properties/type/const")
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Définitions du schéma (`$defs`).
fn definitions() -> &'static Value {
    &proposal_schema()["$defs"]
}

/// Les commandes permises à l'agent, dans l'ordre du schéma (celui de l'enum `Command`).
pub fn command_names() -> Vec<&'static str> {
    definitions()["Command"]["oneOf"]
        .as_array()
        .map(|variants| variants.iter().map(variant_name).collect())
        .unwrap_or_default()
}

/// Première phrase de la doc d'une commande, sur une ligne, coupée à `SUMMARY_CHARS`.
fn summary(description: &str) -> String {
    let flat = description.split_whitespace().collect::<Vec<_>>().join(" ");
    // Fin de phrase : un point suivi d'une majuscule (« e.g. to » ne coupe pas).
    let end = flat
        .match_indices(". ")
        .map(|(i, _)| i)
        .find(|&i| flat[i + 2..].starts_with(|c: char| c.is_uppercase()))
        .unwrap_or(flat.len());
    let sentence = flat[..end].trim_end_matches('.');
    if sentence.chars().count() <= SUMMARY_CHARS {
        return sentence.to_string();
    }
    let cut: String = sentence.chars().take(SUMMARY_CHARS).collect();
    // Coupe au dernier mot entier.
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head);
    format!("{cut}…")
}

/// Le catalogue : une ligne par commande, `Nom champs [facultatifs]: résumé`. Les champs
/// facultatifs sont entre crochets. Puis la boîte à outils (`TOOLBOX`) : une ligne par famille,
/// les noms seuls.
pub fn catalog() -> String {
    let defs = definitions();
    let mut lines = Vec::new();
    for name in command_names().into_iter().filter(|n| !in_toolbox(n)) {
        let def = &defs[name];
        let required: Vec<&str> = def["required"]
            .as_array()
            .map(|r| r.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        let optional: Vec<&str> = def["properties"]
            .as_object()
            .map(|p| {
                p.keys()
                    .map(String::as_str)
                    .filter(|k| !required.contains(k))
                    .collect()
            })
            .unwrap_or_default();
        let mut line = format!("{name} {}", required.join(" "));
        if !optional.is_empty() {
            line.push_str(&format!(" [{}]", optional.join(" ")));
        }
        let text = summary(def["description"].as_str().unwrap_or_default());
        if !text.is_empty() {
            line.push_str(&format!(": {text}"));
        }
        lines.push(line.replace("  ", " "));
    }
    lines.push(
        "More commands by family (names only: get their fields with describe_commands first):"
            .into(),
    );
    for (family, names) in TOOLBOX {
        lines.push(format!("- {family}: {}", names.join(" ")));
    }
    lines.join("\n")
}

/// `input_schema` léger de l'outil de proposition : la forme d'une transaction, sans le détail
/// des commandes (vérifié en Rust, servi par `describe_commands`).
pub fn light_proposal_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "label": {"type": "string", "description": "Short, in the user's language."},
            "commands": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"type": {"type": "string", "description": "Command name."}},
                    "required": ["type"]
                }
            }
        },
        "required": ["label", "commands"]
    })
}

/// Schéma exact des commandes nommées : `commands` (définition de chacune) et `$defs` (les
/// types qu'elles utilisent, de proche en proche). Un nom inconnu est listé dans `unknown`.
pub fn describe(names: &[String]) -> Value {
    let defs = definitions();
    let known = command_names();
    let mut commands = serde_json::Map::new();
    let mut unknown = Vec::new();
    for name in names {
        if known.contains(&name.as_str()) {
            commands.insert(name.clone(), defs[name.as_str()].clone());
        } else {
            unknown.push(name.clone());
        }
    }
    let mut out = json!({"commands": commands});
    let mut used = BTreeSet::new();
    let mut pending = Vec::new();
    collect_refs(&out, &mut pending);
    while let Some(name) = pending.pop() {
        if used.insert(name.clone())
            && let Some(def) = defs.get(&name)
        {
            collect_refs(def, &mut pending);
        }
    }
    let used_defs: serde_json::Map<String, Value> = used
        .iter()
        .filter_map(|name| Some((name.clone(), defs.get(name)?.clone())))
        .collect();
    out["$defs"] = Value::Object(used_defs);
    if !unknown.is_empty() {
        out["unknown"] = json!(unknown);
    }
    out
}

/// Définition de l'outil `describe_commands` (Bob et MCP).
pub fn describe_tool_input() -> Value {
    json!({
        "type": "object",
        "properties": {
            "names": {"type": "array", "items": {"type": "string"},
                "description": "Command names, e.g. [\"AddTextClip\", \"SetKeyframe\"]."},
            "all": {"type": "boolean",
                "description": "Every command (large, ~25k tokens). Avoid."}
        },
        "required": []
    })
}

/// Exécute `describe_commands`. `Err` : message pour le modèle.
pub fn run_describe(input: &Value) -> Result<Value, String> {
    if input.get("all").and_then(Value::as_bool) == Some(true) {
        return Ok(proposal_schema().clone());
    }
    let names: Vec<String> = input
        .get("names")
        .and_then(Value::as_array)
        .ok_or("missing array `names` (or `all: true`)")?
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if names.is_empty() {
        return Err("`names` is empty".into());
    }
    Ok(describe(&names))
}

/// Décode les commandes une par une. Une commande mal formée rend une erreur qui cite son
/// rang, son nom et SON schéma exact (le modèle se corrige en un tour, sans tout relire).
///
/// Un temps (`Flicks` dans le schéma) peut s'écrire `"125f"` : 125 images à `fps` (la cadence
/// de la séquence active), converties exactement en flicks avant la désérialisation.
pub fn decode(commands: &[Value], fps: Rational) -> Result<Vec<Command>, String> {
    let known = command_names();
    let mut decoded = Vec::with_capacity(commands.len());
    for (index, original) in commands.iter().enumerate() {
        let name = original
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if FORBIDDEN.contains(&name) {
            return Err(format!(
                "command {index}: `{name}` is not allowed for the assistant"
            ));
        }
        if !known.contains(&name) {
            return Err(format!(
                "command {index}: unknown type `{name}`. Valid types: {}",
                known.join(", ")
            ));
        }
        let mut raw = original.clone();
        frames_to_flicks(&mut raw, &definitions()[name], fps, 0);
        match serde_json::from_value::<Command>(raw) {
            Ok(command) => decoded.push(command),
            Err(e) => {
                return Err(format!(
                    "command {index} (`{name}`) is malformed: {e}. Exact schema of `{name}`: {}",
                    describe(&[name.to_string()])
                ));
            }
        }
    }
    Ok(decoded)
}

/// `"125f"` (ou `"-3f"`) → nombre d'images, sinon `None`.
fn frame_string(value: &Value) -> Option<i64> {
    value.as_str()?.trim().strip_suffix('f')?.parse().ok()
}

/// Remplace chaque `"<n>f"` placé là où le schéma attend un `Flicks` par sa valeur exacte en
/// flicks. Le schéma guide la descente (`$ref`, `anyOf`/`oneOf`/`allOf`, propriétés,
/// éléments) : un texte comme `"12f"` dans un titre n'est jamais touché.
fn frames_to_flicks(value: &mut Value, schema: &Value, fps: Rational, depth: usize) {
    // Les schémas des commandes sont peu profonds ; la borne protège d'une boucle de `$ref`.
    if depth > 24 {
        return;
    }
    if let Some(name) = schema
        .get("$ref")
        .and_then(Value::as_str)
        .and_then(|r| r.strip_prefix("#/$defs/"))
    {
        if name == "Flicks" {
            if let Some(frames) = frame_string(value) {
                *value = json!(Flicks::from_frame(frames, fps).0);
            }
            return;
        }
        frames_to_flicks(value, &definitions()[name], fps, depth + 1);
    }
    for key in ["anyOf", "oneOf", "allOf"] {
        for branch in schema
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            frames_to_flicks(value, branch, fps, depth + 1);
        }
    }
    match value {
        Value::Object(map) => {
            if let Some(properties) = schema.get("properties").and_then(Value::as_object) {
                for (key, field) in map.iter_mut() {
                    if let Some(field_schema) = properties.get(key) {
                        frames_to_flicks(field, field_schema, fps, depth + 1);
                    }
                }
            }
        }
        Value::Array(items) => {
            if let Some(item_schema) = schema.get("items") {
                for item in items {
                    frames_to_flicks(item, item_schema, fps, depth + 1);
                }
            }
        }
        _ => {}
    }
}

/// Retire de `$defs` les définitions qui ne sont plus référencées.
fn prune_definitions(schema: &mut Value) {
    let defs = schema["$defs"].clone();
    let mut used = BTreeSet::new();
    let mut pending = Vec::new();
    // On part de tout sauf `$defs`, puis on suit les `$ref` de proche en proche.
    let mut root = schema.clone();
    if let Some(map) = root.as_object_mut() {
        map.remove("$defs");
    }
    collect_refs(&root, &mut pending);
    while let Some(name) = pending.pop() {
        if used.insert(name.clone())
            && let Some(def) = defs.get(&name)
        {
            collect_refs(def, &mut pending);
        }
    }
    if let Some(map) = schema["$defs"].as_object_mut() {
        map.retain(|name, _| used.contains(name));
    }
}

fn collect_refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                if key == "$ref"
                    && let Some(name) = v.as_str().and_then(|r| r.strip_prefix("#/$defs/"))
                {
                    out.push(name.to_string());
                }
                collect_refs(v, out);
            }
        }
        Value::Array(items) => items.iter().for_each(|v| collect_refs(v, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_catalog_lists_every_allowed_command_once_and_no_reserved_one() {
        let catalog = catalog();
        // Tous les mots du catalogue qui sont des noms de commande : une ligne complète commence
        // par son nom, une famille de la boîte à outils les cite après les deux-points.
        let words: Vec<&str> = catalog
            .lines()
            .flat_map(|l| match l.strip_prefix("- ") {
                Some(family) => family
                    .split_once(": ")
                    .map_or(Vec::new(), |(_, names)| names.split(' ').collect()),
                None => l.split(' ').take(1).collect(),
            })
            .collect();
        for name in command_names() {
            assert_eq!(words.iter().filter(|w| **w == name).count(), 1, "{name}");
        }
        for name in FORBIDDEN {
            assert!(!words.contains(&name), "{name}");
        }
        assert!(catalog.contains("AddClip id media track at [duration mode source_in]: "));
    }

    #[test]
    fn every_toolbox_command_exists_and_is_open_to_the_assistant() {
        let known = command_names();
        for (family, names) in TOOLBOX {
            for name in names {
                assert!(known.contains(name), "{family}: {name}");
            }
        }
    }

    #[test]
    fn masks_slow_motion_and_caption_style_are_open_to_the_assistant() {
        let decoded = decode(
            &[
                json!({"type": "SetRetime", "clips": ["c1"], "mode": "blend"}),
                json!({"type": "RemoveMask", "clip": "c1", "mask": "m1"}),
            ],
            fps25(),
        );
        assert!(decoded.is_ok(), "{decoded:?}");
        let schema = describe(&["AddMask".into(), "SetCaptionStyle".into()]);
        assert!(schema.get("unknown").is_none(), "{schema}");
    }

    #[test]
    fn describing_a_command_gives_its_exact_schema_and_the_types_it_uses() {
        let out = describe(&["RippleDeleteRange".into(), "Nope".into()]);
        assert!(out["commands"]["RippleDeleteRange"]["required"].is_array());
        assert!(out["$defs"]["Flicks"].is_object());
        assert!(out["$defs"]["TrackId"].is_object());
        // Rien d'autre que ce qu'utilise la commande.
        assert!(out["$defs"].get("TextStylePatch").is_none());
        assert_eq!(out["unknown"], json!(["Nope"]));
    }

    #[test]
    fn the_served_schemas_are_stable_from_one_request_to_the_next() {
        assert_eq!(catalog(), catalog());
        let names = vec!["SetKeyframe".to_string(), "AddTextClip".to_string()];
        assert_eq!(describe(&names).to_string(), describe(&names).to_string());
    }

    fn fps25() -> Rational {
        Rational::new_unchecked(25, 1)
    }

    #[test]
    fn a_malformed_command_is_reported_with_its_own_schema() {
        let error = decode(
            &[
                json!({"type": "SetClipProp", "clip": "m1", "prop": "volume_db", "value": -3}),
                json!({"type": "AddMarker", "at": 0}),
            ],
            fps25(),
        )
        .unwrap_err();
        assert!(
            error.starts_with("command 1 (`AddMarker`) is malformed"),
            "{error}"
        );
        assert!(error.contains("Exact schema of `AddMarker`"));
        // Le schéma d'une seule commande, pas celui de toutes.
        assert!(!error.contains("\"AddTextClip\""));
        let unknown = decode(&[json!({"type": "MakeItPop"})], fps25()).unwrap_err();
        assert!(unknown.contains("unknown type `MakeItPop`"));
        let reserved = decode(&[json!({"type": "ImportFonts", "paths": []})], fps25()).unwrap_err();
        assert!(reserved.contains("not allowed"));
        // Relier un média = lire un fichier local choisi par l'agent.
        let relink = json!({"type": "RelinkMedia", "media": "m1", "path": "/Users/x/a.mov", "fingerprint": "f"});
        assert!(
            decode(&[relink], fps25())
                .unwrap_err()
                .contains("not allowed")
        );
    }

    #[test]
    fn times_written_in_frames_become_exact_flicks_and_texts_stay_untouched() {
        let decoded = decode(
            &[
                json!({"type": "AddTextClip", "id": "t", "track": "v1", "at": "50f",
                    "duration": "25f", "text": "12f"}),
                json!({"type": "SetClipFade", "clips": ["t"], "fade_out": {"duration": "5f"}}),
                json!({"type": "MoveKeyframes", "keys": [], "delta": "-3f"}),
            ],
            fps25(),
        )
        .unwrap();
        let out = serde_json::to_value(&decoded).unwrap();
        let frame = 28_224_000; // une image à 25 im./s
        assert_eq!(out[0]["at"], 50 * frame);
        assert_eq!(out[0]["duration"], 25 * frame);
        assert_eq!(out[0]["text"], "12f");
        assert_eq!(out[1]["fade_out"]["duration"], 5 * frame);
        assert_eq!(out[2]["delta"], -3 * frame);
    }
}
