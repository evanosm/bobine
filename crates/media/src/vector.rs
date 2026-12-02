//! Images vectorielles SVG (0.6-D) : lecture sûre, rendu par resvg à la taille demandée,
//! décomposition en calques (formes de Bobine quand c'est possible).
//!
//! Un SVG reçu est HOSTILE (docs/milestones/0.6.md §3) :
//! - lu par `persist::read_limited` (`svg::MAX_SVG_BYTES`), un `.svgz` décompressé ici sans
//!   jamais dépasser la même limite (la décompression d'usvg n'a pas de plafond : feature coupée) ;
//! - aucune ressource externe : ni URL, ni fichier voisin, ni police désignée par le SVG. Seules
//!   les images `data:` PNG et JPEG incrustées sont dessinées, après lecture de leur taille dans
//!   l'en-tête (au plus 8 192 px de côté). Polices : celles du système (fontdb), chargées une fois
//!   et seulement si le SVG a du texte ; usvg ne lit jamais une police depuis un chemin du SVG ;
//! - avant usvg, l'arbre XML est compté : éléments (`svg::MAX_NODES`), groupes imbriqués
//!   (`svg::MAX_GROUP_DEPTH`), profondeur d'éléments, et nœuds une fois les `<use>` et les
//!   marqueurs dépliés (`MAX_EXPANDED_NODES`, contre la « bombe » de `<use>` imbriqués) ;
//! - rastérisation plafonnée à `svg::MAX_RASTER_SIDE` (8 192 px, limite des textures wgpu).

use crate::MediaError;
use crate::still::RgbaImage;
use editor_core::model::{Animatable, Vec2};
use editor_core::path::{BezierPath, BezierPoint, MAX_PATH_POINTS};
use editor_core::shapes::{
    GradientStop, LineCap, LineJoin, MAX_GRADIENT_STOPS, MAX_STROKE_WIDTH, ShapeGeometry,
    ShapePaint, ShapeSource, ShapeStroke, TrimPath, shape_problem,
};
use editor_core::svg::{
    MAX_GROUP_DEPTH, MAX_LAYERS, MAX_NODES, MAX_RASTER_SIDE, MAX_SVG_BYTES, VectorInfo,
};
use resvg::tiny_skia::{self, Transform};
use resvg::usvg::{self, Node, roxmltree};
use serde::Serialize;
use specta::Type;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, OnceLock};

/// Nœuds d'un SVG une fois ses `<use>` et ses marqueurs dépliés, au plus.
pub const MAX_EXPANDED_NODES: u64 = 100_000;
/// Profondeur d'éléments imbriqués (tous éléments confondus), au plus.
const MAX_ELEMENT_DEPTH: u32 = 128;
/// Chaîne de `<use>` qui renvoient à d'autres `<use>`, au plus.
const MAX_USE_CHAIN: u32 = 32;
/// Nœuds XML lus (éléments, textes, commentaires) : barrière du lecteur XML, avant tout comptage.
const XML_NODES_LIMIT: u32 = MAX_NODES * 8;
/// Plus grand côté d'une image `data:` incrustée.
const MAX_EMBEDDED_SIDE: u32 = 8192;
/// Enveloppes sans effet traversées pour trouver les calques (cadre du viewBox, groupe unique
/// d'un export Illustrator ou Figma).
const MAX_UNWRAP: usize = 4;
/// Plus grand côté d'un SVG rendu pour une vignette ou une image fixe (`decode_still_rgba`).
const STILL_SIDE: u32 = 2048;

const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

/// Pourquoi un SVG est refusé : un code stable, traduit par l'UI (`errors.media.svg.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SvgRefusal {
    /// Fichier (ou `.svgz` décompressé) de plus de 16 Mo.
    TooBig,
    /// Trop d'éléments, ou trop une fois les `<use>` dépliés.
    TooComplex,
    /// Groupes ou éléments trop imbriqués.
    TooDeep,
    /// Pas un SVG lisible (XML invalide, pas de balise `<svg>`, taille nulle).
    Unreadable,
}

impl std::fmt::Display for SvgRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let text = match self {
            SvgRefusal::TooBig => "larger than 16 MB",
            SvgRefusal::TooComplex => "too many elements",
            SvgRefusal::TooDeep => "groups nested too deeply",
            SvgRefusal::Unreadable => "not a readable SVG",
        };
        f.write_str(text)
    }
}

/// `.svg` ou `.svgz` (extension, en minuscules ou non).
pub fn is_svg(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(extension.as_str(), "svg" | "svgz")
}

/// Un SVG lu et vérifié, prêt à dessiner.
pub struct Svg {
    tree: usvg::Tree,
    pub info: VectorInfo,
}

/// Image dessinée : RGBA 8 bits, alpha PRÉMULTIPLIÉ, lignes compactes.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgRaster {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Lit et vérifie un fichier SVG local.
pub fn read_svg(path: &Path) -> Result<Svg, MediaError> {
    crate::check_local_file(path)?;
    let refuse = |reason| MediaError::SvgRefused {
        path: path.to_owned(),
        reason,
    };
    let size = std::fs::metadata(path)
        .map_err(|e| MediaError::Open {
            path: path.to_owned(),
            message: e.to_string(),
        })?
        .len();
    if size > MAX_SVG_BYTES {
        return Err(refuse(SvgRefusal::TooBig));
    }
    let data = editor_core::persist::read_limited(path, MAX_SVG_BYTES, &[]).map_err(|e| {
        MediaError::Open {
            path: path.to_owned(),
            message: e.to_string(),
        }
    })?;
    parse_svg(&data).map_err(refuse)
}

/// Lit un SVG (ou un `.svgz`) déjà en mémoire. Aucune ressource externe n'est lue.
pub fn parse_svg(data: &[u8]) -> Result<Svg, SvgRefusal> {
    let unzipped;
    let data = if data.starts_with(&GZIP_MAGIC) {
        unzipped = gunzip_limited(data)?;
        &unzipped[..]
    } else {
        data
    };
    let text = std::str::from_utf8(data).map_err(|_| SvgRefusal::Unreadable)?;
    let xml = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions {
            // Comme usvg : un DTD interne est permis (roxmltree se garde des entités en boucle).
            allow_dtd: true,
            nodes_limit: XML_NODES_LIMIT,
            ..Default::default()
        },
    )
    .map_err(|e| match e {
        roxmltree::Error::NodesLimitReached | roxmltree::Error::EntityReferenceLoop(_) => {
            SvgRefusal::TooComplex
        }
        _ => SvgRefusal::Unreadable,
    })?;
    let counts = count_xml(&xml)?;
    let options = usvg::Options {
        resources_dir: None,
        fontdb: if counts.has_text {
            system_fonts()
        } else {
            Arc::new(usvg::fontdb::Database::new())
        },
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(embedded_image),
            // Chemin ou URL : jamais lu.
            resolve_string: Box::new(|_, _| None),
        },
        max_depth: MAX_ELEMENT_DEPTH,
        font_family: if counts.has_text {
            default_family()
        } else {
            usvg::Options::default().font_family
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_xmltree(&xml, &options).map_err(|_| SvgRefusal::Unreadable)?;
    let layers = layer_nodes(&tree).len() as u32;
    let info = VectorInfo {
        nodes: counts.elements,
        group_depth: counts.group_depth,
        // Trop de calques : l'image reste utilisable, sans décomposition.
        layers: if layers > MAX_LAYERS { 0 } else { layers },
    };
    Ok(Svg { tree, info })
}

