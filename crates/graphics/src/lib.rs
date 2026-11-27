//! Dessin vectoriel sur le CPU (V3) : texte, et formes (0.6-B). Voir `README.md`.
//!
//! Choix du spike de V3 (`docs/milestones/V3.md`) : Parley (mise en page, HarfRust pour la mise
//! en forme des glyphes) et Vello CPU (rastérisation). Le résultat est une image RGBA
//! prémultipliée, envoyée au compositing partagé (`editor-render`) comme une image : le viewer
//! et l'export composent exactement les mêmes pixels.

mod fonts;
mod masks;
mod shapes;
mod text;
mod text_path;

pub use fonts::{FontLibrary, embedded_bytes, embedded_families};
pub use masks::{MAX_MASK_SIDE, MaskRaster, MaskRenderer, mask_scale};
pub use shapes::{ShapeRenderer, shape_half_extent};
pub use text::{
    Renderer, TextRequest, UnitLook, displayed_text, effect_look, pop_scale, reveal_looks,
    unit_ranges,
};
use vello_cpu::Pixmap;

/// Image dessinée par le moteur.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    /// Taille en pixels de l'image.
    pub width: u32,
    pub height: u32,
    /// RGBA 8 bits, alpha PRÉMULTIPLIÉ, lignes compactes (`width × height × 4` octets).
    pub pixels: Vec<u8>,
    /// Taille du calque en pixels de séquence (= taille en pixels / échelle de rastérisation).
    pub size: (f32, f32),
}

impl Raster {
    fn from_pixmap(pixmap: Pixmap, scale: f32) -> Raster {
        let (width, height) = (u32::from(pixmap.width()), u32::from(pixmap.height()));
        Raster {
            width,
            height,
            pixels: pixmap.data_as_u8_slice().to_vec(),
            size: (width as f32 / scale, height as f32 / scale),
        }
    }
}

/// Échelle de rastérisation d'un calque affiché à l'échelle `scale` : au moins 1, arrondie au
/// quart supérieur (un pop de 80 % à 110 % ne redessine pas à chaque image pour rien), au plus
/// 4. Même règle au viewer et à l'export : mêmes pixels.
pub fn raster_scale(scale: f32) -> f32 {
    if !scale.is_finite() {
        return 1.0;
    }
    ((scale.max(1.0) * 4.0).ceil() / 4.0).min(4.0)
}
