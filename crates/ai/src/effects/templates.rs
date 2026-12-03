//! Gabarits d'effets (`presets/effects/*.json`) : des DONNÉES, pas du code par gabarit. Un
//! gabarit = un nom (fr, en), une description pour le modèle, des paramètres typés (bornes et
//! défauts) et une recette : une suite de briques (`build.rs`) qui réutilisent l'existant
//! (préréglages d'animation et de caméra, groupes, effets natifs, `draw`, bruitages, suivi).
//!
//! Le modèle choisit un gabarit et règle ses paramètres ; tout ce qu'il écrit est relu ici
//! (bornes, choix permis, couleurs, longueur des textes) avant la construction.

use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// Les fichiers, compilés dans le binaire (`include_str!` lit le fichier à la compilation).
const FILES: [&str; 19] = [
    include_str!("../../../../presets/effects/hook_title.json"),
    include_str!("../../../../presets/effects/punchy_title.json"),
    include_str!("../../../../presets/effects/word_emphasis.json"),
    include_str!("../../../../presets/effects/name_tag.json"),
    include_str!("../../../../presets/effects/name_tag_tracked.json"),
    include_str!("../../../../presets/effects/lower_third.json"),
    include_str!("../../../../presets/effects/impact_zoom.json"),
    include_str!("../../../../presets/effects/slow_zoom.json"),
    include_str!("../../../../presets/effects/punch_in.json"),
    include_str!("../../../../presets/effects/subject_glow.json"),
    include_str!("../../../../presets/effects/box_callout.json"),
    include_str!("../../../../presets/effects/arrow_callout.json"),
    include_str!("../../../../presets/effects/counter.json"),
    include_str!("../../../../presets/effects/style_transition.json"),
    include_str!("../../../../presets/effects/podcast_clean.json"),
    include_str!("../../../../presets/effects/gaming_look.json"),
    include_str!("../../../../presets/effects/glitch_hit.json"),
    include_str!("../../../../presets/effects/library_sound.json"),
    include_str!("../../../../presets/effects/library_overlay.json"),
];

/// Nom affiché d'un gabarit, dans les deux langues de l'interface.
#[derive(Debug, Clone, Deserialize)]
pub struct Names {
    pub fr: String,
    pub en: String,
}

impl Names {
    pub fn get(&self, language: &str) -> &str {
        if language.starts_with("fr") {
            &self.fr
        } else {
            &self.en
        }
    }
}

/// Le sujet dont un gabarit a besoin.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubjectNeed {
    #[default]
    None,
    Optional,
    Required,
}

/// Un paramètre réglable par le modèle.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Param {
    Number {
        min: f64,
        max: f64,
        default: f64,
        about: String,
    },
    Bool {
        default: bool,
        about: String,
    },
    Choice {
        choices: Vec<String>,
        default: String,
        about: String,
    },
    /// Un texte affiché. `from_cue` : par défaut, les mots du repère choisi ; `optional` : peut
    /// rester vide (rôle, sous-titre).
    Text {
        max: usize,
        #[serde(default)]
        from_cue: bool,
        #[serde(default)]
        optional: bool,
        about: String,
    },
    /// « #RRGGBB » ou « #RRGGBBAA ».
    Color {
        default: String,
        about: String,
    },
    /// Un élément de la bibliothèque de l'utilisateur, cité par son numéro (`L3`).
    /// `kind` : `audio` ou `visual` (vidéo ou image).
    Library {
        kind: String,
        about: String,
    },
}

/// Un gabarit tel qu'écrit dans son fichier.
#[derive(Debug, Clone, Deserialize)]
pub struct Template {
    pub id: String,
    pub name: Names,
    /// Pour le modèle (anglais, comme le reste du prompt).
    pub about: String,
    pub families: Vec<String>,
    /// Le genre de repère qui lui va : `word`, `sentence`, `hit`, `beat` ou `clip`.
    pub cue: String,
    #[serde(default)]
    pub subject: SubjectNeed,
    #[serde(default)]
    pub params: BTreeMap<String, Param>,
    /// Les briques, avec `$param` pour une valeur et `{param}` dans un texte (SVG).
    pub recipe: Vec<Value>,
}

/// Tous les gabarits, dans l'ordre de `FILES` (le prompt n'en dépend pas d'une demande à
/// l'autre). Un fichier illisible est une erreur de développement : le test le voit.
pub fn all() -> &'static [Template] {
    static ALL: OnceLock<Vec<Template>> = OnceLock::new();
    ALL.get_or_init(|| {
        FILES
            .iter()
            .filter_map(|text| serde_json::from_str::<Template>(text).ok())
            .collect()
    })
}

/// Nombre de fichiers de gabarits (pour le test qui vérifie qu'aucun n'est écarté).
pub fn file_count() -> usize {
    FILES.len()
}

pub fn find(id: &str) -> Option<&'static Template> {
    all().iter().find(|t| t.id == id)
}

/// Une ligne par gabarit pour le modèle : id, familles, ce qu'il fait, repère, sujet, réglages.
pub fn catalog() -> String {
    let mut out = String::new();
    for t in all() {
        let subject = match t.subject {
            SubjectNeed::None => "",
            SubjectNeed::Optional => " Subject: optional.",
            SubjectNeed::Required => " Subject: required.",
        };
        let params: Vec<String> = t
            .params
            .iter()
            .map(|(key, p)| format!("{key} ({})", describe(p)))
            .collect();
        let params = if params.is_empty() {
            String::new()
        } else {
            format!(" Params: {}.", params.join("; "))
        };
        out.push_str(&format!(
            "- {} [{}] {} Cue: {}.{subject}{params}\n",
            t.id,
            t.families.join(", "),
            t.about,
            t.cue
        ));
    }
    out
}