/// Décompresse un `.svgz` sans jamais dépasser `MAX_SVG_BYTES` (quelques Ko compressés peuvent
/// donner des Go : « bombe de décompression »).
fn gunzip_limited(data: &[u8]) -> Result<Vec<u8>, SvgRefusal> {
    use std::io::Read;
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(data)
        .take(MAX_SVG_BYTES + 1)
        .read_to_end(&mut out)
        .map_err(|_| SvgRefusal::Unreadable)?;
    if out.len() as u64 > MAX_SVG_BYTES {
        return Err(SvgRefusal::TooBig);
    }
    Ok(out)
}

/// Polices du système, lues une fois (quelques dizaines de ms) puis partagées. Les familles
/// génériques (`serif`, `sans-serif`, `monospace`) et la police par défaut d'un texte sans
/// `font-family` pointent vers une police PRÉSENTE : la police par défaut d'usvg est « Times New
/// Roman », absente de la plupart des Linux, et le texte disparaissait (CI 0.6.0 et 0.6.1).
fn system_fonts() -> Arc<usvg::fontdb::Database> {
    // `OnceLock` : initialisé au premier appel, sûr entre threads.
    static FONTS: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    FONTS
        .get_or_init(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            if let Some(f) = first_present(&db, SERIF) {
                db.set_serif_family(f);
            }
            if let Some(f) = first_present(&db, SANS) {
                db.set_sans_serif_family(f);
            }
            if let Some(f) = first_present(&db, MONO) {
                db.set_monospace_family(f);
            }
            Arc::new(db)
        })
        .clone()
}

const SERIF: &[&str] = &[
    "Times New Roman",
    "Times",
    "DejaVu Serif",
    "Liberation Serif",
    "Noto Serif",
];
const SANS: &[&str] = &[
    "Helvetica",
    "Arial",
    "DejaVu Sans",
    "Liberation Sans",
    "Noto Sans",
];
const MONO: &[&str] = &[
    "Menlo",
    "Consolas",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "Noto Sans Mono",
];

/// Première famille de `wanted` présente dans `db`.
fn first_present(db: &usvg::fontdb::Database, wanted: &[&str]) -> Option<String> {
    wanted
        .iter()
        .find(|name| {
            db.faces()
                .any(|face| face.families.iter().any(|(family, _)| family == *name))
        })
        .map(|name| (*name).to_string())
}

/// Police d'un texte sans `font-family` : la police serif retenue, sinon la première police
/// sans empattement présente, sinon la première police du système (jamais une famille absente).
fn default_family() -> String {
    let db = system_fonts();
    first_present(&db, SERIF)
        .or_else(|| first_present(&db, SANS))
        .or_else(|| {
            // Aucune police connue : la première du système plutôt qu'un texte invisible.
            db.faces()
                .find_map(|face| face.families.first().map(|(name, _)| name.clone()))
        })
        .unwrap_or_else(|| "serif".into())
}

/// Image `data:` incrustée : PNG ou JPEG dont l'en-tête annonce au plus 8 192 px de côté. Le
/// reste (GIF, WebP, SVG imbriqué) n'est pas dessiné.
fn embedded_image(
    _mime: &str,
    data: Arc<Vec<u8>>,
    _options: &usvg::Options,
) -> Option<usvg::ImageKind> {
    let fits =
        |(w, h): (u32, u32)| w > 0 && h > 0 && w <= MAX_EMBEDDED_SIDE && h <= MAX_EMBEDDED_SIDE;
    if let Some(size) = png_size(&data) {
        return fits(size).then(|| usvg::ImageKind::PNG(data));
    }
    if let Some(size) = jpeg_size(&data) {
        return fits(size).then(|| usvg::ImageKind::JPEG(data));
    }
    None
}

/// Taille annoncée par l'en-tête IHDR d'un PNG.
fn png_size(data: &[u8]) -> Option<(u32, u32)> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if data.len() < 24 || data[..8] != SIGNATURE || &data[12..16] != b"IHDR" {
        return None;
    }
    let read = |at: usize| u32::from_be_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
    Some((read(16), read(20)))
}

/// Taille annoncée par le premier segment SOF d'un JPEG.
fn jpeg_size(data: &[u8]) -> Option<(u32, u32)> {
    if data.len() < 4 || data[0] != 0xff || data[1] != 0xd8 {
        return None;
    }
    let mut at = 2;
    while at + 9 < data.len() {
        if data[at] != 0xff {
            return None;
        }
        let marker = data[at + 1];
        let length = usize::from(u16::from_be_bytes([data[at + 2], data[at + 3]]));
        // SOF0 à SOF15, sauf DHT (C4), JPG (C8) et DAC (CC).
        if (0xc0..=0xcf).contains(&marker) && ![0xc4, 0xc8, 0xcc].contains(&marker) {
            let height = u16::from_be_bytes([data[at + 5], data[at + 6]]);
            let width = u16::from_be_bytes([data[at + 7], data[at + 8]]);
            return Some((u32::from(width), u32::from(height)));
        }
        if length < 2 {
            return None;
        }
        at += 2 + length;
    }
    None
}

// ---------------------------------------------------------------------------------------
// Comptage de l'arbre XML (avant usvg)
// ---------------------------------------------------------------------------------------

struct XmlCounts {
    elements: u32,
    group_depth: u32,
    has_text: bool,
}

/// Éléments qui regroupent d'autres éléments dessinés.
fn is_group(tag: &str) -> bool {
    matches!(tag, "g" | "svg" | "symbol" | "a" | "switch")
}

fn count_xml(xml: &roxmltree::Document) -> Result<XmlCounts, SvgRefusal> {
    let mut counts = XmlCounts {
        elements: 0,
        group_depth: 0,
        has_text: false,
    };
    // Parcours sans récursion : (nœud, profondeur d'éléments, profondeur de groupes).
    let mut stack = vec![(xml.root_element(), 1u32, 0u32)];
    let mut ids: HashMap<&str, roxmltree::NodeId> = HashMap::new();
    let mut has_marker = false;
    let mut vertices: u64 = 0;
    while let Some((node, depth, groups)) = stack.pop() {
        counts.elements += 1;
        if counts.elements > MAX_NODES {
            return Err(SvgRefusal::TooComplex);
        }
        if depth > MAX_ELEMENT_DEPTH {
            return Err(SvgRefusal::TooDeep);
        }
        let tag = node.tag_name().name();
        let groups = groups + u32::from(is_group(tag));
        if groups > MAX_GROUP_DEPTH {
            return Err(SvgRefusal::TooDeep);
        }
        counts.group_depth = counts.group_depth.max(groups);
        counts.has_text |= matches!(tag, "text" | "tspan" | "textPath");
        has_marker |= tag == "marker";
        if let Some(id) = node.attribute("id") {
            ids.insert(id, node.id());
        }
        // Sommets (grossièrement) : un marqueur se répète sur chacun.
        if let Some(d) = node.attribute("d") {
            vertices += d.bytes().filter(u8::is_ascii_alphabetic).count() as u64;
        }
        if let Some(points) = node.attribute("points") {
            vertices += points.split([' ', ',']).filter(|s| !s.is_empty()).count() as u64 / 2;
        }
        for child in node.children().filter(roxmltree::Node::is_element) {
            stack.push((child, depth + 1, groups));
        }
    }
    // Nœuds une fois les `<use>` dépliés, et les marqueurs posés sur chaque sommet.
    let mut weights = HashMap::new();
    let mut expanded = expanded_weight(xml.root_element(), &ids, &mut weights, 0)?;
    if has_marker {
        let marker = xml
            .descendants()
            .filter(|n| n.tag_name().name() == "marker")
            .map(|n| weights.get(&n.id()).copied().unwrap_or(1))
            .max()
            .unwrap_or(0);
        expanded = expanded.saturating_add(marker.saturating_mul(vertices));
    }
    if expanded > MAX_EXPANDED_NODES {
        return Err(SvgRefusal::TooComplex);
    }
    Ok(counts)
}

