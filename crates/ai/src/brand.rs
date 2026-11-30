//! Appliquer le kit de marque (2026-11-30, docs/compte/kit-de-marque.md) : filigrane, carte de
//! fin, police et couleurs des titres et des sous-titres. UN calcul pour le geste de l'app
//! (IPC `plan_brand_kit`), Bob et le MCP (`apply_preset` `brand.*`).
//!
//! Le logo s'importe ICI, depuis le kit (chemin et sondage gardés par l'app), jamais par Bob :
//! ces commandes, et `SetCaptionStyle`, sont rendues à part (`BrandPlan::trusted`) et passent
//! sans la barrière « Bob n'importe rien » de `validate_proposal`. Le reste est validé comme
//! une proposition écrite.
//!
//! Chaque partie se pose sur SES pistes (nommées ci-dessous) : réappliquer le kit les remplace
//! au lieu d'empiler un deuxième filigrane ou une deuxième carte de fin.

use crate::caption_looks;
use editor_core::Flicks;
use editor_core::brand::{BrandKit, Corner, WatermarkKind};
use editor_core::captions::HighlightMode;
use editor_core::model::{
    Animatable, ClipSource, Project, Sequence, Track, TrackKind, TrackRole, Vec2,
};
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource};
use editor_core::time::Rational;
use serde_json::{Value, json};

/// Les parties qu'on peut appliquer : `brand.apply` = toutes celles réglées dans le kit.
pub const NAMES: [&str; 4] = ["apply", "watermark", "end_card", "text"];

/// Noms des pistes posées par le kit (contenu du projet, pas du texte d'interface).
pub const WATERMARK_TRACK: &str = "Marque · filigrane";
pub const END_CARD_TRACK: &str = "Marque · carte de fin";
pub const END_CARD_BACKDROP_TRACK: &str = "Marque · fond de fin";

fn brand_track(track: &Track) -> bool {
    [WATERMARK_TRACK, END_CARD_TRACK, END_CARD_BACKDROP_TRACK].contains(&track.name.as_str())
}

/// Les commandes d'un kit appliqué. `trusted` : construites par Rust depuis le kit (import du
/// logo, style des pistes de sous-titres), à poser AVANT `commands`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct BrandPlan {
    pub trusted: Vec<Value>,
    pub commands: Vec<Value>,
    /// Ce qui a été fait, en anglais, pour Bob.
    pub done: Vec<String>,
}

impl BrandPlan {
    /// Toutes les commandes dans l'ordre d'application (geste de l'app).
    pub fn all(&self) -> Vec<Value> {
        [self.trusted.clone(), self.commands.clone()].concat()
    }
}

/// Fin de la séquence sans les pistes du kit (la carte de fin se pose après).
fn content_end(sequence: &Sequence) -> Flicks {
    sequence
        .tracks
        .iter()
        .filter(|t| !brand_track(t))
        .flat_map(|t| t.clips.iter().map(|c| c.end()))
        .max()
        .unwrap_or(Flicks::ZERO)
}

/// Retire les pistes `name` déjà posées par un kit (non verrouillées). `Err` si l'une est
/// verrouillée : le kit ne touche jamais une piste verrouillée.
fn remove_tracks(sequence: &Sequence, name: &str, out: &mut Vec<Value>) -> Result<(), String> {
    for track in sequence.tracks.iter().filter(|t| t.name == name) {
        if track.locked {
            return Err(format!("track \"{name}\" is locked"));
        }
        out.push(json!({"type": "RemoveTrack", "track": track.id.0}));
    }
    Ok(())
}

/// Marges hors des zones des boutons et du texte des applis (vertical : colonne de droite
/// 15 %, légende du bas 25 %), en pixels.
struct Margins {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
}

fn margins(w: f64, h: f64) -> Margins {
    if h > w {
        Margins {
            left: w * 0.05,
            right: w * 0.15,
            top: h * 0.08,
            bottom: h * 0.25,
        }
    } else {
        Margins {
            left: w * 0.04,
            right: w * 0.04,
            top: h * 0.05,
            bottom: h * 0.06,
        }
    }
}

