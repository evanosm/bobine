//! `draw` (2026-12-01, décision de l'utilisateur) : Bob illustre ses propos (schéma, icône,
//! flèche, encadré, compteur) en écrivant un petit SVG, que Rust CONVERTIT en éléments natifs
//! de Bobine : une forme par tracé (`AddShape`, tracé `BezierPath`), un clip texte par texte
//! (`AddTextClip`), le tout dans UN groupe (`AddGroup`) sur des pistes au-dessus de tout
//! (`index: 0`). Modifiable dans l'Inspector, animable par les préréglages (`animate`).
//!
//! Le SVG est lu par `editor_media::parse_svg` (lecture bornée et sûre, aucune ressource
//! externe) : jamais importé comme média, aucun code exécuté. Ce qui ne se convertit pas
//! (image, filtre, masque, tracé à trous) est laissé et dit à Bob.

use crate::llm::ToolDef;
use editor_core::model::{Project, Sequence, Vec2};
use editor_core::time::FLICKS_PER_SECOND;
use editor_core::{Flicks, Rational};
use editor_media::{DrawnPart, SvgText};
use serde_json::{Value, json};

/// Nom de l'outil.
pub const DRAW: &str = "draw";
/// Taille du SVG écrit par Bob, au plus (un schéma tient en quelques Ko).
pub const MAX_SVG_BYTES: usize = 32 * 1024;
/// Formes et textes par dessin, au plus : une piste chacun dans la timeline.
pub const MAX_PARTS: usize = 40;
/// Durée par défaut, en secondes.
const DEFAULT_SECONDS: i64 = 4;
/// Largeur par défaut, en fraction de la largeur du cadre.
const DEFAULT_WIDTH: f64 = 0.4;

/// Polices embarquées de Bobine (`editor_graphics::fonts::EMBEDDED`) : un texte dans une autre
/// police prend celle par défaut (Montserrat), pour un rendu identique partout.
const FONTS: [&str; 10] = [
    "Montserrat",
    "Anton",
    "Bebas Neue",
    "Archivo Black",
    "Poppins",
    "Inter",
    "Bangers",
    "Rubik",
    "Nunito",
    "DM Serif Display",
];

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: DRAW.into(),
        description: "Illustrate (diagram, icon, arrow, counter) with a small SVG with a \
            viewBox, no image, filter or mask: native shapes and texts in ONE group over the \
            video. Shown like `propose_transaction`."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "svg": {"type": "string"},
                "at_f": {"type": "integer"},
                "duration_f": {"type": "integer"},
                "place": {"type": "object", "description": "x, y (center), width: frame fractions"},
                "animate": {"type": "string", "description": "Entry preset or `draw`"}
            },
            "required": ["label", "svg"]
        }),
    }
}

/// Ce que donne un dessin : commandes, id du groupe, texte pour Bob.
pub struct Built {
    pub label: String,
    pub commands: Vec<Value>,
    pub group: String,
    pub text: String,
}

/// Les commandes du dessin. `playhead` : début par défaut ; `id_prefix` : préfixe des ids créés.
pub fn build(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
) -> Result<Built, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .unwrap_or("Dessin")
        .to_string();
    let svg = input
        .get("svg")
        .and_then(Value::as_str)
        .ok_or("`svg` is missing: write the drawing as an SVG with a viewBox")?;
    if svg.len() > MAX_SVG_BYTES {
        return Err(format!(
            "the SVG is too large ({} KB, at most {} KB): draw fewer, simpler shapes",
            svg.len() / 1024,
            MAX_SVG_BYTES / 1024
        ));
    }
    let parsed = editor_media::parse_svg(svg.as_bytes())
        .map_err(|reason| format!("the SVG was refused: {reason}"))?;

    let (at, duration) = timing(sequence, input, playhead);
    let (fit, center) = placement(sequence, input, parsed.size())?;
    let drawing = parsed.drawing(fit, center);
    if drawing.parts.is_empty() {
        return Err(format!(
            "nothing to draw in this SVG{}",
            notes_suffix(&drawing.notes)
        ));
    }
    if drawing.parts.len() > MAX_PARTS {
        return Err(format!(
            "too many parts ({}, at most {MAX_PARTS}: one track each): merge paths that share a \
            color into one `d`",
            drawing.parts.len()
        ));
    }

    let group = format!("{id_prefix}-draw");
    let group_track = format!("{group}.track");
    // La piste du groupe d'abord, puis une par élément en `index: 0` : le dernier dessiné du
    // SVG finit en haut, comme dans le SVG.
    let mut commands = vec![
        json!({"type": "AddTrack", "id": group_track, "kind": "video",
        "index": 0, "name": label}),
    ];
    let mut children = Vec::new();
    let mut unknown_fonts = Vec::new();
    let (mut shapes, mut texts) = (0, 0);
    for (i, part) in drawing.parts.iter().enumerate() {
        let id = format!("{group}.{i}");
        let track = format!("{id}.track");
        commands.push(
            json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0,
            "name": label}),
        );
        match part {
            DrawnPart::Shape(shape) => {
                shapes += 1;
                commands.push(
                    json!({"type": "AddShape", "id": id, "track": track, "at": at.0,
                    "duration": duration.0, "shape": shape.shape, "position": shape.position}),
                );
            }
            DrawnPart::Text(text) => {
                texts += 1;
                let (family, known) = font_of(text);
                if !known && let Some(asked) = text.families.first() {
                    unknown_fonts.push(asked.clone());
                }
                commands.push(json!({"type": "AddTextClip", "id": id, "track": track,
                    "at": at.0, "duration": duration.0, "text": text.text,
                    "style": text_style(text, family), "position": text.center}));
            }
        }
        children.push(id);
    }
    commands.push(
        json!({"type": "AddGroup", "id": group, "track": group_track,
        "clips": children, "layout": null}),
    );

    let mut text = format!(
        "Drawn as group `{group}`: {shapes} shape(s), {texts} text(s), {} to {} (frames), on \
        top of the video.",
        at.to_frame_floor(sequence.fps),
        (at + duration).to_frame_floor(sequence.fps)
    );
    if !unknown_fonts.is_empty() {
        unknown_fonts.dedup();
        text += &format!(
            " Font(s) {} not in Bobine: Montserrat used (fonts: {}).",
            unknown_fonts.join(", "),
            FONTS.join(", ")
        );
    }
    text += &notes_suffix(&drawing.notes);
    Ok(Built {
        label,
        commands,
        group,
        text,
    })
}