fn describe(p: &Param) -> String {
    match p {
        Param::Number {
            min,
            max,
            default,
            about,
        } => format!("{about}, {min} to {max}, default {default}"),
        Param::Bool { default, about } => format!("{about}, true/false, default {default}"),
        Param::Choice {
            choices,
            default,
            about,
        } => format!("{about}: {}, default {default}", choices.join("|")),
        Param::Text { max, about, .. } => format!("{about}, at most {max} characters"),
        Param::Color { default, about } => format!("{about}, #RRGGBB, default {default}"),
        Param::Library { kind, about } => format!("{about} ({kind})"),
    }
}

/// Une couleur « #RRGGBB » ou « #RRGGBBAA ».
pub fn is_color(text: &str) -> bool {
    let hex = text.strip_prefix('#').unwrap_or("");
    (hex.len() == 6 || hex.len() == 8) && hex.chars().all(|c| c.is_ascii_hexdigit())
}

/// Les réglages relus : ceux du modèle bornés et vérifiés, les autres à leur défaut. `cue_text` :
/// les mots du repère choisi (défaut d'un texte `from_cue`). `library` : (numéro, genre) de
/// chaque élément de la bibliothèque. `Err` : message pour le modèle.
pub fn resolve(
    template: &Template,
    given: &Value,
    cue_text: Option<&str>,
    library: &[(usize, String)],
) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for (key, param) in &template.params {
        let value = given.get(key).filter(|v| !v.is_null());
        let resolved = match param {
            Param::Number {
                min, max, default, ..
            } => {
                let n = value.and_then(Value::as_f64).unwrap_or(*default);
                json!(n.clamp(*min, *max))
            }
            Param::Bool { default, .. } => {
                json!(value.and_then(Value::as_bool).unwrap_or(*default))
            }
            Param::Choice {
                choices, default, ..
            } => match value.and_then(Value::as_str) {
                None => json!(default),
                Some(v) if choices.iter().any(|c| c == v) => json!(v),
                Some(v) => {
                    return Err(format!(
                        "`{key}`: `{v}` is not one of {}",
                        choices.join(", ")
                    ));
                }
            },
            Param::Text { max, from_cue, .. } => {
                let text = value
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    // Les mots du repère, sans le point final de la phrase transcrite.
                    .or(if *from_cue {
                        cue_text.map(|t| t.trim().trim_end_matches(['.', ',', ';', ':']))
                    } else {
                        None
                    })
                    .unwrap_or("");
                // Coupé à `max` caractères (jamais au milieu d'un caractère).
                json!(text.chars().take(*max).collect::<String>().trim())
            }
            Param::Color { default, .. } => {
                let color = value
                    .and_then(Value::as_str)
                    .filter(|c| is_color(c))
                    .unwrap_or(default);
                json!(color.to_uppercase())
            }
            Param::Library { kind, .. } => {
                let Some(value) = value else {
                    return Err(format!(
                        "`{key}`: name a library item by its number (L1, L2…)"
                    ));
                };
                let number = library_number(value)
                    .ok_or_else(|| format!("`{key}`: a library item is cited as L1, L2…"))?;
                let Some((_, item_kind)) = library.iter().find(|(n, _)| *n == number) else {
                    return Err(format!("`{key}`: there is no library item L{number}"));
                };
                let fits = match kind.as_str() {
                    "audio" => item_kind == "audio",
                    _ => item_kind == "video" || item_kind == "image",
                };
                if !fits {
                    return Err(format!("`{key}`: L{number} is {item_kind}, not {kind}"));
                }
                json!(number)
            }
        };
        out.insert(key.clone(), resolved);
    }
    // Un texte vide là où il en faut un : refusé (rien à afficher).
    for (key, param) in &template.params {
        if let Param::Text {
            from_cue, optional, ..
        } = param
            && !optional
            && out.get(key).and_then(Value::as_str) == Some("")
        {
            let hint = if *from_cue {
                " (or a cue with words)"
            } else {
                ""
            };
            return Err(format!("`{key}` is empty: write the text{hint}"));
        }
    }
    Ok(out)
}

/// `L3`, `"3"` ou `3` → 3.
pub fn library_number(value: &Value) -> Option<usize> {
    if let Some(n) = value.as_u64() {
        return usize::try_from(n).ok();
    }
    let text = value.as_str()?.trim();
    let digits = text
        .strip_prefix('L')
        .or_else(|| text.strip_prefix('l'))
        .unwrap_or(text);
    digits.parse().ok()
}

/// Une valeur vraie pour `if` : un booléen vrai, un nombre non nul, un texte non vide et qui
/// n'est pas `none`.
pub fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|x| x != 0.0),
        Some(Value::String(s)) => !s.is_empty() && s != "none",
        _ => false,
    }
}

/// Remplace les réglages dans une brique : `"$clé"` devient la valeur, `{clé}` dans un texte
/// devient la valeur écrite (échappée pour XML dans un SVG : le texte vient du modèle).
pub fn substitute(value: &Value, params: &Map<String, Value>) -> Value {
    match value {
        Value::String(s) => {
            if let Some(key) = s.strip_prefix('$')
                && let Some(v) = params.get(key)
            {
                return v.clone();
            }
            if s.contains('{') {
                let mut out = s.clone();
                for (key, v) in params {
                    let text = match v {
                        Value::String(t) => xml_escape(t),
                        other => other.to_string(),
                    };
                    out = out.replace(&format!("{{{key}}}"), &text);
                }
                return Value::String(out);
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(|v| substitute(v, params)).collect()),
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(k, v)| (k.clone(), substitute(v, params)))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn xml_escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('\'', "&apos;")
        .replace('"', "&quot;")
}
