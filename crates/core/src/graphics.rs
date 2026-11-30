//! Texte (V3, knowledge/12) : ce que montre un clip qui n'est pas un fichier.
//!
//! Ce module ne contient que des DONNÉES (le modèle) et des fonctions pures (validation,
//! patchs, révélation mot par mot). Le dessin est fait par `editor-graphics`, à partir de
//! ces données, de la même façon dans le viewer et à l'export.
//!
//! Les couleurs sont des chaînes hexadécimales `#RRGGBB` ou `#RRGGBBAA` : c'est ce qu'un LLM
//! écrit le plus sûrement, et c'est lisible dans le fichier projet.

use crate::model::{Animatable, Vec2};
use crate::text_animators::{TextAnimator, TextPath};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Content of a text clip (title, lower third, sticker…). Rendered by the shared compositor,
/// identical in the viewer and in the export.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TextSource {
    /// The text. `\n` starts a new line.
    pub text: String,
    pub style: TextStyle,
    /// Fraction of the words (or letters, see `style.reveal_unit`) shown, from 0 (nothing) to
    /// 1 (everything, default). Animate it with keyframes on `text_reveal` for a typewriter or
    /// a word-by-word cascade.
    #[serde(default = "full_reveal")]
    pub reveal: Animatable<f32>,
    /// Animators by letter, word or line (0.3), applied in order. Set with `SetTextAnimators`.
    #[serde(default)]
    pub animators: Vec<TextAnimator>,
    /// Lay the text along a path (0.3). Set with `SetTextPath`.
    #[serde(default)]
    pub path: Option<TextPath>,
    /// Subtitle (0.6.3): where the text comes from and the time of each word. Set by
    /// `AddCaptions`, kept by cuts, splits and trims. See `captions.rs`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub caption: Option<crate::captions::CaptionSource>,
}

impl TextSource {
    /// Texte sans animateur ni tracé.
    pub fn new(text: &str, style: TextStyle) -> TextSource {
        TextSource {
            text: text.to_owned(),
            style,
            reveal: full_reveal(),
            animators: Vec::new(),
            path: None,
            caption: None,
        }
    }
}

fn full_reveal() -> Animatable<f32> {
    Animatable::Static(1.0)
}

/// Look of a text. Sizes are in sequence pixels.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TextStyle {
    /// Font family: an embedded font ("Montserrat", "Anton", "Bebas Neue", "Archivo Black",
    /// "Poppins", "Inter", "Bangers", "Rubik", "Nunito", "DM Serif Display"), a system font,
    /// a font imported in the project, or "emoji" for the system emoji font (stickers).
    pub font_family: String,
    /// 100 (thin) to 900 (black). 400 = regular, 700 = bold.
    pub font_weight: u16,
    pub italic: bool,
    /// Font size in sequence pixels.
    pub font_size: f32,
    pub fill: Paint,
    /// Outline around the letters (social media style: 6 to 10 px, black).
    pub stroke: StrokeStyle,
    pub shadow: ShadowStyle,
    /// Soft halo around the letters.
    pub glow: GlowStyle,
    /// Box or pill behind the text.
    pub background: BackgroundStyle,
    pub align: TextAlign,
    /// Extra space between letters, in pixels (can be negative).
    pub letter_spacing: f32,
    /// Line height as a multiple of the font size (1.2 by default).
    pub line_height: f32,
    /// Show the text in capitals (the stored text keeps its case).
    pub uppercase: bool,
    /// Wrap lines longer than this width, in pixels. 0 = no automatic wrap.
    pub max_width: f32,
    /// Unit revealed by `reveal`: whole words or single letters.
    pub reveal_unit: RevealUnit,
    /// How each word or letter appears when `reveal` passes it.
    pub reveal_effect: RevealEffect,
    /// More outlines outside `stroke` (0.3), in order: each one wraps the previous ones
    /// (its `width` is added outside them). Disabled entries are skipped.
    #[serde(default)]
    pub extra_strokes: Vec<StrokeStyle>,
    /// More drop shadows under `shadow` (0.3), drawn in order. Disabled entries are skipped.
    #[serde(default)]
    pub extra_shadows: Vec<ShadowStyle>,
}

