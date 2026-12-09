//! Compositions HyperFrames (0.9, `docs/milestones/0.9.md`, lot 2).
//!
//! Une composition est un MÉDIA comme une vidéo : `MediaAsset.path` = sa page HTML, `MediaInfo` =
//! vidéo (durée, taille, cadence lues dans la page). Ce qui la distingue : `MediaAsset.composition`,
//! les réglages qu'elle déclare (`data-composition-variables` de HyperFrames), posés par l'app
//! seule (`SetMediaComposition`, interdite à Bob et au MCP comme `SetMediaInfo`). Chaque clip
//! choisit ses valeurs (`ClipProps.composition_values`, `SetCompositionValues`, ouverte à Bob).
//! Rogner, vitesse, parenté, caméra, effets, masques, fusion : le chemin des médias, rien de plus.
//!
//! Sécurité : une page reçue est hostile. Le modèle ne garde que des données bornées
//! (`MAX_VARIABLES`, `MAX_TEXT`) ; la page ne s'exécute que dans le bac à sable du rendu.

use crate::error::CommandError;
use crate::ids::{ClipId, MediaId};
use crate::model::{Clip, MediaKind, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Réglages déclarés par une composition, au plus.
pub const MAX_VARIABLES: usize = 64;
/// Longueur d'un texte (id, libellé, valeur, choix), en caractères, au plus.
pub const MAX_TEXT: usize = 2000;
/// Choix d'un réglage `enum`, au plus.
pub const MAX_OPTIONS: usize = 64;

/// What the app read in a composition page (0.9). Set by the app, never by the assistant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CompositionInfo {
    /// Settings declared by the page, in its order.
    pub variables: Vec<CompositionVariable>,
}

/// One setting of a composition, as HyperFrames declares it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct CompositionVariable {
    pub id: String,
    pub label: String,
    #[serde(flatten)]
    pub kind: VariableKind,
    pub default: CompositionValue,
}

/// Type of a setting, with its bounds or choices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum VariableKind {
    String,
    Number {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        min: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<f64>,
    },
    Boolean,
    /// A CSS color (`#0f53fa`, `rgb(...)`).
    Color,
    /// One of `options` (their `value`).
    Enum {
        options: Vec<EnumOption>,
    },
    /// A font family name.
    Font,
    /// An image path or URL, read by the page.
    Image,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct EnumOption {
    pub value: String,
    pub label: String,
}

/// Value of a setting: text (string, color, enum, font, image), number or switch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(untagged)]
pub enum CompositionValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// Values chosen on a clip, by setting id. A setting left out keeps its default.
pub type CompositionValues = BTreeMap<String, CompositionValue>;