/// Centre d'une boîte `bw` × `bh` collée au coin, en pixels depuis le centre de l'image (y vers
/// le bas).
fn corner_center(corner: Corner, w: f64, h: f64, bw: f64, bh: f64) -> Vec2 {
    let m = margins(w, h);
    let x = match corner {
        Corner::TopLeft | Corner::BottomLeft => -w / 2.0 + m.left + bw / 2.0,
        Corner::TopRight | Corner::BottomRight => w / 2.0 - m.right - bw / 2.0,
    };
    let y = match corner {
        Corner::TopLeft | Corner::TopRight => -h / 2.0 + m.top + bh / 2.0,
        Corner::BottomLeft | Corner::BottomRight => h / 2.0 - m.bottom - bh / 2.0,
    };
    Vec2 {
        x: x.round() as f32,
        y: y.round() as f32,
    }
}

fn solid(color: &str) -> Value {
    json!({"type": "solid", "color": color})
}

/// Le média du logo dans le projet : celui déjà importé (même chemin ou même empreinte), sinon
/// un import construit ici (`trusted`).
fn logo_media(
    project: &Project,
    kit: &BrandKit,
    id_prefix: &str,
    plan: &mut BrandPlan,
) -> Option<String> {
    let logo = kit.logo.as_ref()?;
    if let Some(known) = project
        .media
        .iter()
        .find(|m| m.path == logo.path || m.fingerprint == logo.fingerprint)
    {
        return Some(known.id.0.clone());
    }
    let id = format!("{id_prefix}-brand-logo");
    plan.trusted.push(json!({"type": "ImportMedia", "assets": [{
        "id": id, "path": logo.path, "fingerprint": logo.fingerprint}]}));
    plan.trusted
        .push(json!({"type": "SetMediaInfo", "media": id, "info": logo.info}));
    // Un logo SVG se pose comme tout média vectoriel : le descriptif lu par l'app (calque SVG entier).
    if let Some(vector) = &logo.vector {
        plan.trusted
            .push(json!({"type": "SetMediaVector", "media": id, "vector": vector}));
    }
    Some(id)
}

fn watermark(
    project: &Project,
    sequence: &Sequence,
    kit: &BrandKit,
    id_prefix: &str,
    plan: &mut BrandPlan,
) -> Result<(), String> {
    let mark = &kit.watermark;
    let end = content_end(sequence);
    if end == Flicks::ZERO {
        return Err("the sequence is empty: nothing to watermark".into());
    }
    remove_tracks(sequence, WATERMARK_TRACK, &mut plan.commands)?;
    let (w, h) = (sequence.width as f64, sequence.height as f64);
    let track = format!("{id_prefix}-brand-wm");
    let clip = format!("{id_prefix}-brand-wm-clip");
    // Tout en haut : le filigrane passe devant la vidéo.
    plan.commands.push(
        json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0,
        "name": WATERMARK_TRACK}),
    );
    let width = w * mark.size as f64 / 100.0;
    match mark.kind {
        WatermarkKind::Logo => {
            let logo = kit.logo.as_ref().ok_or("the brand kit has no logo")?;
            let media = logo_media(project, kit, id_prefix, plan).ok_or("no logo")?;
            let (lw, lh) = (logo.info.width as f64, logo.info.height as f64);
            // À l'échelle 1, une image est ajustée DANS le cadre (`render::layout::fit_inside`).
            let fit = (w / lw).min(h / lh);
            let scale = width / (lw * fit);
            let height = lh * fit * scale;
            let position = corner_center(mark.corner, w, h, width, height);
            plan.commands
                .push(json!({"type": "AddClip", "id": clip, "media": media,
                "track": track, "at": 0, "duration": end.0}));
            plan.commands.push(
                json!({"type": "SetClipProp", "clip": clip, "prop": "position",
                "value": position}),
            );
            plan.commands
                .push(json!({"type": "SetClipProp", "clip": clip, "prop": "scale",
                "value": ((scale * 10_000.0).round() / 10_000.0) as f32}));
        }
        WatermarkKind::Text => {
            // Le core ne mesure pas le texte : largeur estimée (0,55 em par caractère).
            let size = (width / 3.0).round().max(12.0);
            let chars = mark.text.chars().count().max(1) as f64;
            let position = corner_center(mark.corner, w, h, chars * 0.55 * size, size * 1.2);
            plan.commands
                .push(json!({"type": "AddTextClip", "id": clip, "track": track,
                "at": 0, "duration": end.0, "text": mark.text.trim(),
                "style": {"font_family": kit.font, "font_weight": 700, "font_size": size,
                    "fill": solid(&kit.colors.text)},
                "position": position}));
        }
    }
    plan.commands.push(
        json!({"type": "SetClipProp", "clip": clip, "prop": "opacity",
        "value": mark.opacity}),
    );
    plan.done
        .push(format!("watermark in the {} corner", mark.corner.name()));
    Ok(())
}

