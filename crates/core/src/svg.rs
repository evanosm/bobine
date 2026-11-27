//! Images vectorielles SVG (0.6-0, lot D pour l'import et le rendu).
//!
//! Un SVG est un MÉDIA comme une image : `MediaInfo.kind = image` (pas de durée propre, tout ce
//! qui vaut pour une image fixe vaut pour lui), sa taille = celle de son cadre (`viewBox`). Ce
//! qui le distingue : `MediaAsset.vector` (rempli par l'app après lecture du fichier, commande
//! `SetMediaVector`, interdite à Bob et au MCP comme `SetMediaInfo`). Le rendu le
//! re-rastérise à l'échelle d'affichage (plus de 2048 px fixes), plafonnée à `MAX_RASTER_SIDE`.
//!
//! Sécurité (docs/milestones/0.6.md §3) : un SVG reçu est hostile. Lecture par
//! `persist::read_limited` (`MAX_SVG_BYTES`), aucune ressource externe (`resvg` sans URL ni
//! fichier voisin), et pour l'import en calques un nombre de nœuds et une profondeur de groupes
//! bornés (`MAX_NODES`, `MAX_GROUP_DEPTH`). L'import en calques sort des clips forme (tracés,
//! `shapes.rs`) parentés à un nul : aucun type de plus ici.

use crate::error::CommandError;
use crate::ids::{ClipId, MediaId};
use crate::model::{Clip, MediaKind, Project};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Plus grand côté d'une rastérisation (limite des textures wgpu, comme les images).
pub const MAX_RASTER_SIDE: u32 = 8192;
/// Taille maximale d'un fichier SVG lu (octets). Un `.svgz` est borné une fois décompressé.
pub const MAX_SVG_BYTES: u64 = 16 * 1024 * 1024;
/// Nœuds d'un SVG importé en calques, au plus.
pub const MAX_NODES: u32 = 10_000;
/// Profondeur de groupes (`<g>` imbriqués), au plus.
pub const MAX_GROUP_DEPTH: u32 = 32;
/// Calques (groupes de premier niveau) d'un import en calques, au plus.
pub const MAX_LAYERS: u32 = 256;

/// What the app read in a vector (SVG) media (0.6). Set by the app, never by the assistant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Type)]
pub struct VectorInfo {
    /// Number of elements in the file.
    pub nodes: u32,
    /// Deepest group nesting.
    pub group_depth: u32,
    /// Top-level groups: one clip each when imported as layers.
    pub layers: u32,
}

/// Problème d'un descriptif reçu.
pub fn vector_problem(info: &VectorInfo) -> Option<String> {
    if info.nodes > MAX_NODES || info.group_depth > MAX_GROUP_DEPTH || info.layers > MAX_LAYERS {
        return Some(format!(
            "an SVG has at most {MAX_NODES} nodes, {MAX_GROUP_DEPTH} levels of groups and \
             {MAX_LAYERS} layers"
        ));
    }
    None
}

/// Mark a media as a vector image (SVG), once the app has read it (0.6). App only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetMediaVector {
    pub media: MediaId,
    pub vector: VectorInfo,
}

pub(crate) fn set_media_vector(
    project: &mut Project,
    c: &SetMediaVector,
) -> Result<(), CommandError> {
    if let Some(problem) = vector_problem(&c.vector) {
        return Err(CommandError::out_of_range("vector", problem));
    }
    let index = project
        .media
        .iter()
        .position(|m| m.id == c.media)
        .ok_or_else(|| CommandError::MediaNotFound {
            media: c.media.clone(),
        })?;
    let mut asset = project.media[index].clone();
    asset.vector = Some(c.vector);
    project.media.set(index, asset);
    Ok(())
}

/// Un média vectoriel est une image fixe (une fois sondé).
pub(crate) fn media_problem(asset: &crate::model::MediaAsset) -> Option<String> {
    let vector = asset.vector.as_ref()?;
    if asset
        .info
        .as_ref()
        .is_some_and(|i| i.kind != MediaKind::Image)
    {
        return Some(format!("media {}: a vector media is an image", asset.id));
    }
    vector_problem(vector).map(|p| format!("media {}: {p}", asset.id))
}

/// Show only one top-level layer of an SVG clip (0.6, "Décomposer en calques"): `layer` is the
/// index of the layer (0 = the bottom one), `null` = the whole picture. App only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, Type)]
pub struct SetSvgLayer {
    pub clip: ClipId,
    pub layer: Option<u32>,
}

pub(crate) fn set_svg_layer(project: &mut Project, c: &SetSvgLayer) -> Result<(), CommandError> {
    let seq = crate::apply::active_mut(project)?;
    let target = crate::apply::clip(seq, &c.clip)?;
    let media = target.media().cloned();
    let layers = media
        .as_ref()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.vector)
        .map(|v| v.layers);
    let Some(layers) = layers else {
        return Err(CommandError::WrongClipKind {
            clip: c.clip.clone(),
            expected: "a clip of an SVG media".into(),
        });
    };
    if let Some(problem) = c.layer.and_then(|l| layer_problem(l, layers)) {
        return Err(CommandError::out_of_range("layer", problem));
    }
    let seq = crate::apply::active_mut(project)?;
    crate::apply::update_clip(seq, &c.clip, |clip| clip.props.svg_layer = c.layer)
}

fn layer_problem(layer: u32, layers: u32) -> Option<String> {
    (layer >= layers).then(|| format!("this SVG has {layers} layers (index from 0)"))
}

/// Problème du calque SVG d'un clip reçu (projet, collage) : seulement sur un média vectoriel,
/// et dans ses calques.
pub(crate) fn clip_layer_problem(project: &Project, clip: &Clip) -> Option<String> {
    let layer = clip.props.svg_layer?;
    let layers = clip
        .media()
        .and_then(|m| project.asset(m))
        .and_then(|a| a.vector)
        .map(|v| v.layers);
    match layers {
        None => Some(format!(
            "clip {}: an SVG layer on a clip that is not an SVG",
            clip.id
        )),
        Some(layers) => layer_problem(layer, layers).map(|p| format!("clip {}: {p}", clip.id)),
    }
}