/// Nœuds de `node` une fois ses `<use>` dépliés (mémorisé par nœud). Une boucle de `<use>`
/// ou une chaîne trop longue est refusée.
fn expanded_weight(
    node: roxmltree::Node,
    ids: &HashMap<&str, roxmltree::NodeId>,
    weights: &mut HashMap<roxmltree::NodeId, u64>,
    chain: u32,
) -> Result<u64, SvgRefusal> {
    if let Some(&weight) = weights.get(&node.id()) {
        // `u64::MAX` : en cours de calcul plus haut dans la pile, donc une boucle.
        return if weight == u64::MAX {
            Err(SvgRefusal::TooComplex)
        } else {
            Ok(weight)
        };
    }
    if chain > MAX_USE_CHAIN {
        return Err(SvgRefusal::TooDeep);
    }
    weights.insert(node.id(), u64::MAX);
    let mut weight: u64 = 1;
    for child in node.children().filter(roxmltree::Node::is_element) {
        weight = weight.saturating_add(expanded_weight(child, ids, weights, chain)?);
        if weight > MAX_EXPANDED_NODES {
            return Err(SvgRefusal::TooComplex);
        }
    }
    if node.tag_name().name() == "use" {
        let href = node
            .attribute(("http://www.w3.org/1999/xlink", "href"))
            .or_else(|| node.attribute("href"))
            .unwrap_or_default();
        // Seulement une référence interne (`#id`) : usvg n'ouvre jamais un autre fichier.
        if let Some(target) = href.strip_prefix('#').and_then(|id| ids.get(id)) {
            let doc = node.document();
            if let Some(target) = doc.get_node(*target) {
                weight = weight.saturating_add(expanded_weight(target, ids, weights, chain + 1)?);
            }
        }
    }
    if weight > MAX_EXPANDED_NODES {
        return Err(SvgRefusal::TooComplex);
    }
    weights.insert(node.id(), weight);
    Ok(weight)
}

// ---------------------------------------------------------------------------------------
// Calques
// ---------------------------------------------------------------------------------------

/// Groupe dont les enfants sont les calques : la racine, ou l'enveloppe unique sans effet
/// (cadre du viewBox, « Calque 1 » d'un export) qu'on traverse.
fn layer_container(tree: &usvg::Tree) -> &usvg::Group {
    let mut group = tree.root();
    for _ in 0..MAX_UNWRAP {
        match group.children() {
            [Node::Group(inner)] if is_plain(inner) => group = inner,
            _ => break,
        }
    }
    group
}

fn layer_nodes(tree: &usvg::Tree) -> &[Node] {
    layer_container(tree).children()
}

/// Groupe sans effet propre : le dessiner par morceaux ne change rien.
fn is_plain(group: &usvg::Group) -> bool {
    group.opacity().get() >= 1.0
        && group.clip_path().is_none()
        && group.mask().is_none()
        && group.filters().is_empty()
        && group.blend_mode() == usvg::BlendMode::Normal
}

/// Cadre d'un nœud dans le repère du SVG (contour compris pour un tracé).
fn node_bounds(node: &Node) -> Option<tiny_skia::NonZeroRect> {
    match node {
        Node::Path(path) => path
            .abs_stroke_bounding_box()
            .and_then(|r| r.to_non_zero_rect())
            .or_else(|| path.abs_bounding_box().and_then(|r| r.to_non_zero_rect())),
        _ => node.abs_layer_bounding_box(),
    }
}

impl Svg {
    /// Taille du SVG (attributs `width` / `height`, sinon `viewBox`).
    pub fn size(&self) -> (f32, f32) {
        let size = self.tree.size();
        (size.width(), size.height())
    }

    /// Taille arrondie, en pixels (celle du média : `MediaInfo.width` / `height`).
    pub fn pixel_size(&self) -> (u32, u32) {
        let (w, h) = self.size();
        (w.round().max(1.0) as u32, h.round().max(1.0) as u32)
    }

    /// Toute l'image en `width × height` pixels (côtés ramenés sous 8 192 px).
    pub fn render(&self, width: u32, height: u32) -> Option<SvgRaster> {
        let (width, height) = fit_side(width, height);
        let (w, h) = self.size();
        let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
        let transform = Transform::from_scale(width as f32 / w, height as f32 / h);
        resvg::render(&self.tree, transform, &mut pixmap.as_mut());
        Some(raster(pixmap))
    }

    /// Cadre du calque `index` dans le repère du SVG : (x, y, largeur, hauteur). `None` pour un
    /// calque vide ou inconnu.
    pub fn layer_bounds(&self, index: u32) -> Option<[f32; 4]> {
        let node = layer_nodes(&self.tree).get(index as usize)?;
        let b = node_bounds(node)?;
        Some([b.x(), b.y(), b.width(), b.height()])
    }

    /// Le calque `index` seul, son cadre à `scale` pixels par unité du SVG (côtés sous 8 192 px).
    pub fn render_layer(&self, index: u32, scale: f32) -> Option<SvgRaster> {
        let container = layer_container(&self.tree);
        let node = container.children().get(index as usize)?;
        let bounds = node_bounds(node)?;
        let (width, height) = fit_side(
            (bounds.width() * scale).ceil().max(1.0) as u32,
            (bounds.height() * scale).ceil().max(1.0) as u32,
        );
        let (sx, sy) = (
            width as f32 / bounds.width(),
            height as f32 / bounds.height(),
        );
        // `render_node` dessine le nœud décalé de SON cadre, sans le repère de ses parents :
        // on veut S · T(-cadre) · parents, donc T = S · T(-cadre) · parents · T(cadre de resvg).
        let own = node.abs_layer_bounding_box().unwrap_or(bounds);
        let transform = Transform::from_scale(sx, sy)
            .pre_translate(-bounds.x(), -bounds.y())
            .pre_concat(container.abs_transform())
            .pre_translate(own.x(), own.y());
        let mut pixmap = tiny_skia::Pixmap::new(width, height)?;
        resvg::render_node(node, transform, &mut pixmap.as_mut())?;
        Some(raster(pixmap))
    }

