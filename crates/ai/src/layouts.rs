//! Mises en page en un geste (2026-11-30, manques de l'étude TikTok) : `apply_preset` avec
//! `layout.stack2`, `layout.stack3`, `layout.side2` ou `layout.facecam`. Chaque clip (dans
//! l'ordre donné : de haut en bas, ou de gauche à droite) REMPLIT sa case bord à bord : échelle
//! qui couvre la case, recadrage de ce qui déborde, position au centre de la case. Une ligne de
//! séparation (forme rectangle) se pose au besoin sur chaque joint.
//!
//! Propre à Bob (pas de miroir dans l'interface) : rien à garder en phase avec le TS.
//!
//! Repères : un média à l'échelle 1 est ajusté DANS le cadre (`render::layout::fit_inside`),
//! la position est en pixels de séquence depuis le centre, le recadrage en fractions de
//! l'image qui ne déplacent pas le calque (`crop.rs`).

use editor_core::Flicks;
use editor_core::model::{Animatable, Clip, Project, Sequence, Vec2};
use editor_core::shapes::{ShapeGeometry, ShapePaint, ShapeSource};
use serde_json::{Value, json};

/// Les mises en page, pour la description de l'outil.
pub const NAMES: [&str; 4] = ["stack2", "stack3", "side2", "facecam"];

/// Une case : centre (depuis le centre de l'image) et taille, en pixels de séquence.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Les cases de la mise en page `name` sur une séquence `width` × `height`. `split` : part de la
/// première case (haut ou gauche) pour les mises en page à deux cases.
fn cells(name: &str, width: f64, height: f64, split: Option<f64>) -> Result<Vec<Cell>, String> {
    let rows = |shares: &[f64]| {
        let mut top = -height / 2.0;
        shares
            .iter()
            .map(|share| {
                let h = height * share;
                let cell = Cell {
                    x: 0.0,
                    y: top + h / 2.0,
                    w: width,
                    h,
                };
                top += h;
                cell
            })
            .collect::<Vec<_>>()
    };
    let first = |default: f64| split.unwrap_or(default).clamp(0.2, 0.8);
    Ok(match name {
        "stack2" => rows(&[first(0.5), 1.0 - first(0.5)]),
        // Facecam pleine largeur en haut, jeu en bas : 40 à 50 % de la hauteur pour la facecam.
        "facecam" => rows(&[first(0.45), 1.0 - first(0.45)]),
        "stack3" => rows(&[1.0 / 3.0; 3]),
        "side2" => {
            let left = width * first(0.5);
            vec![
                Cell {
                    x: -width / 2.0 + left / 2.0,
                    y: 0.0,
                    w: left,
                    h: height,
                },
                Cell {
                    x: left / 2.0,
                    y: 0.0,
                    w: width - left,
                    h: height,
                },
            ]
        }
        other => {
            return Err(format!(
                "unknown layout `layout.{other}`; layouts: {}",
                NAMES.join(", ")
            ));
        }
    })
}

/// Partie de la source à montrer : `[x, y, w, h]` en fractions de l'image (défaut : tout).
fn region(value: Option<&Value>) -> Result<[f64; 4], String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Ok([0.0, 0.0, 1.0, 1.0]);
    };
    let v: Vec<f64> = list.iter().filter_map(Value::as_f64).collect();
    match v[..] {
        [x, y, w, h]
            if x >= 0.0 && y >= 0.0 && w > 0.01 && h > 0.01 && x + w <= 1.0 && y + h <= 1.0 =>
        {
            Ok([x, y, w, h])
        }
        _ => Err("a region is [x, y, w, h] in fractions of the source image (0 to 1)".into()),
    }
}