/// Problème d'un descriptif reçu (bornes, doublons, défauts du bon type).
pub fn info_problem(info: &CompositionInfo) -> Option<String> {
    if info.variables.len() > MAX_VARIABLES {
        return Some(format!(
            "a composition has at most {MAX_VARIABLES} settings"
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for v in &info.variables {
        if v.id.is_empty() || !seen.insert(v.id.as_str()) {
            return Some(format!("setting ids are unique and not empty ({:?})", v.id));
        }
        if v.id.chars().count() > MAX_TEXT || v.label.chars().count() > MAX_TEXT {
            return Some(format!(
                "setting {}: text longer than {MAX_TEXT} characters",
                v.id
            ));
        }
        if let VariableKind::Enum { options } = &v.kind {
            let too_long = options
                .iter()
                .any(|o| o.value.chars().count() > MAX_TEXT || o.label.chars().count() > MAX_TEXT);
            if options.is_empty() || options.len() > MAX_OPTIONS || too_long {
                return Some(format!(
                    "setting {}: 1 to {MAX_OPTIONS} choices of at most {MAX_TEXT} characters",
                    v.id
                ));
            }
        }
        if let Some(problem) = value_problem(&v.kind, &v.default) {
            return Some(format!("setting {}: default {problem}", v.id));
        }
    }
    None
}

/// Problème d'une valeur pour un type de réglage ; `None` si elle convient.
pub fn value_problem(kind: &VariableKind, value: &CompositionValue) -> Option<String> {
    match (kind, value) {
        (VariableKind::Boolean, CompositionValue::Bool(_)) => None,
        (VariableKind::Number { min, max, .. }, CompositionValue::Number(n)) => {
            if !n.is_finite() {
                Some("is not a finite number".into())
            } else if min.is_some_and(|m| *n < m) || max.is_some_and(|m| *n > m) {
                Some(format!("is out of [{min:?}, {max:?}]"))
            } else {
                None
            }
        }
        (VariableKind::Enum { options }, CompositionValue::Text(t)) => {
            (!options.iter().any(|o| &o.value == t))
                .then(|| format!("{t:?} is not one of the choices"))
        }
        (
            VariableKind::String | VariableKind::Color | VariableKind::Font | VariableKind::Image,
            CompositionValue::Text(t),
        ) => {
            (t.chars().count() > MAX_TEXT).then(|| format!("is longer than {MAX_TEXT} characters"))
        }
        _ => Some("has the wrong type".into()),
    }
}

/// Problème des valeurs d'un clip contre les réglages déclarés.
pub fn values_problem(info: &CompositionInfo, values: &CompositionValues) -> Option<String> {
    for (id, value) in values {
        let Some(variable) = info.variables.iter().find(|v| &v.id == id) else {
            return Some(format!("the composition has no setting {id:?}"));
        };
        if let Some(problem) = value_problem(&variable.kind, value) {
            return Some(format!("setting {id}: {problem}"));
        }
    }
    None
}

/// Mark a media as a HyperFrames composition, once the app has read its page (0.9). App only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetMediaComposition {
    pub media: MediaId,
    pub composition: CompositionInfo,
}

pub(crate) fn set_media_composition(
    project: &mut Project,
    c: &SetMediaComposition,
) -> Result<(), CommandError> {
    if let Some(problem) = info_problem(&c.composition) {
        return Err(CommandError::out_of_range("composition", problem));
    }
    let index = project
        .media
        .iter()
        .position(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    let mut asset = project.media[index].clone();
    asset.composition = Some(Box::new(c.composition.clone()));
    project.media.set(index, asset);
    Ok(())
}

/// Une composition est une vidéo (une fois sondée), aux réglages bornés.
pub(crate) fn media_problem(asset: &crate::model::MediaAsset) -> Option<String> {
    let info = asset.composition.as_ref()?;
    if asset
        .info
        .as_ref()
        .is_some_and(|i| i.kind != MediaKind::Video)
    {
        return Some(format!("media {}: a composition is a video", asset.id));
    }
    info_problem(info).map(|p| format!("media {}: {p}", asset.id))
}

/// Choose the settings of a composition clip (0.9). `values` replaces all the chosen values;
/// a setting left out keeps the default of the composition, `{}` resets them all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetCompositionValues {
    pub clip: ClipId,
    pub values: CompositionValues,
}

pub(crate) fn set_composition_values(
    project: &mut Project,
    c: &SetCompositionValues,
) -> Result<(), CommandError> {
    let seq = crate::apply::active_mut(project)?;
    let media = crate::apply::clip(seq, &c.clip)?.media().cloned();
    let info = media
        .as_ref()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.composition.clone());
    let Some(info) = info else {
        return Err(CommandError::WrongClipKind {
            clip: c.clip.clone(),
            expected: "a clip of a composition".into(),
        });
    };
    if let Some(problem) = values_problem(&info, &c.values) {
        return Err(CommandError::out_of_range("values", problem));
    }
    let values = (!c.values.is_empty()).then(|| Box::new(c.values.clone()));
    let seq = crate::apply::active_mut(project)?;
    crate::apply::update_clip(seq, &c.clip, |clip| clip.props.composition_values = values)
}

/// Problème des valeurs d'un clip reçu (projet, collage) : seulement sur une composition, et
/// valides contre ses réglages.
pub(crate) fn clip_values_problem(project: &Project, clip: &Clip) -> Option<String> {
    let values = clip.props.composition_values.as_ref()?;
    let info = clip
        .media()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.composition.as_ref());
    match info {
        None => Some(format!(
            "clip {}: composition settings on a clip that is not a composition",
            clip.id
        )),
        Some(info) => values_problem(info, values).map(|p| format!("clip {}: {p}", clip.id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info() -> CompositionInfo {
        serde_json::from_str(
            r##"{"variables": [
              {"id": "title", "label": "Titre", "type": "string", "default": "Bonjour"},
              {"id": "speed", "label": "Rythme", "type": "number", "min": 0.5, "max": 2, "default": 1},
              {"id": "tint", "label": "Couleur", "type": "color", "default": "#0f53fa"},
              {"id": "enter", "label": "Entrée", "type": "enum",
               "options": [{"value": "pop", "label": "Pop"}, {"value": "fade", "label": "Fondu"}], "default": "pop"},
              {"id": "logo", "label": "Logo", "type": "boolean", "default": true}
            ]}"##,
        )
        .expect("déclarations HyperFrames")
    }

    #[test]
    fn hyperframes_declarations_are_read_and_valid() {
        let info = info();
        assert_eq!(info.variables.len(), 5);
        assert_eq!(info_problem(&info), None);
        assert_eq!(info.variables[1].default, CompositionValue::Number(1.0));
    }

    #[test]
    fn values_are_checked_against_the_declared_settings() {
        let info = info();
        let ok: CompositionValues = serde_json::from_str(
            r#"{"title": "Assurance auto", "speed": 1.5, "enter": "fade", "logo": false}"#,
        )
        .expect("valeurs");
        assert_eq!(values_problem(&info, &ok), None);
        for bad in [
            r#"{"speed": 3}"#,
            r#"{"speed": "vite"}"#,
            r#"{"enter": "rebond"}"#,
            r#"{"inconnu": 1}"#,
            r#"{"logo": "oui"}"#,
        ] {
            let values: CompositionValues = serde_json::from_str(bad).expect("valeurs");
            assert!(values_problem(&info, &values).is_some(), "{bad} accepté");
        }
    }

    #[test]
    fn a_default_of_the_wrong_type_or_duplicate_ids_are_refused() {
        let mut info = info();
        info.variables[0].default = CompositionValue::Number(2.0);
        assert!(info_problem(&info).is_some());
        let mut info = self::tests::info();
        info.variables[1].id = "title".into();
        assert!(info_problem(&info).is_some());
    }
}