    /// Calques de l'image pour l'import en calques (0.6-D), dans l'ordre de dessin (le premier
    /// est dessous). Coordonnées en pixels de séquence, origine au centre du cadre, l'image
    /// ajustée au cadre par `fit` (pixels de séquence par unité du SVG). Au plus `budget` clips :
    /// au-delà, un calque convertible reste une image.
    pub fn decompose(&self, fit: f32, budget: usize) -> Vec<SvgLayer> {
        let (w, h) = self.size();
        // Repère du SVG → pixels de séquence centrés.
        let to_sequence = Transform::from_scale(fit, fit).pre_translate(-w / 2.0, -h / 2.0);
        let mut out = Vec::new();
        let mut used = 0;
        for (index, node) in layer_nodes(&self.tree).iter().enumerate() {
            let Some(bounds) = node_bounds(node) else {
                continue; // rien à dessiner
            };
            let mut shapes = Vec::new();
            let convertible = convert_node(node, to_sequence, &mut shapes);
            if convertible && !shapes.is_empty() && used + shapes.len() <= budget {
                used += shapes.len();
                out.push(SvgLayer::Shapes {
                    index: index as u32,
                    shapes,
                });
                continue;
            }
            if used >= budget {
                break;
            }
            used += 1;
            let center = Vec2 {
                x: (bounds.x() + bounds.width() / 2.0 - w / 2.0) * fit,
                y: (bounds.y() + bounds.height() / 2.0 - h / 2.0) * fit,
            };
            out.push(SvgLayer::Picture {
                index: index as u32,
                center,
            });
        }
        out
    }

    /// Le SVG en éléments natifs pour l'outil « dessiner » de Bob (2026-12-01) : TOUT tracé
    /// devient une forme, tout texte un `SvgText`, dans l'ordre de dessin (le premier est
    /// dessous). Conversion souple : ce qui ne se convertit pas fidèlement est simplifié
    /// (dégradé déformé → sa première couleur, pointillés → trait plein) ou laissé (image,
    /// tracé à trous rempli), et chaque écart est dit dans `notes`. Repère : pixels de séquence
    /// depuis le centre du cadre, le SVG de `fit` pixels par unité, centré sur `center`.
    pub fn drawing(&self, fit: f32, center: Vec2) -> Drawing {
        let (w, h) = self.size();
        let to_sequence = Transform::from_translate(center.x, center.y)
            .pre_scale(fit, fit)
            .pre_translate(-w / 2.0, -h / 2.0);
        let mut out = Drawing::default();
        draw_group(self.tree.root(), to_sequence, 1.0, &mut out);
        out.notes.sort();
        out.notes.dedup();
        out
    }
}

/// Ce que donne `Svg::drawing` : les éléments dans l'ordre de dessin, et les écarts.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drawing {
    pub parts: Vec<DrawnPart>,
    /// Écarts avec le SVG, en anglais (lus par Bob), sans doublon.
    pub notes: Vec<&'static str>,
}

/// Un élément de `Drawing`.
#[derive(Debug, Clone, PartialEq)]
pub enum DrawnPart {
    Shape(SvgShape),
    Text(SvgText),
}

/// Un texte du SVG : centre de son cadre, taille et peinture en pixels de séquence.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgText {
    /// Les morceaux (`<tspan>` posés à part) l'un sous l'autre, séparés par `\n`.
    pub text: String,
    pub center: Vec2,
    pub font_size: f32,
    /// Familles demandées par le SVG, dans l'ordre (`font-family`).
    pub families: Vec<String>,
    pub weight: u16,
    pub italic: bool,
    /// `#RRGGBB` ou `#RRGGBBAA` ; `None` : texte sans remplissage.
    pub color: Option<String>,
}

/// Parcourt un groupe pour `Svg::drawing`. `opacity` : produit des opacités des groupes parents
/// (usvg pose l'opacité d'un élément sur un groupe qui l'enveloppe).
fn draw_group(group: &usvg::Group, to_sequence: Transform, opacity: f32, out: &mut Drawing) {
    if !group.filters().is_empty() {
        out.notes.push("filters (blur, shadow) are not drawn");
    }
    if group.mask().is_some() || group.clip_path().is_some() {
        out.notes
            .push("masks and clip paths are ignored: the shapes are drawn whole");
    }
    if group.blend_mode() != usvg::BlendMode::Normal {
        out.notes.push("blend modes are ignored");
    }
    let opacity = opacity * group.opacity().get();
    for node in group.children() {
        match node {
            Node::Group(inner) => draw_group(inner, to_sequence, opacity, out),
            Node::Path(path) if path.is_visible() => {
                draw_path(path, to_sequence, opacity, out);
            }
            Node::Path(_) => {}
            Node::Text(text) => draw_text(text, to_sequence, opacity, out),
            Node::Image(_) => out.notes.push("images are not drawn"),
        }
    }
}

/// Peinture d'une forme dessinée par Bob : celle du SVG si Bobine la sait, sinon la première
/// couleur du dégradé. `None` : motif (rien à garder).
fn lenient_paint(
    svg_paint: &usvg::Paint,
    opacity: f32,
    m: Transform,
    notes: &mut Vec<&'static str>,
) -> Option<ShapePaint> {
    if let Some(p) = paint(svg_paint, opacity, m) {
        return Some(p);
    }
    let first = match svg_paint {
        usvg::Paint::LinearGradient(g) => g.stops().first(),
        usvg::Paint::RadialGradient(g) => g.stops().first(),
        usvg::Paint::Color(_) | usvg::Paint::Pattern(_) => None,
    };
    match first {
        Some(stop) => {
            notes.push("a gradient Bobine cannot draw became its first color");
            Some(ShapePaint::Solid {
                color: hex(stop.color(), stop.opacity().get() * opacity),
            })
        }
        None => {
            notes.push("patterns are not drawn");
            None
        }
    }
}

fn draw_path(path: &usvg::Path, to_sequence: Transform, opacity: f32, out: &mut Drawing) {
    let m = to_sequence.pre_concat(path.abs_transform());
    let notes = &mut out.notes;
    let fill = path
        .fill()
        .and_then(|f| lenient_paint(f.paint(), f.opacity().get() * opacity, m, notes));
    let stroke = path.stroke().and_then(|stroke| {
        // Une transformation qui étire : épaisseur moyenne.
        let scale = similarity_scale(m).unwrap_or_else(|| (m.sx * m.sy - m.kx * m.ky).abs().sqrt());
        if stroke.dasharray().is_some() {
            notes.push("dashed outlines are drawn solid");
        }
        let paint = lenient_paint(stroke.paint(), stroke.opacity().get() * opacity, m, notes)?;
        Some(ShapeStroke {
            paint,
            width: Animatable::Static((stroke.width().get() * scale).min(MAX_STROKE_WIDTH)),
            join: match stroke.linejoin() {
                usvg::LineJoin::Round => LineJoin::Round,
                usvg::LineJoin::Bevel => LineJoin::Bevel,
                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => LineJoin::Miter,
            },
            cap: match stroke.linecap() {
                usvg::LineCap::Butt => LineCap::Butt,
                usvg::LineCap::Round => LineCap::Round,
                usvg::LineCap::Square => LineCap::Square,
            },
        })
    });
    if fill.is_none() && stroke.is_none() {
        return;
    }
    let Some(subpaths) = subpaths(path.data(), m) else {
        out.notes.push("a path with too many points was left out");
        return;
    };
    // Une forme de Bobine n'a qu'un contour : un tracé rempli dont les morceaux se recouvrent
    // (un anneau, un « o ») deviendrait plein. Sans remplissage, chaque morceau est un trait.
    if fill.is_some() && subpaths.len() > 1 {
        let boxes: Vec<[f32; 4]> = subpaths.iter().map(path_box).collect();
        let overlapping = boxes
            .iter()
            .enumerate()
            .any(|(i, a)| boxes[i + 1..].iter().any(|b| overlap(a, b)));
        if overlapping {
            out.notes.push(
                "a filled path with holes was left out: draw a ring as a circle with a thick stroke",
            );
            return;
        }
    }
    for sub in subpaths {
        let [x0, y0, x1, y1] = path_box(&sub);
        let center = Vec2 {
            x: (x0 + x1) / 2.0,
            y: (y0 + y1) / 2.0,
        };
        let points = sub
            .points
            .iter()
            .map(|p| BezierPoint {
                position: Vec2 {
                    x: p.position.x - center.x,
                    y: p.position.y - center.y,
                },
                ..*p
            })
            .collect();
        let shape = ShapeSource {
            geometry: ShapeGeometry::Path {
                path: Animatable::Static(BezierPath {
                    points,
                    // Rempli sans contour : le SVG le remplit comme s'il était fermé.
                    closed: sub.closed || stroke.is_none(),
                }),
            },
            // Un trait ouvert avec contour n'est pas rempli (la ligne d'une flèche dont le
            // `fill="none"` a été oublié : noir par défaut en SVG).
            fill: fill
                .as_ref()
                .filter(|_| sub.closed || stroke.is_none())
                .map(|f| shifted_paint(f, center)),
            stroke: stroke.as_ref().map(|s| ShapeStroke {
                paint: shifted_paint(&s.paint, center),
                ..s.clone()
            }),
            trim: TrimPath::default(),
        };
        if shape.fill.is_none() && shape.stroke.is_none() {
            continue;
        }
        if shape_problem(&shape).is_some() {
            out.notes.push("a path Bobine cannot draw was left out");
            continue;
        }
        out.parts.push(DrawnPart::Shape(SvgShape {
            position: center,
            shape,
        }));
    }
}