/// Les commandes qui font remplir `cell` à `clip` : position, échelle, recadrage.
fn fill_cell(
    project: &Project,
    sequence: &Sequence,
    clip: &Clip,
    cell: Cell,
    part: [f64; 4],
) -> Result<Vec<Value>, String> {
    let id = &clip.id.0;
    let info = clip
        .media()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.info.as_ref())
        .filter(|i| i.width > 0 && i.height > 0)
        .ok_or_else(|| format!("clip `{id}` shows no picture: a layout needs video or images"))?;
    let (sw, sh) = (sequence.width as f64, sequence.height as f64);
    // Taille du média à l'échelle 1 : ajusté dans le cadre.
    let fit = (sw / info.width as f64).min(sh / info.height as f64);
    let (fw, fh) = (info.width as f64 * fit, info.height as f64 * fit);
    let [rx, ry, rw, rh] = part;
    // La partie choisie couvre la case.
    let scale = (cell.w / (fw * rw)).max(cell.h / (fh * rh));
    // Ce qu'on voit de l'image, en fractions, centré sur le centre de la partie choisie.
    let (seen_w, seen_h) = (cell.w / (fw * scale), cell.h / (fh * scale));
    let (cx, cy) = (rx + rw / 2.0, ry + rh / 2.0);
    let left = (cx - seen_w / 2.0).max(0.0);
    let top = (cy - seen_h / 2.0).max(0.0);
    let right = (1.0 - cx - seen_w / 2.0).max(0.0);
    let bottom = (1.0 - cy - seen_h / 2.0).max(0.0);
    // Le centre de la partie vue tombe sur le centre de la case.
    let position = Vec2 {
        x: (cell.x - (cx - 0.5) * fw * scale).round() as f32,
        y: (cell.y - (cy - 0.5) * fh * scale).round() as f32,
    };
    let round = |v: f64| ((v * 10_000.0).round() / 10_000.0) as f32;
    Ok(vec![
        json!({"type": "SetClipProp", "clip": id, "prop": "position", "value": position}),
        json!({"type": "SetClipProp", "clip": id, "prop": "scale", "value": round(scale)}),
        json!({"type": "SetClipProp", "clip": id, "prop": "scale_xy", "value": {"x": 1, "y": 1}}),
        json!({"type": "SetCrop", "clips": [id], "crop": {"left": round(left), "top": round(top),
            "right": round(right), "bottom": round(bottom), "radius": 0}}),
    ])
}

/// `apply_preset` `layout.<name>` : `clips` dans l'ordre des cases ; `layout` = `{split, line,
/// regions}` (part de la première case, couleur de la ligne de séparation, partie de chaque
/// source) ; `gap` = épaisseur de la ligne en pixels (0 ou absent : bord à bord, sans ligne).
pub fn build(
    project: &Project,
    sequence: &Sequence,
    name: &str,
    clips: &[&Clip],
    options: &Value,
    gap: Option<f64>,
    id_prefix: &str,
) -> Result<Vec<Value>, String> {
    let (sw, sh) = (sequence.width as f64, sequence.height as f64);
    let split = options.get("split").and_then(Value::as_f64);
    let cells = cells(name, sw, sh, split)?;
    if clips.len() != cells.len() {
        return Err(format!(
            "`layout.{name}` needs {} clips (one per cell, in order), got {}",
            cells.len(),
            clips.len()
        ));
    }
    let regions = options.get("regions").and_then(Value::as_array);
    let mut commands = Vec::new();
    for (n, (clip, cell)) in clips.iter().zip(&cells).enumerate() {
        let part = region(regions.and_then(|r| r.get(n)))?;
        commands.extend(fill_cell(project, sequence, clip, *cell, part)?);
    }
    let thickness = gap.unwrap_or(0.0).clamp(0.0, sh / 10.0).round();
    if thickness > 0.0 {
        let color = options
            .get("line")
            .and_then(Value::as_str)
            .unwrap_or("#FFFFFF");
        if editor_core::graphics::parse_color(color).is_none() {
            return Err("`layout.line` must be #RRGGBB or #RRGGBBAA".into());
        }
        let start = clips.iter().map(|c| c.timeline_start).min();
        let end = clips.iter().map(|c| c.end()).max();
        let (Some(start), Some(end)) = (start, end) else {
            return Ok(commands);
        };
        let track = format!("{id_prefix}-layout");
        // Tout en haut : la ligne passe devant les clips.
        commands.push(json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0}));
        for (n, pair) in cells.windows(2).enumerate() {
            let (a, b) = (pair[0], pair[1]);
            // Joint horizontal (cases empilées) ou vertical (côte à côte).
            let (position, size) = if a.x == b.x {
                (
                    Vec2 {
                        x: 0.0,
                        y: ((a.y + a.h / 2.0).round()) as f32,
                    },
                    Vec2 {
                        x: sw as f32,
                        y: thickness as f32,
                    },
                )
            } else {
                (
                    Vec2 {
                        x: ((a.x + a.w / 2.0).round()) as f32,
                        y: 0.0,
                    },
                    Vec2 {
                        x: thickness as f32,
                        y: sh as f32,
                    },
                )
            };
            let shape = ShapeSource {
                geometry: ShapeGeometry::Rectangle {
                    size: Animatable::Static(size),
                    corner_radius: Animatable::Static(0.0),
                },
                fill: Some(ShapePaint::Solid {
                    color: color.into(),
                }),
                stroke: None,
                trim: Default::default(),
            };
            commands.push(
                json!({"type": "AddShape", "id": format!("{id_prefix}-line{n}"),
                "track": track, "at": start.0, "duration": Flicks(end.0 - start.0).0,
                "shape": shape, "position": position}),
            );
        }
    }
    Ok(commands)
}