fn notes_suffix(notes: &[&str]) -> String {
    if notes.is_empty() {
        String::new()
    } else {
        format!(" Not converted: {}.", notes.join("; "))
    }
}

/// Début et durée : `at_f` (défaut : tête de lecture), `duration_f` (défaut : 4 s).
fn timing(sequence: &Sequence, input: &Value, playhead: Flicks) -> (Flicks, Flicks) {
    let fps: Rational = sequence.fps;
    let at = input
        .get("at_f")
        .and_then(Value::as_i64)
        .map_or(playhead, |f| Flicks::from_frame(f.max(0), fps));
    let duration = input
        .get("duration_f")
        .and_then(Value::as_i64)
        .filter(|f| *f > 0)
        .map_or(Flicks(DEFAULT_SECONDS * FLICKS_PER_SECOND), |f| {
            Flicks::from_frame(f, fps)
        });
    (at, duration)
}

/// Échelle (pixels de séquence par unité du SVG) et centre (depuis le centre du cadre) du
/// dessin posé dans `place` : `x`, `y` = centre, `width` = largeur, en fractions du cadre.
fn placement(sequence: &Sequence, input: &Value, size: (f32, f32)) -> Result<(f32, Vec2), String> {
    let place = input.get("place");
    let number = |key: &str, default: f64| {
        place
            .and_then(|p| p.get(key))
            .and_then(Value::as_f64)
            .unwrap_or(default)
    };
    let (x, y) = (number("x", 0.5), number("y", 0.5));
    let width = number("width", DEFAULT_WIDTH);
    if !(0.01..=2.0).contains(&width) || !(-0.5..=1.5).contains(&x) || !(-0.5..=1.5).contains(&y) {
        return Err(
            "`place`: x and y between 0 and 1 (center of the drawing), width between 0.01 and 2"
                .into(),
        );
    }
    let (w, h) = (f64::from(sequence.width), f64::from(sequence.height));
    let fit = (w * width) as f32 / size.0.max(1e-3);
    let center = Vec2 {
        x: ((x - 0.5) * w) as f32,
        y: ((y - 0.5) * h) as f32,
    };
    Ok((fit, center))
}

/// La police du texte : la première famille demandée que Bobine embarque, la serif de Bobine
/// pour `serif`, sinon Montserrat. `false` : une police nommée qui n'existe pas dans Bobine.
fn font_of(text: &SvgText) -> (&'static str, bool) {
    for family in &text.families {
        if let Some(font) = FONTS.iter().find(|f| f.eq_ignore_ascii_case(family)) {
            return (font, true);
        }
        if family == "serif" {
            return ("DM Serif Display", true);
        }
    }
    let generic = ["sans-serif", "serif", "monospace", "cursive", "fantasy"];
    let named = text.families.iter().any(|f| !generic.contains(&f.as_str()));
    ("Montserrat", !named)
}

fn text_style(text: &SvgText, family: &str) -> Value {
    let mut style = json!({
        "font_family": family,
        "font_weight": text.weight,
        "italic": text.italic,
        "font_size": (text.font_size * 10.0).round() / 10.0,
        "align": "center",
    });
    if let Some(color) = &text.color {
        style["fill"] = json!({"type": "solid", "color": color});
    }
    style
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(families: &[&str]) -> SvgText {
        SvgText {
            text: "42".into(),
            center: Vec2 { x: 0.0, y: 0.0 },
            font_size: 10.0,
            families: families.iter().map(|f| f.to_string()).collect(),
            weight: 400,
            italic: false,
            color: None,
        }
    }

    #[test]
    fn a_text_keeps_an_embedded_font_and_falls_back_to_montserrat() {
        assert_eq!(font_of(&text(&["anton"])), ("Anton", true));
        assert_eq!(font_of(&text(&["Comic Sans", "Inter"])), ("Inter", true));
        assert_eq!(font_of(&text(&["serif"])), ("DM Serif Display", true));
        assert_eq!(font_of(&text(&["sans-serif"])), ("Montserrat", true));
        assert_eq!(font_of(&text(&["Comic Sans"])), ("Montserrat", false));
    }
}