fn draw_text(text: &usvg::Text, to_sequence: Transform, opacity: f32, out: &mut Drawing) {
    let content: Vec<&str> = text
        .chunks()
        .iter()
        .map(|c| c.text().trim())
        .filter(|t| !t.is_empty())
        .collect();
    let Some(span) = text.chunks().iter().flat_map(|c| c.spans()).next() else {
        return;
    };
    if content.is_empty() {
        return;
    }
    let m = to_sequence.pre_concat(text.abs_transform());
    let scale = similarity_scale(m).unwrap_or_else(|| (m.sx * m.sy - m.kx * m.ky).abs().sqrt());
    let font_size = span.font_size().get() * scale;
    // Cadre mesuré par usvg (repère du canevas) ; sans police, la ligne de base du 1er morceau.
    let bounds = text.abs_bounding_box();
    let center = if bounds.width() > 0.0 && bounds.height() > 0.0 {
        map(
            to_sequence,
            bounds.x() + bounds.width() / 2.0,
            bounds.y() + bounds.height() / 2.0,
        )
    } else {
        let first = &text.chunks()[0];
        let base = map(m, first.x().unwrap_or(0.0), first.y().unwrap_or(0.0));
        Vec2 {
            x: base.x,
            y: base.y - font_size * 0.35,
        }
    };
    let notes = &mut out.notes;
    let color = span.fill().and_then(|f| {
        match lenient_paint(f.paint(), f.opacity().get() * opacity, m, notes)? {
            ShapePaint::Solid { color } => Some(color),
            ShapePaint::LinearGradient { stops, .. } | ShapePaint::RadialGradient { stops, .. } => {
                notes.push("a gradient Bobine cannot draw became its first color");
                stops.first().map(|s| s.color.clone())
            }
        }
    });
    let font = span.font();
    out.parts.push(DrawnPart::Text(SvgText {
        text: content.join("\n"),
        center,
        font_size,
        families: font
            .families()
            .iter()
            .map(|f| match f {
                usvg::FontFamily::Named(name) => name.clone(),
                other => other.to_string(),
            })
            .collect(),
        weight: font.weight(),
        italic: font.style() != usvg::FontStyle::Normal,
        color,
    }));
}

/// Un calque de l'import en calques.
#[derive(Debug, Clone, PartialEq)]
pub enum SvgLayer {
    /// Dessiné en image (clip du média avec `svg_layer = index`), centré sur `center`.
    Picture { index: u32, center: Vec2 },
    /// Converti en formes de Bobine (une par tracé), animables.
    Shapes { index: u32, shapes: Vec<SvgShape> },
}

/// Une forme issue d'un tracé : sa position (centre de ses points, pixels de séquence depuis le
/// centre du cadre) et sa source, tracé relatif à cette position.
#[derive(Debug, Clone, PartialEq)]
pub struct SvgShape {
    pub position: Vec2,
    pub shape: ShapeSource,
}

fn fit_side(width: u32, height: u32) -> (u32, u32) {
    crate::still::fit_within(width.max(1), height.max(1), MAX_RASTER_SIDE)
}

fn raster(pixmap: tiny_skia::Pixmap) -> SvgRaster {
    let (width, height) = (pixmap.width(), pixmap.height());
    SvgRaster {
        width,
        height,
        pixels: pixmap.take(),
    }
}