/// Plus grand nombre de contours ou d'ombres supplémentaires.
pub const MAX_EXTRA_LAYERS: usize = 8;

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle {
            font_family: "Montserrat".to_owned(),
            font_weight: 800,
            italic: false,
            font_size: 96.0,
            fill: Paint::Solid {
                color: "#FFFFFF".to_owned(),
            },
            stroke: StrokeStyle {
                enabled: false,
                color: "#000000".to_owned(),
                width: 8.0,
            },
            shadow: ShadowStyle {
                enabled: false,
                color: "#00000099".to_owned(),
                offset: Vec2 { x: 0.0, y: 6.0 },
                blur: 8.0,
            },
            glow: GlowStyle {
                enabled: false,
                color: "#FFFFFFAA".to_owned(),
                radius: 16.0,
            },
            background: BackgroundStyle {
                enabled: false,
                color: "#000000B3".to_owned(),
                shape: BackgroundShape::Box,
                padding: 24.0,
                corner_radius: 12.0,
            },
            align: TextAlign::Center,
            letter_spacing: 0.0,
            line_height: 1.2,
            uppercase: false,
            max_width: 0.0,
            reveal_unit: RevealUnit::Word,
            reveal_effect: RevealEffect::Fade,
            extra_strokes: Vec::new(),
            extra_shadows: Vec::new(),
        }
    }
}

