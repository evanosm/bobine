//! Looks des sous-titres (2026-11-30) : de la DONNÉE dans `presets/captions.json`, le MÊME fichier
//! que les styles prêts de l'interface (`ui/src/project/captionStyles.ts`). Le calcul des tailles
//! et de la position copie `captionLook` du TS pas à pas (mêmes arrondis), pour que Bob et le
//! bouton de l'inspecteur donnent le même rendu. Bob choisit un look par son nom et peut en
//! retoucher quelques réglages (`with_overrides`), sans jamais écrire de `SetCaptionStyle`.

use editor_core::captions::{CaptionHighlight, HighlightMode};
use editor_core::graphics::{
    BackgroundShape, BackgroundStyle, GlowStyle, Paint, ShadowStyle, StrokeStyle, TextStylePatch,
    parse_color,
};
use editor_core::model::{Sequence, Vec2};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const LOOKS_JSON: &str = include_str!("../../../presets/captions.json");

/// Look par défaut (la pilule noire d'origine, défaut de l'interface aussi).
pub const DEFAULT_LOOK: &str = "pill";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Background {
    color: String,
    shape: BackgroundShape,
    #[serde(default)]
    radius: f64,
}

/// Une entrée de `presets/captions.json` (mêmes champs que `Spec` en TS).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    family: String,
    weight: u16,
    #[serde(default)]
    italic: bool,
    /// Taille relative à la taille de base du format.
    size: f64,
    /// Largeur moyenne d'un caractère, en em.
    em: f64,
    #[serde(default)]
    uppercase: bool,
    fill: String,
    #[serde(default)]
    stroke: f64,
    stroke_color: Option<String>,
    #[serde(default)]
    shadow: bool,
    background: Option<Background>,
    highlight: Option<CaptionHighlight>,
    /// Mots par sous-titre au plus (sinon : deux lignes pleines).
    words: Option<usize>,
    /// Centre du bloc en part de la hauteur depuis le haut, en vertical seulement.
    y: Option<f64>,
}

/// `BTreeMap` : ordre stable des noms (la description de l'outil n'en dépend pas d'une exécution
/// à l'autre, pour le cache).
fn specs() -> &'static BTreeMap<String, Spec> {
    static SPECS: OnceLock<BTreeMap<String, Spec>> = OnceLock::new();
    SPECS.get_or_init(|| {
        // Fichier du dépôt compilé dans le binaire : une erreur ici est un bug, vue par les tests.
        #[allow(clippy::expect_used)]
        serde_json::from_str(LOOKS_JSON).expect("presets/captions.json is valid")
    })
}

/// Les noms des looks, dans l'ordre alphabétique.
pub fn names() -> Vec<&'static str> {
    specs().keys().map(String::as_str).collect()
}

/// L'aspect complet d'une piste de sous-titres.
#[derive(Debug, Clone, PartialEq)]
pub struct CaptionLook {
    pub style: TextStylePatch,
    pub highlight: Option<CaptionHighlight>,
    /// Centre du bloc, en pixels de séquence depuis le centre de l'image.
    pub position: Vec2,
    /// Mots par sous-titre au plus.
    pub words: Option<usize>,
}