/// Image fixe d'un SVG (vignettes, extensions) : plus grand côté à 2 048 px, alpha DROIT.
pub(crate) fn render_still(path: &Path) -> Result<RgbaImage, MediaError> {
    let svg = read_svg(path)?;
    let (w, h) = svg.pixel_size();
    let scale = STILL_SIDE as f32 / w.max(h) as f32;
    let (width, height) = (
        (w as f32 * scale).round().max(1.0) as u32,
        (h as f32 * scale).round().max(1.0) as u32,
    );
    let image = svg
        .render(width, height)
        .ok_or_else(|| MediaError::decode("SVG too large"))?;
    let mut data = image.pixels;
    for p in data.chunks_mut(4) {
        let a = u32::from(p[3]);
        if a > 0 && a < 255 {
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
    Ok(RgbaImage {
        width: image.width,
        height: image.height,
        data,
    })
}

// ---------------------------------------------------------------------------------------
// Conversion en formes
// ---------------------------------------------------------------------------------------

/// Ajoute à `out` les formes de `node`. `false` : le nœud ne se convertit pas fidèlement
/// (texte, image, filtre, masque, motif, pointillés, transformation déformante…).
fn convert_node(node: &Node, to_sequence: Transform, out: &mut Vec<SvgShape>) -> bool {
    match node {
        Node::Group(group) => {
            is_plain(group)
                && group
                    .children()
                    .iter()
                    .all(|child| convert_node(child, to_sequence, out))
        }
        Node::Path(path) => !path.is_visible() || convert_path(path, to_sequence, out),
        Node::Image(_) | Node::Text(_) => false,
    }
}

fn convert_path(path: &usvg::Path, to_sequence: Transform, out: &mut Vec<SvgShape>) -> bool {
    if path.paint_order() != usvg::PaintOrder::FillAndStroke {
        return false;
    }
    let m = to_sequence.pre_concat(path.abs_transform());
    let fill = match path.fill() {
        Some(fill) => match paint(fill.paint(), fill.opacity().get(), m) {
            Some(p) => Some(p),
            None => return false,
        },
        None => None,
    };
    let stroke = match path.stroke() {
        Some(stroke) => {
            let Some(scale) = similarity_scale(m) else {
                return false;
            };
            let width = stroke.width().get() * scale;
            if stroke.dasharray().is_some() || !(0.0..=MAX_STROKE_WIDTH).contains(&width) {
                return false;
            }
            let Some(paint) = paint(stroke.paint(), stroke.opacity().get(), m) else {
                return false;
            };
            Some(ShapeStroke {
                paint,
                width: Animatable::Static(width),
                join: match stroke.linejoin() {
                    usvg::LineJoin::Round => LineJoin::Round,
                    usvg::LineJoin::Bevel => LineJoin::Bevel,
                    usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => LineJoin::Miter,
                },
                cap: match stroke.linecap() {
                    usvg::LineCap::Butt => LineCap::Butt,
                    usvg::LineCap::Round => LineCap::Round,
                    usvg::LineCap::Square => LineCap::Square,
                },
            })
        }
        None => None,
    };
    if fill.is_none() && stroke.is_none() {
        return true; // invisible
    }
    let Some(subpaths) = subpaths(path.data(), m) else {
        return false;
    };
    // Plusieurs morceaux (lettres d'un mot) : seulement s'ils ne se recouvrent pas, sinon un
    // trou (le « o ») deviendrait une forme pleine.
    if subpaths.len() > 1 {
        let boxes: Vec<[f32; 4]> = subpaths.iter().map(path_box).collect();
        for (i, a) in boxes.iter().enumerate() {
            if boxes[i + 1..].iter().any(|b| overlap(a, b)) {
                return false;
            }
        }
    }
    for sub in subpaths {
        let [x0, y0, x1, y1] = path_box(&sub);
        let center = Vec2 {
            x: (x0 + x1) / 2.0,
            y: (y0 + y1) / 2.0,
        };
        let points = sub
            .points
            .iter()
            .map(|p| BezierPoint {
                position: Vec2 {
                    x: p.position.x - center.x,
                    y: p.position.y - center.y,
                },
                ..*p
            })
            .collect();
        let shape = ShapeSource {
            geometry: ShapeGeometry::Path {
                path: Animatable::Static(BezierPath {
                    points,
                    closed: sub.closed,
                }),
            },
            fill: fill.as_ref().map(|f| shifted_paint(f, center)),
            stroke: stroke.as_ref().map(|s| ShapeStroke {
                paint: shifted_paint(&s.paint, center),
                ..s.clone()
            }),
            trim: TrimPath::default(),
        };
        if shape_problem(&shape).is_some() {
            return false;
        }
        out.push(SvgShape {
            position: center,
            shape,
        });
    }
    true
}

/// Échelle d'une transformation qui garde les formes (rotation, échelle uniforme, symétrie) ;
/// `None` si elle étire ou cisaille.
fn similarity_scale(t: Transform) -> Option<f32> {
    let a = t.sx.hypot(t.ky);
    let b = t.kx.hypot(t.sy);
    let dot = t.sx * t.kx + t.ky * t.sy;
    let tolerance = 0.01 * a.max(b);
    ((a - b).abs() <= tolerance && dot.abs() <= tolerance * a.max(b) && a > 0.0).then_some(a)
}

fn hex(color: usvg::Color, opacity: f32) -> String {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    if alpha == 255 {
        format!("#{:02X}{:02X}{:02X}", color.red, color.green, color.blue)
    } else {
        format!(
            "#{:02X}{:02X}{:02X}{alpha:02X}",
            color.red, color.green, color.blue
        )
    }
}

fn map(t: Transform, x: f32, y: f32) -> Vec2 {
    let mut p = tiny_skia::Point::from_xy(x, y);
    t.map_point(&mut p);
    Vec2 { x: p.x, y: p.y }
}

/// Peinture d'un tracé en pixels de séquence (depuis le centre du cadre ; `shifted_paint` la
/// ramène au centre de la forme). `None` : motif, dégradé déformé ou répété.
fn paint(paint: &usvg::Paint, opacity: f32, m: Transform) -> Option<ShapePaint> {
    let stops = |stops: &[usvg::Stop]| -> Option<Vec<GradientStop>> {
        if !(2..=MAX_GRADIENT_STOPS).contains(&stops.len()) {
            return None;
        }
        Some(
            stops
                .iter()
                .map(|s| GradientStop {
                    offset: s.offset().get(),
                    color: hex(s.color(), s.opacity().get() * opacity),
                })
                .collect(),
        )
    };
    match paint {
        usvg::Paint::Color(color) => Some(ShapePaint::Solid {
            color: hex(*color, opacity),
        }),
        usvg::Paint::LinearGradient(g) => {
            let t = m.pre_concat(g.transform());
            similarity_scale(t)?;
            if g.spread_method() != usvg::SpreadMethod::Pad {
                return None;
            }
            Some(ShapePaint::LinearGradient {
                start: map(t, g.x1(), g.y1()),
                end: map(t, g.x2(), g.y2()),
                stops: stops(g.stops())?,
            })
        }
        usvg::Paint::RadialGradient(g) => {
            let t = m.pre_concat(g.transform());
            let scale = similarity_scale(t)?;
            let focal_moved = (g.fx() - g.cx()).abs() > 1e-3 || (g.fy() - g.cy()).abs() > 1e-3;
            if g.spread_method() != usvg::SpreadMethod::Pad || focal_moved || g.fr().get() > 0.0 {
                return None;
            }
            Some(ShapePaint::RadialGradient {
                center: map(t, g.cx(), g.cy()),
                radius: g.r().get() * scale,
                stops: stops(g.stops())?,
            })
        }
        usvg::Paint::Pattern(_) => None,
    }
}

fn shifted_paint(paint: &ShapePaint, center: Vec2) -> ShapePaint {
    let shift = |v: Vec2| Vec2 {
        x: v.x - center.x,
        y: v.y - center.y,
    };
    match paint {
        ShapePaint::Solid { .. } => paint.clone(),
        ShapePaint::LinearGradient { start, end, stops } => ShapePaint::LinearGradient {
            start: shift(*start),
            end: shift(*end),
            stops: stops.clone(),
        },
        ShapePaint::RadialGradient {
            center: c,
            radius,
            stops,
        } => ShapePaint::RadialGradient {
            center: shift(*c),
            radius: *radius,
            stops: stops.clone(),
        },
    }
}

/// Les morceaux d'un tracé (un par `MoveTo`), transformés par `m`, en `BezierPath` (poignées
/// relatives). `None` si un morceau dépasse `MAX_PATH_POINTS`.
fn subpaths(data: &tiny_skia::Path, m: Transform) -> Option<Vec<BezierPath>> {
    use tiny_skia::PathSegment;
    let mut done: Vec<BezierPath> = Vec::new();
    let mut current: Vec<BezierPoint> = Vec::new();
    let mut closed = false;
    let finish = |points: &mut Vec<BezierPoint>, closed: bool, done: &mut Vec<BezierPath>| {
        let mut points = std::mem::take(points);
        // Fermé sur son point de départ : le dernier point se confond avec le premier.
        if closed
            && points.len() > 2
            && let (Some(first), Some(last)) = (points.first(), points.last())
            && (first.position.x - last.position.x).abs() < 1e-3
            && (first.position.y - last.position.y).abs() < 1e-3
        {
            let in_handle = last.in_handle;
            points.pop();
            points[0].in_handle = in_handle;
        }
        if points.len() >= 2 {
            done.push(BezierPath { points, closed });
        }
    };
    let corner = |p: tiny_skia::Point| {
        let v = map(m, p.x, p.y);
        BezierPoint::corner(v.x, v.y)
    };
    for segment in data.segments() {
        match segment {
            PathSegment::MoveTo(p) => {
                finish(&mut current, closed, &mut done);
                closed = false;
                current.push(corner(p));
            }
            PathSegment::LineTo(p) => current.push(corner(p)),
            PathSegment::QuadTo(q, p) => {
                // Quadratique élevée en cubique : poignées aux 2/3 vers le point de contrôle.
                let start = current.last()?.position;
                let (q, end) = (map(m, q.x, q.y), map(m, p.x, p.y));
                let c1 = Vec2 {
                    x: start.x + 2.0 / 3.0 * (q.x - start.x),
                    y: start.y + 2.0 / 3.0 * (q.y - start.y),
                };
                let c2 = Vec2 {
                    x: end.x + 2.0 / 3.0 * (q.x - end.x),
                    y: end.y + 2.0 / 3.0 * (q.y - end.y),
                };
                push_cubic(&mut current, c1, c2, end);
            }
            PathSegment::CubicTo(c1, c2, p) => {
                push_cubic(
                    &mut current,
                    map(m, c1.x, c1.y),
                    map(m, c2.x, c2.y),
                    map(m, p.x, p.y),
                );
            }
            PathSegment::Close => closed = true,
        }
        if current.len() > MAX_PATH_POINTS {
            return None;
        }
    }
    finish(&mut current, closed, &mut done);
    Some(done)
}

fn push_cubic(points: &mut Vec<BezierPoint>, c1: Vec2, c2: Vec2, end: Vec2) {
    let Some(last) = points.last_mut() else {
        return;
    };
    last.out_handle = Vec2 {
        x: c1.x - last.position.x,
        y: c1.y - last.position.y,
    };
    points.push(BezierPoint {
        position: end,
        in_handle: Vec2 {
            x: c2.x - end.x,
            y: c2.y - end.y,
        },
        out_handle: Vec2 { x: 0.0, y: 0.0 },
    });
}

/// Boîte (x0, y0, x1, y1) des points et des poignées.
fn path_box(path: &BezierPath) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in &path.points {
        for v in [
            p.position,
            Vec2 {
                x: p.position.x + p.in_handle.x,
                y: p.position.y + p.in_handle.y,
            },
            Vec2 {
                x: p.position.x + p.out_handle.x,
                y: p.position.y + p.out_handle.y,
            },
        ] {
            b = [b[0].min(v.x), b[1].min(v.y), b[2].max(v.x), b[3].max(v.y)];
        }
    }
    b
}

fn overlap(a: &[f32; 4], b: &[f32; 4]) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test
    use super::*;

    const LOGO: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100" width="400" height="200">
        <rect id="fond" x="0" y="0" width="200" height="100" fill="#102030"/>
        <g id="titre"><path d="M10 10 L60 10 L60 40 Z" fill="#FF0000" stroke="#00FF00" stroke-width="2"/>
           <circle cx="150" cy="50" r="20" fill="#0000FF"/></g>
        <text x="20" y="90" font-size="10">Bobine</text>
    </svg>"##;

    #[test]
    fn an_svg_gives_its_size_and_its_top_level_layers() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        assert_eq!(svg.pixel_size(), (400, 200));
        assert_eq!(svg.info.layers, 3);
        assert!(svg.info.nodes >= 5);
        assert_eq!(svg.info.group_depth, 2); // <svg> puis <g>
    }

    #[test]
    fn an_svg_is_drawn_sharp_at_the_requested_size() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        let small = svg.render(400, 200).unwrap();
        let big = svg.render(4000, 2000).unwrap();
        assert_eq!((big.width, big.height), (4000, 2000));
        // Le fond est opaque partout, à toute taille.
        assert_eq!(small.pixels[3], 255);
        assert_eq!(big.pixels[(1999 * 4000 + 3999) * 4 + 3], 255);
    }

    #[test]
    fn a_huge_rasterization_is_capped_at_8192_pixels() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        let image = svg.render(40_000, 20_000).unwrap();
        assert_eq!((image.width, image.height), (8192, 4096));
    }

    #[test]
    fn paths_become_bobine_shapes_and_text_stays_a_picture() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        // Séquence 1920 × 1080 : le SVG fait 400 × 200 (viewBox 200 × 100 ×2), fit = 4,8.
        let layers = svg.decompose(4.8, 256);
        assert_eq!(layers.len(), 3);
        let SvgLayer::Shapes { index: 0, shapes } = &layers[0] else {
            panic!("{:?}", layers[0]);
        };
        assert_eq!(shapes.len(), 1);
        // Le fond couvre le cadre : centré sur l'origine.
        assert!(shapes[0].position.x.abs() < 0.01 && shapes[0].position.y.abs() < 0.01);
        let SvgLayer::Shapes { index: 1, shapes } = &layers[1] else {
            panic!("{:?}", layers[1]);
        };
        assert_eq!(shapes.len(), 2);
        let triangle = &shapes[0];
        assert_eq!(
            triangle.shape.fill,
            Some(ShapePaint::Solid {
                color: "#FF0000".into()
            })
        );
        let stroke = triangle.shape.stroke.as_ref().unwrap();
        assert_eq!(stroke.width, Animatable::Static(2.0 * 2.0 * 4.8));
        assert!(matches!(layers[2], SvgLayer::Picture { index: 2, .. }));
    }

    #[test]
    fn a_layer_is_drawn_alone_in_its_own_frame() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        // Le cercle (dans le groupe 1) : le groupe va de x 9 à 170 en unités du viewBox, ×2.
        let bounds = svg.layer_bounds(1).unwrap();
        let image = svg.render_layer(1, 1.0).unwrap();
        assert_eq!(image.width, bounds[2].ceil() as u32);
        // Le fond (calque 0) n'y est pas : le coin bas gauche est transparent.
        let corner = ((image.height - 1) * image.width) as usize * 4;
        assert_eq!(image.pixels[corner + 3], 0);
        // Le centre du cercle est bleu.
        let cx = ((150.0 * 2.0 - bounds[0]) as u32).min(image.width - 1);
        let cy = ((50.0 * 2.0 - bounds[1]) as u32).min(image.height - 1);
        let at = ((cy * image.width + cx) * 4) as usize;
        assert_eq!(&image.pixels[at..at + 4], &[0, 0, 255, 255]);
    }

    #[test]
    fn a_word_with_a_hole_is_not_split_into_shapes() {
        let ring = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <path fill-rule="evenodd" d="M0 0 H100 V100 H0 Z M25 25 H75 V75 H25 Z" fill="#000"/>
        </svg>"##;
        let layers = parse_svg(ring.as_bytes()).unwrap().decompose(1.0, 256);
        assert!(matches!(layers[..], [SvgLayer::Picture { index: 0, .. }]));
        let letters = r##"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100">
            <path d="M0 0 H10 V10 H0 Z M20 0 H30 V10 H20 Z" fill="#000"/>
        </svg>"##;
        let layers = parse_svg(letters.as_bytes()).unwrap().decompose(1.0, 256);
        let SvgLayer::Shapes { shapes, .. } = &layers[0] else {
            panic!("{layers:?}");
        };
        assert_eq!(shapes.len(), 2);
    }

    #[test]
    fn beyond_the_budget_layers_stay_pictures() {
        let svg = parse_svg(LOGO.as_bytes()).unwrap();
        let layers = svg.decompose(1.0, 2);
        // Fond (1 forme), puis le groupe (2 formes) ne tient plus : image, et le budget est plein.
        assert!(matches!(layers[0], SvgLayer::Shapes { .. }));
        assert!(matches!(layers[1], SvgLayer::Picture { index: 1, .. }));
        assert_eq!(layers.len(), 2);
    }

    #[test]
    fn a_single_wrapping_group_is_crossed_to_find_the_layers() {
        let wrapped = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <g id="Calque_1"><rect width="5" height="5"/><rect x="5" y="5" width="5" height="5"/></g>
        </svg>"##;
        assert_eq!(parse_svg(wrapped.as_bytes()).unwrap().info.layers, 2);
    }

    // ---- SVG piégés --------------------------------------------------------------------

    #[test]
    fn an_external_image_or_file_reference_is_never_read() {
        // Un fichier voisin bien réel : il ne doit pas être lu (ni chemin, ni file://, ni URL).
        let dir = std::env::temp_dir().join(format!("bobine-svg-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("secret.png");
        std::fs::write(&png, tiny_png()).unwrap();
        let trap = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="4" height="4">
                <image width="4" height="4" xlink:href="{}"/>
                <image width="4" height="4" href="file://{}"/>
                <image width="4" height="4" href="secret.png"/>
                <image width="4" height="4" href="https://example.com/x.png"/>
                <use xlink:href="{}#a"/>
            </svg>"##,
            png.display(),
            png.display(),
            dir.join("other.svg").display()
        );
        let svg = parse_svg(trap.as_bytes()).unwrap();
        let image = svg.render(4, 4).unwrap();
        assert!(image.pixels.iter().all(|&b| b == 0), "rien n'est dessiné");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_embedded_png_is_drawn_but_a_giant_one_is_refused() {
        use base64_engine as b64;
        let ok = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <image width="4" height="4" href="data:image/png;base64,{}"/></svg>"##,
            b64(&tiny_png())
        );
        let image = parse_svg(ok.as_bytes()).unwrap().render(4, 4).unwrap();
        assert!(image.pixels.iter().any(|&b| b != 0));
        // Même PNG, en-tête annonçant 100 000 × 100 000 px (bombe de décompression).
        let mut giant = tiny_png();
        giant[16..20].copy_from_slice(&100_000u32.to_be_bytes());
        giant[20..24].copy_from_slice(&100_000u32.to_be_bytes());
        let trap = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4">
                <image width="4" height="4" href="data:image/png;base64,{}"/></svg>"##,
            b64(&giant)
        );
        let image = parse_svg(trap.as_bytes()).unwrap().render(4, 4).unwrap();
        assert!(image.pixels.iter().all(|&b| b == 0));
    }

    #[test]
    fn a_node_bomb_is_refused() {
        let mut bomb = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg">"#);
        for _ in 0..=MAX_NODES {
            bomb.push_str("<rect/>");
        }
        bomb.push_str("</svg>");
        assert_eq!(
            parse_svg(bomb.as_bytes()).err(),
            Some(SvgRefusal::TooComplex)
        );
    }

    #[test]
    fn nested_uses_that_explode_are_refused() {
        // 10 niveaux de 10 `<use>` : 10^10 nœuds une fois dépliés, en 100 éléments.
        let mut svg = String::from(
            r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"><defs><rect id="l0" width="1" height="1"/>"#,
        );
        for level in 1..=10 {
            svg.push_str(&format!(r#"<g id="l{level}">"#));
            for _ in 0..10 {
                svg.push_str(&format!(r##"<use xlink:href="#l{}"/>"##, level - 1));
            }
            svg.push_str("</g>");
        }
        svg.push_str(r##"</defs><use xlink:href="#l10"/></svg>"##);
        assert_eq!(
            parse_svg(svg.as_bytes()).err(),
            Some(SvgRefusal::TooComplex)
        );
    }

    #[test]
    fn a_use_loop_is_refused() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">
            <g id="a"><use xlink:href="#b"/></g><g id="b"><use xlink:href="#a"/></g></svg>"##;
        assert_eq!(
            parse_svg(svg.as_bytes()).err(),
            Some(SvgRefusal::TooComplex)
        );
    }

    #[test]
    fn groups_nested_too_deeply_are_refused() {
        let depth = MAX_GROUP_DEPTH as usize + 1;
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg">{}<rect/>{}</svg>"#,
            "<g>".repeat(depth),
            "</g>".repeat(depth)
        );
        assert_eq!(parse_svg(svg.as_bytes()).err(), Some(SvgRefusal::TooDeep));
    }

    #[test]
    fn a_giant_svgz_is_refused_without_inflating_it_whole() {
        use std::io::Write;
        // 17 Mo d'espaces compressés en quelques Ko.
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        encoder
            .write_all(br#"<svg xmlns="http://www.w3.org/2000/svg">"#)
            .unwrap();
        let blank = vec![b' '; 1024 * 1024];
        for _ in 0..17 {
            encoder.write_all(&blank).unwrap();
        }
        encoder.write_all(b"</svg>").unwrap();
        let svgz = encoder.finish().unwrap();
        assert!(svgz.len() < 200 * 1024, "{}", svgz.len());
        assert_eq!(parse_svg(&svgz).err(), Some(SvgRefusal::TooBig));
    }

    #[test]
    fn a_small_svgz_is_read() {
        use std::io::Write;
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(LOGO.as_bytes()).unwrap();
        let svg = parse_svg(&encoder.finish().unwrap()).unwrap();
        assert_eq!(svg.info.layers, 3);
    }

    #[test]
    fn an_external_entity_is_refused() {
        let svg = r#"<?xml version="1.0"?>
            <!DOCTYPE svg [<!ENTITY secret SYSTEM "file:///etc/passwd">]>
            <svg xmlns="http://www.w3.org/2000/svg"><text>&secret;</text></svg>"#;
        assert_eq!(
            parse_svg(svg.as_bytes()).err(),
            Some(SvgRefusal::Unreadable)
        );
    }

    #[test]
    fn a_file_larger_than_the_limit_is_refused_before_reading() {
        let path = std::env::temp_dir().join(format!("bobine-big-{}.svg", std::process::id()));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_SVG_BYTES + 1).unwrap();
        let err = read_svg(&path).err().unwrap();
        assert!(matches!(
            err,
            MediaError::SvgRefused {
                reason: SvgRefusal::TooBig,
                ..
            }
        ));
        let _ = std::fs::remove_file(&path);
    }

    /// PNG de 1 × 1 px, rouge opaque.
    fn tiny_png() -> Vec<u8> {
        let mut pixmap = tiny_skia::Pixmap::new(1, 1).unwrap();
        pixmap.fill(tiny_skia::Color::from_rgba8(255, 0, 0, 255));
        pixmap.encode_png().unwrap()
    }

    fn base64_engine(data: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in data.chunks(3) {
            let n = chunk
                .iter()
                .enumerate()
                .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
            for i in 0..4 {
                if i <= chunk.len() {
                    out.push(TABLE[(n >> (18 - 6 * i) & 63) as usize] as char);
                } else {
                    out.push('=');
                }
            }
        }
        out
    }
}