/// La facecam d'une capture de stream : un PETIT visage qui reste au même endroit sur une bonne
/// part des images analysées. Rend sa zone `[x, y, w, h]` en fractions de la source (le visage
/// et ses épaules : 6 largeurs de visage sur 3,4 hauteurs), bornée à l'image. `None` : pas de
/// visage fixe assez présent.
pub fn facecam_region(faces: &crate::faces::Faces) -> Option<[f64; 4]> {
    // Petits visages seulement : un personnage du jeu en gros plan n'est pas la caméra.
    let small: Vec<&crate::faces::Face> = faces
        .frames
        .iter()
        .flat_map(|f| f.iter())
        .filter(|f| f.w < 0.2)
        .collect();
    if small.is_empty() || faces.frames.is_empty() {
        return None;
    }
    let median = |mut v: Vec<f32>| -> f64 {
        v.sort_by(f32::total_cmp);
        f64::from(v[v.len() / 2])
    };
    let (cx, cy) = (
        median(small.iter().map(|f| f.x).collect()),
        median(small.iter().map(|f| f.y).collect()),
    );
    let steady: Vec<&&crate::faces::Face> = small
        .iter()
        .filter(|f| (f64::from(f.x) - cx).abs() < 0.05 && (f64::from(f.y) - cy).abs() < 0.05)
        .collect();
    // Présent sur au moins 40 % des images : c'est la caméra, pas un passage.
    if (steady.len() as f64) < 0.4 * faces.frames.len() as f64 {
        return None;
    }
    let fw = median(steady.iter().map(|f| f.w).collect());
    let fh = median(steady.iter().map(|f| f.h).collect());
    // Une facecam de stream fait environ 6 largeurs et 3,4 hauteurs de visage (mesuré sur une VOD :
    // visage de 0,03 de large dans une caméra de 0,24).
    let (w, h) = ((fw * 6.0).min(1.0), (fh * 3.4).min(1.0));
    let x = (cx - w / 2.0).clamp(0.0, 1.0 - w);
    let y = (cy + fh * 0.15 - h / 2.0).clamp(0.0, 1.0 - h);
    let round = |v: f64| (v * 1000.0).round() / 1000.0;
    Some([round(x), round(y), round(w), round(h)])
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stream_camera_is_the_small_face_that_stays_in_place() {
        use crate::faces::{Face, Faces};
        let face = |x: f32, y: f32, w: f32| Face {
            x,
            y,
            w,
            h: w * 1.7,
            eyes: y - 0.01,
            mouth: [0.0; 4],
            score: 0.9,
            talk: 0.0,
        };
        // La caméra en bas à gauche sur 8 images sur 10, un grand visage du jeu de temps en temps.
        let mut frames: Vec<Vec<Face>> = (0..8).map(|_| vec![face(0.1, 0.77, 0.05)]).collect();
        frames.push(vec![face(0.5, 0.4, 0.3)]);
        frames.push(vec![]);
        let faces = Faces {
            version: crate::faces::VERSION,
            rate: 5.0,
            start: 0,
            frames,
        };
        let [x, y, w, h] = facecam_region(&faces).unwrap();
        assert!(x <= 0.1 && x + w >= 0.1, "{x} {w}");
        assert!(y <= 0.77 && y + h >= 0.77 && y + h <= 1.0, "{y} {h}");
        assert!(w <= 0.31, "{w}");
        // Aucun visage fixe : pas de caméra.
        let moving = Faces {
            version: crate::faces::VERSION,
            rate: 5.0,
            start: 0,
            frames: (0..10)
                .map(|i| vec![face(0.05 * i as f32 + 0.1, 0.5, 0.05)])
                .collect(),
        };
        assert!(facecam_region(&moving).is_none());
    }
    #[test]
    fn a_facecam_layout_gives_the_top_cell_to_the_first_clip() {
        let two = cells("facecam", 1080.0, 1920.0, None).unwrap();
        // 45 % en haut (864 px), le reste en bas, bord à bord.
        assert_eq!(two[0].h, 864.0);
        assert_eq!(two[0].y, -960.0 + 432.0);
        assert_eq!(two[1].y + two[1].h / 2.0, 960.0);
        let three = cells("stack3", 1080.0, 1920.0, None).unwrap();
        assert_eq!(three.len(), 3);
        assert!(cells("grid9", 1080.0, 1920.0, None).is_err());
    }
}