/// Le look `name` adapté au format de `sequence` (copie de `captionLook` en TS). `None` : nom
/// inconnu.
pub fn look(name: &str, sequence: &Sequence) -> Option<CaptionLook> {
    let spec = specs().get(name)?;
    let (w, h) = (sequence.width as f64, sequence.height as f64);
    let vertical = h > w;
    let base = h * if vertical { 0.035 } else { 0.045 };
    // En vertical, 70 % centrés : le bord droit reste avant les boutons des réseaux (85 %).
    let max_width = (w * if vertical { 0.7 } else { 0.85 }).round();
    // Même règle que le TS (`vertical` = plus haut que large), pas `captions::line_chars`.
    let line_chars = if vertical {
        16.0
    } else if w > h * 1.2 {
        36.0
    } else {
        28.0
    };
    let scale = spec.highlight.as_ref().map_or(1.0, |h| h.scale as f64);
    let fits = max_width / (line_chars * spec.em * scale);
    let size = (base * spec.size).min(fits).floor();
    let stroke = (size * spec.stroke).round();
    let padding = (h * 0.01).round();
    let style = TextStylePatch {
        font_family: Some(spec.family.clone()),
        font_weight: Some(spec.weight),
        italic: Some(spec.italic),
        font_size: Some(size as f32),
        fill: Some(Paint::Solid {
            color: spec.fill.clone(),
        }),
        stroke: Some(StrokeStyle {
            enabled: stroke > 0.0,
            color: spec
                .stroke_color
                .clone()
                .unwrap_or_else(|| "#000000".into()),
            width: stroke as f32,
        }),
        shadow: Some(ShadowStyle {
            enabled: spec.shadow,
            color: "#00000099".into(),
            offset: Vec2 {
                x: 0.0,
                y: (size * 0.06).round() as f32,
            },
            blur: (size * 0.1).round() as f32,
        }),
        glow: Some(GlowStyle {
            enabled: false,
            color: "#FFFFFFAA".into(),
            radius: 16.0,
        }),
        background: Some(BackgroundStyle {
            enabled: spec.background.is_some(),
            color: spec
                .background
                .as_ref()
                .map_or("#000000B3".into(), |b| b.color.clone()),
            shape: spec
                .background
                .as_ref()
                .map_or(BackgroundShape::Pill, |b| b.shape),
            padding: padding as f32,
            corner_radius: (size * spec.background.as_ref().map_or(0.0, |b| b.radius)).round()
                as f32,
        }),
        uppercase: Some(spec.uppercase),
        max_width: Some(max_width as f32),
        ..TextStylePatch::default()
    };
    // Le bloc de deux lignes finit à 27 % du bas en vertical (zone sûre des réseaux à 25 %, plus
    // la hauteur réelle des lignes et le mot actif agrandi), à 5,6 % en large ; un look qui fixe
    // sa hauteur (`y`) la garde en vertical, sans descendre sous cette limite.
    let bottom = h * if vertical { 0.23 } else { 0.444 };
    let lowest = (bottom - size * 1.2 - padding - stroke).floor();
    let y = match spec.y {
        Some(part) if vertical => (part * h - h / 2.0).round().min(lowest),
        _ => lowest,
    };
    Some(CaptionLook {
        style,
        highlight: spec.highlight.clone(),
        position: Vec2 {
            x: 0.0,
            y: y as f32,
        },
        words: spec.words,
    })
}

fn color(input: &Value, key: &str) -> Result<Option<String>, String> {
    match input.get(key).and_then(Value::as_str) {
        None => Ok(None),
        Some(c) if c == "none" => Ok(Some(c.into())),
        Some(c) if parse_color(c).is_some() => Ok(Some(c.into())),
        Some(c) => Err(format!("{key}: \"{c}\" is not #RRGGBB, #RRGGBBAA or none")),
    }
}