fn end_card(
    sequence: &Sequence,
    kit: &BrandKit,
    id_prefix: &str,
    plan: &mut BrandPlan,
) -> Result<(), String> {
    let card = &kit.end_card;
    let end = content_end(sequence);
    if end == Flicks::ZERO {
        return Err("the sequence is empty: no end to put a card after".into());
    }
    remove_tracks(sequence, END_CARD_TRACK, &mut plan.commands)?;
    remove_tracks(sequence, END_CARD_BACKDROP_TRACK, &mut plan.commands)?;
    let (w, h) = (sequence.width as f64, sequence.height as f64);
    let duration = Flicks::from_time_base(card.duration_ms as i64, Rational { num: 1, den: 1000 });
    let (back, text) = (
        format!("{id_prefix}-brand-endbg"),
        format!("{id_prefix}-brand-end"),
    );
    // Le fond d'abord en haut, puis le texte au-dessus de lui.
    plan.commands.push(
        json!({"type": "AddTrack", "id": back, "kind": "video", "index": 0,
        "name": END_CARD_BACKDROP_TRACK}),
    );
    plan.commands.push(
        json!({"type": "AddTrack", "id": text, "kind": "video", "index": 0,
        "name": END_CARD_TRACK}),
    );
    let shape = ShapeSource {
        geometry: ShapeGeometry::Rectangle {
            size: Animatable::Static(Vec2 {
                x: w as f32,
                y: h as f32,
            }),
            corner_radius: Animatable::Static(0.0),
        },
        fill: Some(ShapePaint::Solid {
            color: kit.colors.primary.clone(),
        }),
        stroke: None,
        trim: Default::default(),
    };
    plan.commands.push(
        json!({"type": "AddShape", "id": format!("{back}-clip"), "track": back,
        "at": end.0, "duration": duration.0, "shape": shape}),
    );
    plan.commands
        .push(json!({"type": "AddTextClip", "id": format!("{text}-clip"),
        "track": text, "at": end.0, "duration": duration.0, "text": card.text.trim(),
        "style": {"font_family": kit.font, "font_weight": 800,
            "font_size": (h.min(w * 1.2) * 0.06).round(), "fill": solid(&kit.colors.text),
            "max_width": (w * 0.8).round(), "align": "center"}}));
    plan.done.push(format!(
        "end card of {} ms after the last clip",
        card.duration_ms
    ));
    Ok(())
}