/// A solid color or a linear gradient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Paint {
    Solid {
        /// "#RRGGBB" or "#RRGGBBAA".
        color: String,
    },
    LinearGradient {
        from: String,
        to: String,
        /// Direction in degrees: 0 = left to right, 90 = top to bottom.
        angle: f32,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct StrokeStyle {
    pub enabled: bool,
    pub color: String,
    /// Width of the outline outside the letters, in pixels.
    pub width: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct ShadowStyle {
    pub enabled: bool,
    pub color: String,
    /// Offset in pixels (+y goes down).
    pub offset: Vec2,
    /// Blur radius in pixels.
    pub blur: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct GlowStyle {
    pub enabled: bool,
    pub color: String,
    /// Size of the halo in pixels.
    pub radius: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct BackgroundStyle {
    pub enabled: bool,
    pub color: String,
    /// `box`: one rectangle behind the whole text; `pill`: one fully rounded shape per line;
    /// `line`: one rectangle per line (rounded by `corner_radius`); `word`: one rounded shape
    /// per word (`corner_radius` large = pills).
    pub shape: BackgroundShape,
    /// Space between the text and the edge of the background, in pixels.
    pub padding: f32,
    /// Corner radius in pixels (ignored for `pill`, always fully rounded).
    pub corner_radius: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundShape {
    Box,
    Pill,
    Line,
    Word,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum RevealUnit {
    Word,
    Letter,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
#[serde(rename_all = "snake_case")]
pub enum RevealEffect {
    /// Shows up at once (typewriter).
    Appear,
    Fade,
    /// Grows 80 % → 110 % → 100 %.
    Pop,
    /// Rises from slightly below while fading in.
    Slide,
}

/// Change some fields of a text style; omitted fields are left unchanged.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct TextStylePatch {
    pub font_family: Option<String>,
    pub font_weight: Option<u16>,
    pub italic: Option<bool>,
    pub font_size: Option<f32>,
    pub fill: Option<Paint>,
    pub stroke: Option<StrokeStyle>,
    pub shadow: Option<ShadowStyle>,
    pub glow: Option<GlowStyle>,
    pub background: Option<BackgroundStyle>,
    pub align: Option<TextAlign>,
    pub letter_spacing: Option<f32>,
    pub line_height: Option<f32>,
    pub uppercase: Option<bool>,
    pub max_width: Option<f32>,
    pub reveal_unit: Option<RevealUnit>,
    pub reveal_effect: Option<RevealEffect>,
    pub extra_strokes: Option<Vec<StrokeStyle>>,
    pub extra_shadows: Option<Vec<ShadowStyle>>,
}

impl TextStylePatch {
    /// Applique le patch : chaque champ présent remplace celui du style.
    pub fn apply_to(&self, style: &mut TextStyle) {
        // `if let Some(v) = &self.x` : « si le champ est fourni ». `clone` : les chaînes du
        // patch restent au patch (il peut resservir, par exemple dans le journal).
        if let Some(v) = &self.font_family {
            style.font_family = v.clone();
        }
        if let Some(v) = self.font_weight {
            style.font_weight = v;
        }
        if let Some(v) = self.italic {
            style.italic = v;
        }
        if let Some(v) = self.font_size {
            style.font_size = v;
        }
        if let Some(v) = &self.fill {
            style.fill = v.clone();
        }
        if let Some(v) = &self.stroke {
            style.stroke = v.clone();
        }
        if let Some(v) = &self.shadow {
            style.shadow = v.clone();
        }
        if let Some(v) = &self.glow {
            style.glow = v.clone();
        }
        if let Some(v) = &self.background {
            style.background = v.clone();
        }
        if let Some(v) = self.align {
            style.align = v;
        }
        if let Some(v) = self.letter_spacing {
            style.letter_spacing = v;
        }
        if let Some(v) = self.line_height {
            style.line_height = v;
        }
        if let Some(v) = self.uppercase {
            style.uppercase = v;
        }
        if let Some(v) = self.max_width {
            style.max_width = v;
        }
        if let Some(v) = self.reveal_unit {
            style.reveal_unit = v;
        }
        if let Some(v) = self.reveal_effect {
            style.reveal_effect = v;
        }
        if let Some(v) = &self.extra_strokes {
            style.extra_strokes = v.clone();
        }
        if let Some(v) = &self.extra_shadows {
            style.extra_shadows = v.clone();
        }
    }

    /// Ajoute à ce patch les champs fournis par `other` (surcharges qui s'empilent, V3).
    pub fn merge(&mut self, other: &TextStylePatch) {
        // `x.clone().or(y)` : la valeur de `other` si elle est fournie, sinon celle d'ici.
        self.font_family = other.font_family.clone().or(self.font_family.take());
        self.font_weight = other.font_weight.or(self.font_weight);
        self.italic = other.italic.or(self.italic);
        self.font_size = other.font_size.or(self.font_size);
        self.fill = other.fill.clone().or(self.fill.take());
        self.stroke = other.stroke.clone().or(self.stroke.take());
        self.shadow = other.shadow.clone().or(self.shadow.take());
        self.glow = other.glow.clone().or(self.glow.take());
        self.background = other.background.clone().or(self.background.take());
        self.align = other.align.or(self.align);
        self.letter_spacing = other.letter_spacing.or(self.letter_spacing);
        self.line_height = other.line_height.or(self.line_height);
        self.uppercase = other.uppercase.or(self.uppercase);
        self.max_width = other.max_width.or(self.max_width);
        self.reveal_unit = other.reveal_unit.or(self.reveal_unit);
        self.reveal_effect = other.reveal_effect.or(self.reveal_effect);
        self.extra_strokes = other.extra_strokes.clone().or(self.extra_strokes.take());
        self.extra_shadows = other.extra_shadows.clone().or(self.extra_shadows.take());
    }
}

// ---------------------------------------------------------------------------------------
// Validation (appelée par `apply` et par les invariants)
// ---------------------------------------------------------------------------------------

/// Couleur RGBA (0-255) lue depuis `#RRGGBB` ou `#RRGGBBAA`. `None` si la chaîne est invalide.
pub fn parse_color(hex: &str) -> Option<[u8; 4]> {
    let digits = hex.strip_prefix('#')?;
    if !(digits.len() == 6 || digits.len() == 8) || !digits.is_ascii() {
        return None;
    }
    // Deux caractères hexadécimaux par composante.
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    let alpha = if digits.len() == 8 { byte(6)? } else { 255 };
    Some([byte(0)?, byte(2)?, byte(4)?, alpha])
}

/// Message d'erreur (en anglais, lu par le LLM) si le style est invalide.
pub fn validate_text_style(style: &TextStyle) -> Result<(), String> {
    if style.font_family.trim().is_empty() {
        return Err("font_family must not be empty".into());
    }
    if !(1..=1000).contains(&style.font_weight) {
        return Err("font_weight must be between 1 and 1000".into());
    }
    finite_in(style.font_size, 1.0, 2000.0, "font_size")?;
    finite_in(style.letter_spacing, -500.0, 500.0, "letter_spacing")?;
    finite_in(style.line_height, 0.3, 5.0, "line_height")?;
    finite_in(style.max_width, 0.0, 100_000.0, "max_width")?;
    validate_paint(&style.fill)?;
    validate_stroke(&style.stroke)?;
    validate_shadow(&style.shadow)?;
    if style.extra_strokes.len() > MAX_EXTRA_LAYERS || style.extra_shadows.len() > MAX_EXTRA_LAYERS
    {
        return Err(format!(
            "at most {MAX_EXTRA_LAYERS} extra strokes and {MAX_EXTRA_LAYERS} extra shadows"
        ));
    }
    for stroke in &style.extra_strokes {
        validate_stroke(stroke)?;
    }
    for shadow in &style.extra_shadows {
        validate_shadow(shadow)?;
    }
    color(&style.glow.color, "glow.color")?;
    finite_in(style.glow.radius, 0.0, 500.0, "glow.radius")?;
    color(&style.background.color, "background.color")?;
    finite_in(style.background.padding, 0.0, 1000.0, "background.padding")?;
    finite_in(
        style.background.corner_radius,
        0.0,
        1000.0,
        "background.corner_radius",
    )?;
    Ok(())
}

fn validate_paint(paint: &Paint) -> Result<(), String> {
    match paint {
        Paint::Solid { color: c } => color(c, "color"),
        Paint::LinearGradient { from, to, angle } => {
            color(from, "from")?;
            color(to, "to")?;
            finite_in(*angle, -3600.0, 3600.0, "angle")
        }
    }
}

fn validate_stroke(stroke: &StrokeStyle) -> Result<(), String> {
    color(&stroke.color, "stroke.color")?;
    finite_in(stroke.width, 0.0, 500.0, "stroke.width")
}

fn validate_shadow(shadow: &ShadowStyle) -> Result<(), String> {
    color(&shadow.color, "shadow.color")?;
    finite_in(shadow.blur, 0.0, 500.0, "shadow.blur")?;
    finite_in(shadow.offset.x, -2000.0, 2000.0, "shadow.offset")?;
    finite_in(shadow.offset.y, -2000.0, 2000.0, "shadow.offset")
}

fn color(value: &str, what: &str) -> Result<(), String> {
    match parse_color(value) {
        Some(_) => Ok(()),
        None => Err(format!("{what} must be \"#RRGGBB\" or \"#RRGGBBAA\"")),
    }
}

fn finite_in(value: f32, min: f32, max: f32, what: &str) -> Result<(), String> {
    if value.is_finite() && (min..=max).contains(&value) {
        Ok(())
    } else {
        Err(format!("{what} must be between {min} and {max}"))
    }
}

// ---------------------------------------------------------------------------------------
// Révélation mot par mot (machine à écrire, cascade)
// ---------------------------------------------------------------------------------------

/// Avancement (0 = caché, 1 = posé) de chaque unité (mot ou lettre) pour une révélation
/// `reveal` dans [0, 1]. L'unité `i` sur `n` s'anime quand `reveal · n` passe de `i` à `i + 1` :
/// une cascade régulière, quel que soit le nombre d'unités. Fonction pure, partagée par le
/// rendu (viewer et export) : même temps → mêmes valeurs.
pub fn unit_progress(reveal: f32, units: usize) -> Vec<f32> {
    let reveal = if reveal.is_finite() {
        reveal.clamp(0.0, 1.0)
    } else {
        1.0
    };
    let shown = reveal * units as f32;
    (0..units)
        .map(|i| (shown - i as f32).clamp(0.0, 1.0))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_colors_are_read_with_or_without_alpha() {
        assert_eq!(parse_color("#FF8000"), Some([255, 128, 0, 255]));
        assert_eq!(parse_color("#00000080"), Some([0, 0, 0, 128]));
        assert_eq!(parse_color("FF8000"), None);
        assert_eq!(parse_color("#GG0000"), None);
        assert_eq!(parse_color("#é0000"), None);
    }

    #[test]
    fn the_default_style_is_valid() {
        assert_eq!(validate_text_style(&TextStyle::default()), Ok(()));
    }

    #[test]
    fn a_patch_changes_only_the_given_fields() {
        let mut style = TextStyle::default();
        TextStylePatch {
            font_size: Some(140.0),
            uppercase: Some(true),
            ..Default::default()
        }
        .apply_to(&mut style);
        assert_eq!(style.font_size, 140.0);
        assert!(style.uppercase);
        assert_eq!(style.font_family, "Montserrat");
    }

    #[test]
    fn half_revealed_text_shows_the_first_half_of_its_words() {
        assert_eq!(unit_progress(0.5, 4), vec![1.0, 1.0, 0.0, 0.0]);
        assert_eq!(unit_progress(0.625, 4), vec![1.0, 1.0, 0.5, 0.0]);
        assert_eq!(unit_progress(1.0, 3), vec![1.0, 1.0, 1.0]);
        assert_eq!(unit_progress(0.0, 2), vec![0.0, 0.0]);
    }
}