/// Le look choisi par Bob (`look`, défaut `pill`) puis ses retouches (objet `style`) : `font`, `weight`, `size`
/// (% de la hauteur), `color`, `outline`, `box` (couleur ou `none`), `active` (`accent`,
/// `single`, `dim`, `none`), `active_color`, `y` (% depuis le haut), `words`, `uppercase`,
/// `italic`. `Err` : message pour le modèle.
pub fn from_input(input: &Value, sequence: &Sequence) -> Result<CaptionLook, String> {
    let name = input
        .get("look")
        .and_then(Value::as_str)
        .unwrap_or(DEFAULT_LOOK);
    let mut look = look(name, sequence)
        .ok_or_else(|| format!("unknown look \"{name}\"; use one of {}", names().join(", ")))?;
    let h = sequence.height as f64;
    let input = input.get("style").unwrap_or(&Value::Null);
    let style = &mut look.style;
    if let Some(font) = input.get("font").and_then(Value::as_str) {
        style.font_family = Some(font.into());
    }
    if let Some(weight) = input.get("weight").and_then(Value::as_u64) {
        style.font_weight = Some(weight.clamp(100, 900) as u16);
    }
    if let Some(part) = input.get("size").and_then(Value::as_f64) {
        let old = style.font_size.unwrap_or(1.0) as f64;
        let size = (part.clamp(1.0, 20.0) / 100.0 * h).round();
        style.font_size = Some(size as f32);
        // Le contour suit la taille du texte.
        if let Some(stroke) = style.stroke.as_mut() {
            stroke.width = (stroke.width as f64 * size / old).round() as f32;
        }
    }
    if let Some(fill) = color(input, "color")?.filter(|c| c != "none") {
        style.fill = Some(Paint::Solid { color: fill });
    }
    let size = style.font_size.unwrap_or(0.0) as f64;
    if let (Some(outline), Some(stroke)) = (color(input, "outline")?, style.stroke.as_mut()) {
        stroke.enabled = outline != "none";
        if stroke.enabled {
            stroke.color = outline;
            if stroke.width <= 0.0 {
                stroke.width = (size * 0.1).round() as f32;
            }
        }
    }
    if let (Some(fill), Some(background)) = (color(input, "box")?, style.background.as_mut()) {
        background.enabled = fill != "none";
        if background.enabled {
            background.color = fill;
        }
    }
    for (key, on) in [
        ("uppercase", &mut style.uppercase),
        ("italic", &mut style.italic),
    ] {
        if let Some(value) = input.get(key).and_then(Value::as_bool) {
            *on = Some(value);
        }
    }
    let accent = color(input, "active_color")?.filter(|c| c != "none");
    match input.get("active").and_then(Value::as_str) {
        None => {
            if let (Some(c), Some(h)) = (accent, look.highlight.as_mut()) {
                h.color = c;
            }
        }
        Some("none") => look.highlight = None,
        Some(mode) => {
            let mode = match mode {
                "accent" => HighlightMode::Accent,
                "single" => HighlightMode::Single,
                "dim" => HighlightMode::Dim,
                other => return Err(format!("active: unknown mode \"{other}\"")),
            };
            let fallback = if mode == HighlightMode::Dim {
                "#8A8A8A"
            } else {
                "#FFE600"
            };
            let previous = look.highlight.take();
            look.highlight = Some(CaptionHighlight {
                mode,
                color: accent
                    .or_else(|| previous.as_ref().map(|h| h.color.clone()))
                    .unwrap_or_else(|| fallback.into()),
                scale: previous.map_or(1.0, |h| h.scale),
            });
        }
    }
    if let Some(part) = input.get("y").and_then(Value::as_f64) {
        look.position.y = (part.clamp(5.0, 75.0) / 100.0 * h - h / 2.0).round() as f32;
    }
    if let Some(words) = input.get("words").and_then(Value::as_u64) {
        look.words = Some(words.clamp(1, 12) as usize);
    }
    Ok(look)
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::Project;
    use serde_json::json;

    fn sequence(width: u32, height: u32) -> Sequence {
        let project = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let mut s = project.active().unwrap().clone();
        s.width = width;
        s.height = height;
        s
    }

    #[test]
    fn every_look_of_the_shared_file_is_readable() {
        let vertical = sequence(1080, 1920);
        assert!(names().len() >= 10);
        for name in names() {
            let look = look(name, &vertical).unwrap();
            assert!(look.style.font_size.unwrap() > 0.0, "{name}");
        }
    }

    // Mêmes valeurs que `captionStyles.test.ts` (« gives the same sizes as Bob »).
    #[test]
    fn a_look_has_the_same_sizes_as_the_interface() {
        let vertical = sequence(1080, 1920);
        let karaoke = look("karaoke", &vertical).unwrap();
        assert_eq!(karaoke.style.font_size, Some(54.0));
        assert_eq!(karaoke.position, Vec2 { x: 0.0, y: 352.0 });
        let podcast = look("podcast", &vertical).unwrap();
        assert_eq!(podcast.style.font_size, Some(63.0));
        assert_eq!(podcast.position, Vec2 { x: 0.0, y: 154.0 });
        let wide = look("pill", &sequence(1920, 1080)).unwrap();
        assert_eq!(wide.style.font_size, Some(48.0));
        assert_eq!(wide.position, Vec2 { x: 0.0, y: 410.0 });
    }

    #[test]
    fn bob_can_retouch_a_look_without_writing_a_style() {
        let vertical = sequence(1080, 1920);
        let input = json!({"look": "streamer", "style": {"size": 4, "outline": "#4C1D95",
            "active": "dim", "y": 60, "words": 4, "uppercase": false}});
        let look = from_input(&input, &vertical).unwrap();
        assert_eq!(look.style.font_size, Some(77.0));
        assert_eq!(look.style.stroke.as_ref().unwrap().color, "#4C1D95");
        assert_eq!(look.style.uppercase, Some(false));
        assert_eq!(look.highlight.as_ref().unwrap().mode, HighlightMode::Dim);
        assert_eq!(look.highlight.as_ref().unwrap().color, "#8A8A8A");
        assert_eq!(look.position.y, 192.0);
        assert_eq!(look.words, Some(4));
        assert!(from_input(&json!({"look": "nope"}), &vertical).is_err());
        assert!(from_input(&json!({"style": {"color": "yellow"}}), &vertical).is_err());
    }
}