/// Police et couleur du kit sur les titres ; look, police, couleurs et mot actif sur chaque
/// piste de sous-titres.
fn text(sequence: &Sequence, kit: &BrandKit, plan: &mut BrandPlan) -> Result<(), String> {
    let mut titles = Vec::new();
    let mut tracks = 0;
    for track in sequence
        .tracks
        .iter()
        .filter(|t| t.kind == TrackKind::Video && !t.locked)
    {
        if track.role == TrackRole::Captions {
            let first = track.clips.iter().find_map(|c| match &c.source {
                ClipSource::Text(t) => t.caption.as_ref(),
                _ => None,
            });
            let Some(first) = first else { continue };
            let look = kit
                .captions_look
                .as_deref()
                .and_then(|name| caption_looks::look(name, sequence));
            let mut style = look.as_ref().map(|l| l.style.clone()).unwrap_or_default();
            style.font_family = Some(kit.font.clone());
            style.fill = Some(editor_core::graphics::Paint::Solid {
                color: kit.colors.text.clone(),
            });
            let mut highlight = match &look {
                Some(look) => look.highlight.clone(),
                None => first.highlight.clone(),
            };
            if let Some(h) = highlight.as_mut()
                && h.mode != HighlightMode::Dim
            {
                h.color = kit.colors.accent.clone();
            }
            let mut command = json!({"type": "SetCaptionStyle", "track": track.id.0,
                "style": style, "highlight": highlight});
            if let Some(look) = &look {
                command["position"] = json!(look.position);
            }
            plan.trusted.push(command);
            tracks += 1;
        } else if !brand_track(track) {
            titles.extend(track.clips.iter().filter_map(|c| match &c.source {
                ClipSource::Text(t) if t.caption.is_none() => Some(c.id.0.clone()),
                _ => None,
            }));
        }
    }
    if !titles.is_empty() {
        plan.commands
            .push(json!({"type": "SetTextStyle", "clips": titles,
            "style": {"font_family": kit.font, "fill": solid(&kit.colors.text)}}));
    }
    if titles.is_empty() && tracks == 0 {
        return Err("no title nor caption to restyle".into());
    }
    plan.done.push(format!(
        "{} title(s) and {tracks} caption track(s) restyled",
        titles.len()
    ));
    Ok(())
}

/// Les commandes de la partie `part` (`apply`, `watermark`, `end_card`, `text`) du kit sur la
/// séquence active. `apply` pose ce que le kit active (filigrane, carte de fin) et restyle les
/// textes s'il y en a.
pub fn build(
    project: &Project,
    kit: &BrandKit,
    part: &str,
    id_prefix: &str,
) -> Result<BrandPlan, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let mut plan = BrandPlan::default();
    match part {
        "watermark" => watermark(project, sequence, kit, id_prefix, &mut plan)?,
        "end_card" => end_card(sequence, kit, id_prefix, &mut plan)?,
        "text" => text(sequence, kit, &mut plan)?,
        "apply" => {
            if kit.watermark.enabled {
                watermark(project, sequence, kit, id_prefix, &mut plan)?;
            }
            if kit.end_card.enabled {
                end_card(sequence, kit, id_prefix, &mut plan)?;
            }
            // Rien à restyler n'empêche pas le reste.
            let _ = text(sequence, kit, &mut plan);
            if plan.trusted.is_empty() && plan.commands.is_empty() {
                return Err(
                    "the brand kit has nothing to apply here (no watermark, no end \
                    card, no title nor caption)"
                        .into(),
                );
            }
        }
        other => {
            return Err(format!(
                "unknown preset `brand.{other}`; brand presets: {}",
                NAMES.join(", ")
            ));
        }
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_watermark_in_a_vertical_video_stays_out_of_the_buttons_column() {
        // 1080 × 1920, boîte de 130 × 65 en haut à droite : 15 % de marge à droite.
        let p = corner_center(Corner::TopRight, 1080.0, 1920.0, 130.0, 65.0);
        assert_eq!(p.x, (540.0 - 162.0 - 65.0) as f32);
        assert_eq!(p.y, (-960.0 + 153.6 + 32.5_f64).round() as f32);
        // En bas : au-dessus du quart du bas (légende de l'appli).
        let p = corner_center(Corner::BottomLeft, 1080.0, 1920.0, 130.0, 65.0);
        assert_eq!(p.y, (960.0 - 480.0 - 32.5_f64).round() as f32);
    }
}
