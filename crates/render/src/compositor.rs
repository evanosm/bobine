//! Compositing des calques, commun au viewer (écran) et à l'export (texture hors écran).
//!
//! Le même shader et le même code servent aux deux : ce qu'on exporte est exactement ce
//! qu'on voit (knowledge/05, « rendu wgpu pleine résolution depuis les originaux »).
//!
//! Deux passes (knowledge/03 et 10) :
//! 1. les calques sont convertis en lumière linéaire, placés par une matrice 4×4 et mélangés
//!    dans une texture intermédiaire `Rgba16Float` ;
//! 2. une passe finale réencode le résultat (courbe sRGB) dans la cible (écran ou export).

use crate::blur::{BlurEngine, LayerGeo, PassSpec, plan, spread};
use crate::effects::EffectDraw;
use crate::layout::{
    ParentPlacement, Placement, ViewportRect, layer_matrix, layer_matrix_pixels, local_to_parent,
    scale_frame,
};
use std::collections::HashMap;

/// Frame YUV empruntée (plans compacts, sans padding). Voir `editor_media::VideoFrame`.
pub struct YuvFrame<'a> {
    pub width: u32,
    pub height: u32,
    /// `true` = P010 (2 octets par échantillon), `false` = NV12 (1 octet).
    pub ten_bit: bool,
    pub y: &'a [u8],
    pub uv: &'a [u8],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Matrix {
    Bt601,
    #[default]
    Bt709,
    Bt2020,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TransferFn {
    #[default]
    Sdr,
    Pq,
    Hlg,
}

/// Comment interpréter les valeurs YUV d'une frame (métadonnées du fichier).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct YuvColor {
    /// `true` = plage complète 0-255 (JPEG, MJPEG), sinon 16-235.
    pub full_range: bool,
    pub matrix: Matrix,
    /// HDR (PQ, HLG) : converti en SDR Rec.709 par tone mapping dans le shader.
    pub transfer: TransferFn,
}

/// Un calque à dessiner, du dessous vers le dessus.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerDraw {
    /// Calque envoyé avant par `upload_yuv` ou `upload_rgba` (en pratique : l'id du clip).
    pub key: String,
    /// Dimensions d'origine de la source (pas celles du proxy) : fixent la taille de base.
    pub source_size: (u32, u32),
    /// Texte (V3) : taille du calque en pixels de SÉQUENCE. Le calque est alors
    /// dessiné à cette taille (pas « ajusté au cadre » comme un média) et `source_size` est
    /// ignoré.
    pub pixel_size: Option<[f32; 2]>,
    pub placement: Placement,
    pub opacity: f32,
    /// Recadrage, coins et teinte (V4). `LayerLook::default()` : aucun.
    pub look: LayerLook,
    /// Flou gaussien (transition Flou), rayon en pixels de SÉQUENCE. 0 : le calque est dessiné
    /// directement, sans coût en plus.
    pub blur: f32,
    /// Effets d'image de la pile du clip (0.5), dans l'ordre, appliqués avant le flou de
    /// transition. Vide : aucun coût en plus.
    pub effects: Vec<EffectDraw>,
    /// Calque d'effets (0.6-F) : aucune image (`key` ne sert qu'aux textures de travail). Ses
    /// `effects`, puis son `placement` (position, échelle, rotation), s'appliquent à la composition
    /// de tous les calques dessinés AVANT lui ; `opacity` dose le mélange avec l'image d'origine.
    pub adjustment: bool,
    /// Masques (0.6) : l'image d'alpha envoyée par `upload_mask` sous la même `key` multiplie le
    /// calque (avant ses effets), ou dose le mélange d'un calque d'effets. `false` : aucun.
    pub mask: bool,
    /// Mélange d'images (0.6.5, ralenti) : poids (0 à 1) de l'image SUIVANTE, envoyée sous
    /// `next_layer_key(key)`, mêlée à l'image du calque avant recadrage, masque, effets et
    /// opacité. Sans effet si l'une des deux images manque ou n'est pas une vidéo YUV de même
    /// taille. `None` : image seule.
    pub blend: Option<f32>,
}

/// Clé de l'image suivante d'un calque (mélange d'images, 0.6.5). Gardée et libérée avec le
/// calque par `retain_layers`.
pub fn next_layer_key(key: &str) -> String {
    format!("{key}{NEXT_SUFFIX}")
}

/// Séparateur d'unités ASCII : aucun id de clip n'en contient.
const NEXT_SUFFIX: &str = "\u{1f}next";

/// Clé du calque dont `key` est l'image suivante (ou `key` lui-même).
fn base_layer_key(key: &str) -> &str {
    key.strip_suffix(NEXT_SUFFIX).unwrap_or(key)
}

/// Apparence d'un calque ajoutée en V4. Les couleurs sont en sRGB « droit » (0 à 1),
/// converties en lumière linéaire par le compositing.
#[derive(Debug, Clone, PartialEq)]
pub struct LayerLook {
    /// Recadrage (gauche, haut, droite, bas), fractions de l'image affichée.
    pub crop: [f32; 4],
    /// Coins arrondis : 0 = carrés, 1 = au maximum (moitié du petit côté visible).
    pub corner_radius: f32,
    /// Mélange vers une couleur (rgb, quantité) : fondu au noir ou au blanc.
    pub tint: [f32; 4],
    /// Rogner au cadre des groupes (0.6-G) : rien n'est dessiné hors de l'une de ces zones
    /// (intersection). Au plus `MAX_CLIP_BOXES`, les suivantes sont ignorées.
    pub clip_boxes: Vec<ClipBox>,
    /// Calque d'une transition en cours. Au viewer (plan de travail), l'effet de la transition
    /// (fondu, volet, flou...) reste dans le cadre : hors cadre, le calque n'est pas dessiné.
    /// L'export, coupé au cadre, n'en tient pas compte.
    pub in_transition: bool,
    /// Mode de fusion avec ce qui est dessous (P2). Sans effet sur un calque d'effets.
    pub blend: LayerBlend,
}

/// Mode de fusion d'un calque (P2). Le shader sort des couleurs PRÉMULTIPLIÉES par l'alpha
/// (opacité comprise) : le mode est l'équation de fusion du pipeline, sans passe de plus.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum LayerBlend {
    #[default]
    Normal,
    Add,
    Screen,
    Multiply,
}

impl LayerBlend {
    /// Les modes qui ont leur propre pipeline, dans l'ordre de `index`.
    pub const MIXED: [LayerBlend; 3] = [LayerBlend::Add, LayerBlend::Screen, LayerBlend::Multiply];

    /// Place dans `MIXED` (`None` : Normal).
    pub fn index(self) -> Option<usize> {
        Self::MIXED.iter().position(|m| *m == self)
    }

    /// Équation de fusion, couleurs prémultipliées (S = calque, D = dessous) :
    /// - Normal : S + D (1 - Sa) ;
    /// - Add : S + D ;
    /// - Screen : S + D (1 - S) = 1 - (1 - S)(1 - D) ;
    /// - Multiply : S D + D (1 - Sa) (un calque transparent laisse le dessous intact).
    pub fn state(self) -> wgpu::BlendState {
        use wgpu::BlendFactor::{Dst, One, OneMinusSrc, OneMinusSrcAlpha};
        let alpha = wgpu::BlendComponent {
            src_factor: One,
            dst_factor: OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let (src_factor, dst_factor) = match self {
            LayerBlend::Normal => (One, OneMinusSrcAlpha),
            LayerBlend::Add => (One, One),
            LayerBlend::Screen => (One, OneMinusSrc),
            LayerBlend::Multiply => (Dst, OneMinusSrcAlpha),
        };
        wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor,
                dst_factor,
                operation: wgpu::BlendOperation::Add,
            },
            alpha,
        }
    }
}

/// Zones de rognage par calque (une par groupe ancêtre qui rogne ; 8 niveaux de groupes au plus).
pub const MAX_CLIP_BOXES: usize = 8;

/// Zone de masque : rectangle centré sur l'origine du repère du groupe, demi-côtés `half`,
/// coins de rayon `radius` (pixels de ce repère).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipBox {
    pub half: [f32; 2],
    pub radius: f32,
    /// Repère du PARENT du calque (celui de `placement.position`) → repère du groupe, appliqué
    /// comme un parent : identité pour le groupe direct.
    pub to_box: ParentPlacement,
}

impl Default for LayerLook {
    fn default() -> Self {
        LayerLook {
            crop: [0.0; 4],
            corner_radius: 0.0,
            tint: [0.0; 4],
            clip_boxes: Vec::new(),
            in_transition: false,
            blend: LayerBlend::Normal,
        }
    }
}

/// Paramètres de rognage du shader (`clip_count` puis `clips` de composite.wgsl) : le nombre de
/// zones, puis par zone deux lignes de la matrice point du calque (u, v) → repère du groupe (w
/// de la 1re = rayon) et les demi-côtés.
fn clip_box_floats(
    boxes: &[ClipBox],
    size: (f32, f32),
    fit: f32,
    placement: &Placement,
) -> Vec<f32> {
    let count = boxes.len().min(MAX_CLIP_BOXES);
    let mut floats = vec![count as f32, 0.0, 0.0, 0.0];
    let [l0, l1] = local_to_parent(size, fit, placement);
    for clip in &boxes[..count] {
        // Repère du parent → repère du groupe : p' = s·R·p + offset (rotation horaire, y vers
        // le bas, comme un parent).
        let to = &clip.to_box;
        let (sin, cos) = to.rotation_deg.to_radians().sin_cos();
        let (a, b, c, d) = (
            to.scale * cos,
            -to.scale * sin,
            to.scale * sin,
            to.scale * cos,
        );
        let row = |x: f32, y: f32, o: f32| {
            [
                x * l0[0] + y * l1[0],
                x * l0[1] + y * l1[1],
                x * l0[2] + y * l1[2] + o,
            ]
        };
        let r0 = row(a, b, to.offset[0]);
        let r1 = row(c, d, to.offset[1]);
        floats.extend([r0[0], r0[1], r0[2], clip.radius]);
        floats.extend([r1[0], r1[1], r1[2], 0.0]);
        floats.extend([clip.half[0], clip.half[1], 0.0, 0.0]);
    }
    floats.resize(4 + MAX_CLIP_BOXES * 12, 0.0);
    floats
}

/// sRGB (0 à 1) → lumière linéaire, comme `srgb_to_linear` du shader.
pub(crate) fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Où et comment dessiner le cadre composé dans la cible.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Taille de la séquence (pixels) : repère des positions des calques.
    pub canvas: (u32, u32),
    /// Taille de la texture intermédiaire.
    pub compose: (u32, u32),
    /// Rectangle de la cible où la texture composée est dessinée : toute l'image à l'export, la
    /// zone visible du plan de travail dans le viewer.
    pub viewport: ViewportRect,
    /// Échelle du cadre de la séquence dans ce rectangle : (1, 1) = il le remplit exactement.
    /// Export « Ajuster » : < 1 sur un axe (bandes) ; « Remplir » : > 1 (recadrage) ; viewer :
    /// taille du cadre / taille de la zone visible (le cadre peut la dépasser).
    pub frame_scale: [f32; 2],
    /// Position du centre du cadre dans ce rectangle, en coordonnées GPU (x vers la droite,
    /// y vers le haut, de -1 à 1). (0, 0) = centré, toujours le cas à l'export.
    pub frame_offset: [f32; 2],
    /// Plan de travail du viewer (0.6.2) : `Some(part)` laisse voir ce qui sort du cadre, à la
    /// part `part` (0 à 1) sur la couleur `background`, au lieu de le couper. `None` : image
    /// coupée au cadre sur fond noir (export, rendu de référence).
    pub outside: Option<f32>,
    /// Couleur de la cible autour du cadre (sRGB, 0 à 1) ; avec `outside`, celle du plan de
    /// travail sous ce qui dépasse. Le cadre lui-même reste noir.
    pub background: [f64; 3],
}

/// Octets du bloc `Present` de la passe finale : trois vec4 (rectangle du cadre, voile,
/// taille du viewport).
const PRESENT_UNIFORM_SIZE: u64 = 48;

impl Frame {
    /// Rectangle du cadre dans la texture composée (u0, v0, u1, v1, de 0 à 1, y vers le bas).
    pub(crate) fn frame_uv(&self) -> [f32; 4] {
        let [sx, sy] = self.frame_scale;
        let [ox, oy] = self.frame_offset;
        [
            (1.0 + ox - sx) / 2.0,
            (1.0 - oy - sy) / 2.0,
            (1.0 + ox + sx) / 2.0,
            (1.0 - oy + sy) / 2.0,
        ]
    }

    /// Octets du bloc `Present` : le cadre, puis la couleur du plan de travail (lumière
    /// linéaire) et la part gardée hors cadre (négative = coupé au cadre).
    fn present_bytes(&self) -> Vec<u8> {
        let [r, g, b] = self.background.map(|c| srgb_to_linear(c as f32));
        let keep = self.outside.map_or(-1.0, |k| k.clamp(0.0, 1.0));
        let mut floats = self.frame_uv().to_vec();
        floats.extend([r, g, b, keep]);
        // Taille du viewport : le shader lit alors la texture texel pour texel quand elle a la même.
        floats.extend([self.viewport.width, self.viewport.height, 0.0, 0.0]);
        floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
    }
}

/// Taille du bloc de paramètres du shader (`struct Layer` de composite.wgsl) :
/// une mat4x4<f32> (64 octets), sept vec4<f32> (112 octets), puis trois vec4 par zone de
/// rognage (`MAX_CLIP_BOXES` × 48 octets).
const LAYER_UNIFORM_SIZE: u64 = 64 + 7 * 16 + MAX_CLIP_BOXES as u64 * 48;

/// Format de la texture intermédiaire : flottants 16 bits, lumière linéaire (knowledge/10).
const COMPOSE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

/// Taille maximale d'une texture de flou, et de la marge d'un calque graphique.
const MAX_BLUR_SIZE: u32 = 8192;
const MAX_MARGIN: u32 = 512;

/// Ce qu'il faut pour dessiner un calque flouté.
struct BlurPlan {
    size: (u32, u32),
    geo: LayerGeo,
    passes: Vec<PassSpec>,
    /// Marge du quad autour du calque (fractions de sa taille).
    margin: [f32; 2],
    /// Matrice de placement réelle (16 flottants, par colonnes), teinte et opacité.
    matrix: Vec<f32>,
    tint: [f32; 4],
    opacity: f32,
}

/// Ce qu'il faut pour appliquer un calque d'effets (0.6-F) à la composition en cours.
struct AdjustPlan {
    geo: LayerGeo,
    passes: Vec<PassSpec>,
    opacity: f32,
}

/// Matrice (par colonnes) qui envoie le quad unité du placement sur tout le cadre composé.
const FULL_FRAME: [f32; 16] = [
    2.0, 0.0, 0.0, 0.0, //
    0.0, -2.0, 0.0, 0.0, //
    0.0, 0.0, 1.0, 0.0, //
    -1.0, 1.0, 0.0, 1.0,
];

/// Texture où les calques sont composés.
struct Composed {
    width: u32,
    height: u32,
    /// Copiée dans une texture de travail par un calque d'effets (0.6-F).
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    /// Lecture de cette texture par la passe finale.
    bind_group: wgpu::BindGroup,
    /// Bloc `Present` de la passe finale (cadre et voile), réécrit à chaque image.
    present: wgpu::Buffer,
}

enum Planes {
    Yuv {
        ten_bit: bool,
        /// Zéro-copie (0.3) : textures empruntées à une image du décodeur (lecture seule,
        /// remplacées à chaque image), pas des textures à nous où écrire.
        imported: bool,
        y: wgpu::Texture,
        uv: wgpu::Texture,
    },
    Rgba(wgpu::Texture),
}

/// Textures GPU d'un calque. Recréées seulement si la taille ou le format changent.
struct LayerTextures {
    width: u32,
    height: u32,
    planes: Planes,
    color: YuvColor,
    /// Rotation d'affichage en quarts de tour horaires (vidéos de téléphone).
    rotation_quarters: u32,
    /// Image RGBA déjà prémultipliée par son alpha (dessins du moteur de texte).
    premultiplied: bool,
    uniform: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// Même calque aplati dans la texture de flou (matrice vers toute la texture).
    flat_uniform: wgpu::Buffer,
    flat_bind_group: wgpu::BindGroup,
}

/// Image d'alpha des masques d'un calque (0.6), recréée seulement si sa taille change.
struct MaskTexture {
    width: u32,
    height: u32,
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

pub struct Compositor {
    device: wgpu::Device,
    queue: wgpu::Queue,
    yuv_pipeline: wgpu::RenderPipeline,
    /// Pipelines des modes de fusion autres que Normal, dans l'ordre de `LayerBlend::MIXED` : (yuv, rgba).
    blend_pipelines: Vec<(wgpu::RenderPipeline, wgpu::RenderPipeline)>,
    rgba_pipeline: wgpu::RenderPipeline,
    yuv_layout: wgpu::BindGroupLayout,
    rgba_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    present_pipeline: wgpu::RenderPipeline,
    present_layout: wgpu::BindGroupLayout,
    composed: Option<Composed>,
    blur: BlurEngine,
    layers: HashMap<String, LayerTextures>,
    /// Masques (0.6) : groupe 1 des pipelines de calque et du placement.
    mask_layout: wgpu::BindGroupLayout,
    mask_sampler: wgpu::Sampler,
    /// Texture blanche 1 × 1 : un calque sans masque.
    no_mask: wgpu::BindGroup,
    masks: HashMap<String, MaskTexture>,
    /// Mélange d'images (0.6.5) : groupes (calque, aplati) des calques qui mélangent, par clé,
    /// refaits à chaque `draw`.
    blend_groups: HashMap<String, (wgpu::BindGroup, wgpu::BindGroup)>,
    /// Le GPU sait échantillonner des textures 16 bits normalisées (affichage du P010).
    supports_16bit: bool,
    /// Zéro-copie (0.3) : cache de textures Metal, créé à la première image VideoToolbox.
    /// `Some(None)` : indisponible (device hors Metal), on ne réessaie pas.
    #[cfg(target_os = "macos")]
    metal_cache: Option<Option<crate::macos_surface::MetalTextureCache>>,
}

impl Compositor {
    /// `output_format` : format de la cible de la passe finale (surface ou texture d'export).
    /// `Device` et `Queue` sont des poignées partagées (cloner ne copie rien sur le GPU).
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        output_format: wgpu::TextureFormat,
        supports_16bit: bool,
    ) -> Compositor {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("composite"),
            source: wgpu::ShaderSource::Wgsl(include_str!("composite.wgsl").into()),
        });

        let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let sampler_entry = wgpu::BindGroupLayoutEntry {
            binding: 2,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        };
        let uniform_entry = wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let yuv_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("yuv"),
            entries: &[
                texture_entry(0),
                texture_entry(1),
                sampler_entry,
                uniform_entry,
                // Mélange d'images (0.6.5) : plans de l'image suivante.
                texture_entry(5),
                texture_entry(6),
            ],
        });
        let rgba_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rgba"),
            entries: &[sampler_entry, uniform_entry, texture_entry(4)],
        });
        // Masques (0.6) : groupe 1, la texture d'alpha du calque et son échantillonneur.
        let mask_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mask"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        // Les deux pipelines ne diffèrent que par l'entrée du fragment shader et ses textures.
        let make_pipeline =
            |label, layout: &wgpu::BindGroupLayout, fragment, blend: wgpu::BlendState| {
                let pipeline_layout =
                    device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                        label: Some(label),
                        bind_group_layouts: &[Some(layout), Some(&mask_layout)],
                        immediate_size: 0,
                    });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: wgpu::PrimitiveState {
                        topology: wgpu::PrimitiveTopology::TriangleStrip,
                        ..Default::default()
                    },
                    depth_stencil: None,
                    multisample: wgpu::MultisampleState::default(),
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        // Les calques sont mélangés dans la texture intermédiaire linéaire.
                        targets: &[Some(wgpu::ColorTargetState {
                            format: COMPOSE_FORMAT,
                            // Le shader sort des couleurs prémultipliées par l'alpha.
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        let normal = wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING;
        let yuv_pipeline = make_pipeline("yuv", &yuv_layout, "fs_yuv", normal);
        let rgba_pipeline = make_pipeline("rgba", &rgba_layout, "fs_rgba", normal);
        let blend_pipelines = LayerBlend::MIXED
            .iter()
            .map(|mode| {
                (
                    make_pipeline("yuv blend", &yuv_layout, "fs_yuv", mode.state()),
                    make_pipeline("rgba blend", &rgba_layout, "fs_rgba", mode.state()),
                )
            })
            .collect();

        // Passe finale : texture linéaire → cible (encodage sRGB dans le shader).
        let present_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("present"),
            entries: &[
                texture_entry(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let present_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("present"),
                bind_group_layouts: &[Some(&present_layout)],
                immediate_size: 0,
            });
        let present_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("present"),
            layout: Some(&present_pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_present"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: output_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("layers"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // Bords répétés (`ClampToEdge`, par défaut) : la marge d'un calque aplati prend le bord du masque.
        let mask_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mask"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Compositor {
            device: device.clone(),
            queue: queue.clone(),
            yuv_pipeline,
            blend_pipelines,
            rgba_pipeline,
            yuv_layout,
            rgba_layout,
            sampler,
            present_pipeline,
            present_layout,
            composed: None,
            blur: BlurEngine::new(device, queue, COMPOSE_FORMAT, &mask_layout),
            layers: HashMap::new(),
            no_mask: white_mask(device, queue, &mask_layout, &mask_sampler),
            mask_layout,
            mask_sampler,
            masks: HashMap::new(),
            blend_groups: HashMap::new(),
            supports_16bit,
            #[cfg(target_os = "macos")]
            metal_cache: None,
        }
    }

    /// Vrai si les vidéos 10 bits peuvent être affichées sans conversion en 8 bits.
    pub fn supports_10bit(&self) -> bool {
        self.supports_16bit
    }

    /// Envoie au GPU la frame d'un calque vidéo. Elle sera dessinée au prochain `draw`.
    /// `rotation_degrees` : rotation horaire d'affichage (0, 90, 180, 270).
    pub fn upload_yuv(
        &mut self,
        key: &str,
        frame: &YuvFrame<'_>,
        color: YuvColor,
        rotation_degrees: i32,
    ) {
        // Sans textures 16 bits, impossible d'afficher du P010 : on ignore la frame (le
        // décodeur est configuré pour ne pas en produire dans ce cas).
        if frame.ten_bit && !self.supports_16bit {
            return;
        }
        let reusable = self.layers.get(key).is_some_and(|l| {
            matches!(l.planes, Planes::Yuv { ten_bit, imported: false, .. } if ten_bit == frame.ten_bit)
                && (l.width, l.height) == (frame.width, frame.height)
        });
        if !reusable {
            let layer = self.create_yuv_layer(frame.width, frame.height, frame.ten_bit);
            self.layers.insert(key.to_owned(), layer);
        }
        let Some(layer) = self.layers.get_mut(key) else {
            return;
        };
        layer.color = color;
        layer.rotation_quarters = (rotation_degrees.rem_euclid(360) / 90) as u32;
        if let Planes::Yuv { y, uv, .. } = &layer.planes {
            let bytes = if frame.ten_bit { 2 } else { 1 };
            let (uv_width, uv_height) = (frame.width.div_ceil(2), frame.height.div_ceil(2));
            write_plane(&self.queue, y, frame.y, frame.width, frame.height, bytes);
            write_plane(&self.queue, uv, frame.uv, uv_width, uv_height, 2 * bytes);
        }
    }

    /// Zéro-copie (0.3, macOS) : le calque vidéo lit directement l'image VideoToolbox (4:2:0
    /// biplanaire, 8 bits ou 10 bits si `ten_bit`), sans copie CPU ni `write_texture`. Le
    /// shader, la matrice, la plage, le HDR et la rotation sont ceux d'`upload_yuv`. Renvoie
    /// `false` si l'image ne peut pas être lue ainsi : l'appelant passe alors par `upload_yuv`.
    #[cfg(target_os = "macos")]
    pub fn upload_pixel_buffer(
        &mut self,
        key: &str,
        buffer: &objc2_core_video::CVPixelBuffer,
        ten_bit: bool,
        color: YuvColor,
        rotation_degrees: i32,
    ) -> bool {
        if ten_bit && !self.supports_16bit {
            return false;
        }
        let device = self.device.clone();
        let cache = self
            .metal_cache
            .get_or_insert_with(|| crate::macos_surface::MetalTextureCache::new(&device));
        let Some(cache) = cache else {
            return false;
        };
        let Some((y, uv)) = cache.import(&device, buffer, ten_bit) else {
            return false;
        };
        self.set_yuv_textures(key, y, uv, ten_bit, color, rotation_degrees);
        true
    }

    /// Pose des textures Y et UV empruntées (zéro-copie) sur un calque. Les tampons de
    /// paramètres du calque sont gardés, seuls les groupes de liaison sont refaits.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    fn set_yuv_textures(
        &mut self,
        key: &str,
        y: wgpu::Texture,
        uv: wgpu::Texture,
        ten_bit: bool,
        color: YuvColor,
        rotation_degrees: i32,
    ) {
        let (width, height) = (y.width(), y.height());
        let previous = self.layers.remove(key);
        let mut layer = match previous {
            Some(old) if matches!(old.planes, Planes::Yuv { .. }) => {
                let (y_view, uv_view) = (view_of(&y), view_of(&uv));
                LayerTextures {
                    width,
                    height,
                    bind_group: self.bind_yuv((&y_view, &uv_view), None, &old.uniform),
                    flat_bind_group: self.bind_yuv((&y_view, &uv_view), None, &old.flat_uniform),
                    planes: Planes::Yuv {
                        ten_bit,
                        imported: true,
                        y,
                        uv,
                    },
                    ..old
                }
            }
            _ => self.yuv_layer_with(width, height, ten_bit, true, y, uv),
        };
        layer.color = color;
        layer.rotation_quarters = (rotation_degrees.rem_euclid(360) / 90) as u32;
        self.layers.insert(key.to_owned(), layer);
    }

    /// Envoie au GPU une image RGBA 8 bits (alpha non prémultiplié), pour les images fixes.
    pub fn upload_rgba(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        self.upload_rgba_with(key, width, height, rgba, false);
    }

    /// Envoie au GPU une image RGBA 8 bits à alpha PRÉMULTIPLIÉ (texte, V3). Filtrer
    /// une image prémultipliée évite les liserés sombres au bord des lettres agrandies.
    pub fn upload_rgba_premultiplied(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        self.upload_rgba_with(key, width, height, rgba, true);
    }

    fn upload_rgba_with(
        &mut self,
        key: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        premultiplied: bool,
    ) {
        // Une image vide, plus grande que ce que le GPU accepte ou plus courte que sa taille
        // annoncée ferait échouer (ou paniquer) wgpu : elle n'est simplement pas affichée.
        let max_side = self.device.limits().max_texture_dimension_2d;
        let expected = width as usize * height as usize * 4;
        if width == 0 || height == 0 || width.max(height) > max_side || rgba.len() < expected {
            tracing::warn!(
                key,
                width,
                height,
                "image ignorée : taille invalide pour le GPU"
            );
            return;
        }
        let reusable = self.layers.get(key).is_some_and(|l| {
            matches!(l.planes, Planes::Rgba(_)) && (l.width, l.height) == (width, height)
        });
        if !reusable {
            let layer = self.create_rgba_layer(width, height);
            self.layers.insert(key.to_owned(), layer);
        }
        if let Some(layer) = self.layers.get_mut(key) {
            layer.premultiplied = premultiplied;
            if let Planes::Rgba(texture) = &layer.planes {
                write_plane(&self.queue, texture, rgba, width, height, 4);
            }
        }
    }

    /// Envoie l'image d'alpha des masques d'un calque (0.6), un octet par pixel, qui couvre le
    /// calque entier. Utilisée par un `LayerDraw` de même `key` avec `mask: true`.
    pub fn upload_mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
        let max_side = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width.max(height) > max_side {
            return;
        }
        if alpha.len() < width as usize * height as usize {
            return;
        }
        let reusable = self
            .masks
            .get(key)
            .is_some_and(|m| (m.width, m.height) == (width, height));
        if !reusable {
            let texture = self.make_texture("mask", wgpu::TextureFormat::R8Unorm, width, height);
            let bind_group = mask_bind_group(
                &self.device,
                &self.mask_layout,
                &texture,
                &self.mask_sampler,
            );
            self.masks.insert(
                key.to_owned(),
                MaskTexture {
                    width,
                    height,
                    texture,
                    bind_group,
                },
            );
        }
        if let Some(mask) = self.masks.get(key) {
            write_plane(&self.queue, &mask.texture, alpha, width, height, 1);
        }
    }

    /// Vrai si le calque a déjà une image de masques sur le GPU.
    pub fn has_mask(&self, key: &str) -> bool {
        self.masks.contains_key(key)
    }

    /// Groupe 1 d'un calque : son masque, ou le blanc sans masque.
    fn mask_of(&self, draw: &LayerDraw) -> &wgpu::BindGroup {
        match self.masks.get(&draw.key).filter(|_| draw.mask) {
            Some(mask) => &mask.bind_group,
            None => &self.no_mask,
        }
    }

    /// Vrai si le calque a déjà une image sur le GPU.
    pub fn has_layer(&self, key: &str) -> bool {
        self.layers.contains_key(key)
    }

    /// Libère les calques qui ne servent plus (clips sortis de la plage de lecture). L'image
    /// suivante d'un calque (mélange d'images) suit son calque.
    pub fn retain_layers(&mut self, keep: impl Fn(&str) -> bool) {
        self.layers.retain(|key, _| keep(base_layer_key(key)));
        self.masks.retain(|key, _| keep(key));
    }

    /// Libère l'image d'un seul calque (l'image suivante d'un calque qui ne mélange plus).
    pub fn remove_layer(&mut self, key: &str) {
        self.layers.remove(key);
    }

    pub fn clear_layers(&mut self) {
        self.layers.clear();
        self.masks.clear();
    }

    /// Calcule les paramètres de chaque calque (écrits dans leurs tampons, appliqués au
    /// `submit`) et le plan de flou des calques qui en ont.
    fn write_layer_uniforms(
        &self,
        frame: &Frame,
        layers: &[LayerDraw],
        visible: bool,
    ) -> Vec<Option<BlurPlan>> {
        let mut plans: Vec<Option<BlurPlan>> = Vec::with_capacity(layers.len());
        for draw in layers {
            let layer = self.layers.get(&draw.key).filter(|_| !draw.adjustment);
            let Some(layer) = layer else {
                plans.push(None);
                continue;
            };
            // Mélange d'images (0.6.5) : poids de l'image suivante, 0 = image seule.
            let blend = self.blend_weight(draw).unwrap_or(0.0);
            let placed = match draw.pixel_size {
                Some(size) => layer_matrix_pixels(frame.canvas, size, &draw.placement),
                None => layer_matrix(frame.canvas, draw.source_size, &draw.placement),
            };
            let mut m = scale_frame(placed, frame.frame_scale);
            // Plan de travail : le cadre n'est pas centré dans la texture composée.
            m[3][0] += frame.frame_offset[0];
            m[3][1] += frame.frame_offset[1];
            let matrix = match layer.color.matrix {
                Matrix::Bt709 => 0.0,
                Matrix::Bt601 => 1.0,
                Matrix::Bt2020 => 2.0,
            };
            let transfer = match layer.color.transfer {
                TransferFn::Sdr => 0.0,
                TransferFn::Pq => 1.0,
                TransferFn::Hlg => 2.0,
            };
            // Taille du calque dans son propre repère (pixels de la source, ou pixels de
            // séquence pour un dessin) et ajustement au cadre.
            let (size, fit) = match draw.pixel_size {
                Some(px) => ((px[0].max(1e-3), px[1].max(1e-3)), 1.0),
                None => {
                    let (sw, sh) = (
                        draw.source_size.0.max(1) as f32,
                        draw.source_size.1.max(1) as f32,
                    );
                    let fit =
                        (frame.canvas.0.max(1) as f32 / sw).min(frame.canvas.1.max(1) as f32 / sh);
                    ((sw, sh), fit)
                }
            };
            let look = &draw.look;
            let [l, t, r, b] = look.crop;
            let visible_size = (
                (1.0 - l - r).max(0.0) * size.0,
                (1.0 - t - b).max(0.0) * size.1,
            );
            let radius =
                look.corner_radius.clamp(0.0, 1.0) * visible_size.0.min(visible_size.1) / 2.0;
            let linear = |c: [f32; 4]| {
                [
                    srgb_to_linear(c[0]),
                    srgb_to_linear(c[1]),
                    srgb_to_linear(c[2]),
                    c[3],
                ]
            };
            // Rogner au cadre (0.6-G) : nombre de zones, puis par zone point du calque → repère
            // du groupe (2 lignes), rayon, demi-côtés.
            // Plan de travail : un calque en transition est rogné au cadre de la composition (zone
            // centrée sur l'origine, dans le repère final : `to_box` = le parent du calque).
            let mut boxes = look.clip_boxes.clone();
            if frame.outside.is_some() && look.in_transition && boxes.len() < MAX_CLIP_BOXES {
                boxes.push(ClipBox {
                    half: [frame.canvas.0 as f32 / 2.0, frame.canvas.1 as f32 / 2.0],
                    radius: 0.0,
                    to_box: draw.placement.parent,
                });
            }
            let clip_floats = clip_box_floats(&boxes, size, fit, &draw.placement);
            // La matrice (16 floats, par colonnes), puis les vec4 de `struct Layer`.
            let base: Vec<f32> = m.iter().flatten().copied().collect();
            let params =
                |matrix_floats: &[f32], opacity: f32, tint_in: [f32; 4], quad: [f32; 4]| {
                    let mut floats = matrix_floats.to_vec();
                    floats.extend([
                        opacity.clamp(0.0, 1.0),
                        f32::from(u8::from(layer.color.full_range)),
                        matrix,
                        transfer,
                        layer.rotation_quarters as f32,
                        f32::from(u8::from(layer.premultiplied)),
                        blend,
                        0.0,
                    ]);
                    floats.extend(look.crop);
                    floats.extend([radius, size.0, size.1, 0.0]);
                    let tint = linear(tint_in);
                    floats.extend([tint[0], tint[1], tint[2], tint_in[3].clamp(0.0, 1.0)]);
                    floats.extend(quad);
                    floats.extend(&clip_floats);
                    // Les floats sont copiés octet par octet dans le tampon du GPU.
                    floats
                        .iter()
                        .flat_map(|f| f.to_ne_bytes())
                        .collect::<Vec<u8>>()
                };
            self.queue.write_buffer(
                &layer.uniform,
                0,
                &params(&base, draw.opacity, look.tint, [0.0; 4]),
            );

            // Calque flouté : taille de la texture = taille de base du calque dans la
            // composition, plus une marge transparente pour les calques graphiques (le flou
            // déborde) ; un média n'a pas de marge (le flou ne doit pas assombrir ses bords).
            if (draw.blur <= 0.0 && draw.effects.is_empty()) || !visible {
                plans.push(None);
                continue;
            }
            let base_seq = (size.0 * fit, size.1 * fit);
            // Aplati à sa taille AFFICHÉE (hotfix 2026-11-29) : à sa taille de base, un calque
            // agrandi (zoom, parent) était agrandi après coup, flou et moins net, puis redevenait net
            // d'un coup quand l'effet passait à zéro (dessin direct). Jamais plus petit que la taille
            // de base, jamais plus de `MAX_BLUR_SIZE`. Toutes les distances suivent `ratio`.
            let p = &draw.placement;
            let shown =
                (p.scale * p.scale_xy[0].abs().max(p.scale_xy[1].abs()) * p.parent.scale).abs();
            let ratio_base =
                frame.compose.0 as f32 / frame.canvas.0.max(1) as f32 * frame.frame_scale[0];
            let largest = base_seq.0.max(base_seq.1) * ratio_base;
            let up = shown
                .max(1.0)
                .min(MAX_BLUR_SIZE as f32 / largest.max(1.0))
                .max(1.0);
            let ratio = ratio_base * up;
            let base_px = (
                ((base_seq.0 * ratio).round() as u32).clamp(1, MAX_BLUR_SIZE),
                ((base_seq.1 * ratio).round() as u32).clamp(1, MAX_BLUR_SIZE),
            );
            // Un média n'a de marge que pour un effet qui dessine hors de son cadre (coins, flou
            // aux bords transparents).
            let margin_px =
                if draw.pixel_size.is_some() || crate::effects::needs_margin(&draw.effects) {
                    let room = (MAX_BLUR_SIZE - base_px.0.max(base_px.1)) / 2;
                    (((spread(draw.blur) + crate::effects::spread(&draw.effects, fit)) * ratio)
                        .ceil() as u32)
                        .min(MAX_MARGIN)
                        .min(room)
                } else {
                    0
                };
            let tex = (base_px.0 + 2 * margin_px, base_px.1 + 2 * margin_px);
            let geo = LayerGeo {
                size: tex,
                ratio,
                source: [
                    margin_px as f32,
                    margin_px as f32,
                    base_px.0 as f32,
                    base_px.1 as f32,
                ],
                source_scale: fit * ratio,
            };
            let mut passes = crate::effects::plan(&draw.effects, &geo);
            passes.extend(plan(draw.blur, &geo));
            if passes.is_empty() {
                plans.push(None);
                continue;
            }
            let margin = [
                margin_px as f32 / base_px.0 as f32,
                margin_px as f32 / base_px.1 as f32,
            ];
            // Matrice qui envoie le quad (marge comprise) sur toute la texture d'effet.
            let (ax, ay) = (2.0 / (1.0 + 2.0 * margin[0]), 2.0 / (1.0 + 2.0 * margin[1]));
            let flat: [f32; 16] = [
                ax,
                0.0,
                0.0,
                0.0, //
                0.0,
                -ay,
                0.0,
                0.0, //
                0.0,
                0.0,
                1.0,
                0.0, //
                ax * margin[0] - 1.0,
                1.0 - ay * margin[1],
                0.0,
                1.0,
            ];
            self.queue.write_buffer(
                &layer.flat_uniform,
                0,
                &params(&flat, 1.0, [0.0; 4], [margin[0], margin[1], 0.0, 0.0]),
            );
            let tint = linear(look.tint);
            plans.push(Some(BlurPlan {
                size: tex,
                geo,
                passes,
                margin,
                matrix: base,
                tint: [tint[0], tint[1], tint[2], look.tint[3].clamp(0.0, 1.0)],
                opacity: draw.opacity.clamp(0.0, 1.0),
            }));
        }
        plans
    }

    /// Passes de flou des calques concernés : calque aplati, puis flou. Renvoie, par
    /// calque, le groupe de liaison qui place le résultat dans la composition.
    fn run_blur(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        layers: &[LayerDraw],
        plans: &[Option<BlurPlan>],
    ) -> Vec<Option<wgpu::BindGroup>> {
        let mut places: Vec<Option<wgpu::BindGroup>> = Vec::with_capacity(layers.len());
        for (draw, plan) in layers.iter().zip(plans) {
            let (Some(plan), Some(layer)) = (plan, self.layers.get(&draw.key)) else {
                places.push(None);
                continue;
            };
            self.blur.ensure_place();
            self.blur.ensure_targets(&draw.key, plan.size);
            {
                let Some(view) = self.blur.view(&draw.key, 0) else {
                    places.push(None);
                    continue;
                };
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("blur flatten"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(match layer.planes {
                    Planes::Yuv { .. } => &self.yuv_pipeline,
                    Planes::Rgba(_) => &self.rgba_pipeline,
                });
                let flat = self.blend_groups.get(&draw.key).map(|g| &g.1);
                pass.set_bind_group(0, flat.unwrap_or(&layer.flat_bind_group), &[]);
                // Masques (0.6) appliqués à l'aplatissement : avant les effets, comme un calque
                // masqué puis flouté. Le placement qui suit n'en a plus.
                pass.set_bind_group(1, self.mask_of(draw), &[]);
                pass.draw(0..4, 0..1);
            }
            let result = self
                .blur
                .run_passes(encoder, &draw.key, &plan.geo, &plan.passes);
            places.push(self.blur.place_bind_group(
                &draw.key,
                result,
                &plan.matrix,
                plan.tint,
                plan.opacity,
                plan.margin,
            ));
        }
        places
    }

    /// Calques d'effets (0.6-F) : les passes de chacun, sur toute la composition. `None` pour
    /// un autre calque, ou un calque d'effets qui ne change rien.
    fn adjustment_plans(
        &self,
        frame: &Frame,
        layers: &[LayerDraw],
        visible: bool,
    ) -> Vec<Option<AdjustPlan>> {
        layers
            .iter()
            .map(|draw| {
                if !draw.adjustment || !visible {
                    return None;
                }
                // Pixels de la composition par pixel de séquence, comme pour un calque.
                let ratio =
                    frame.compose.0 as f32 / frame.canvas.0.max(1) as f32 * frame.frame_scale[0];
                let geo = LayerGeo {
                    size: frame.compose,
                    ratio,
                    source: [0.0, 0.0, frame.compose.0 as f32, frame.compose.1 as f32],
                    source_scale: ratio,
                };
                let mut passes = crate::effects::plan(&draw.effects, &geo);
                // Puis le mouvement (tremblement, position) : comme un calque est placé APRÈS
                // ses effets.
                passes.extend(crate::effects::plan_motion(&draw.placement, &geo));
                (!passes.is_empty()).then(|| AdjustPlan {
                    geo,
                    passes,
                    opacity: draw.opacity.clamp(0.0, 1.0),
                })
            })
            .collect()
    }

    /// Applique un calque d'effets à la composition : copie de l'image composée, passes, puis
    /// mélange par-dessus selon l'opacité (l'image d'origine reste dessous).
    fn apply_adjustment(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        composed: (&wgpu::Texture, &wgpu::TextureView),
        draw: &LayerDraw,
        plan: &AdjustPlan,
    ) {
        let key = draw.key.as_str();
        // Masques (0.6) : le mélange est dosé par leur couverture, en plus de l'opacité.
        let mask = self.mask_of(draw).clone();
        self.blur.ensure_place();
        self.blur.ensure_targets(key, plan.geo.size);
        let Some(copy) = self.blur.texture(key, 0) else {
            return;
        };
        encoder.copy_texture_to_texture(
            composed.0.as_image_copy(),
            copy.as_image_copy(),
            wgpu::Extent3d {
                width: plan.geo.size.0,
                height: plan.geo.size.1,
                depth_or_array_layers: 1,
            },
        );
        let result = self.blur.run_passes(encoder, key, &plan.geo, &plan.passes);
        let (Some(bind_group), Some(pipeline)) = (
            self.blur
                .place_bind_group(key, result, &FULL_FRAME, [0.0; 4], plan.opacity, [0.0; 2]),
            self.blur.place_pipeline(None),
        ) else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("effect layer"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: composed.1,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.set_bind_group(1, &mask, &[]);
        pass.draw(0..4, 0..1);
    }

    /// Composition des calques en lumière linéaire dans `view`, sur fond noir opaque. Un
    /// calque d'effets (0.6-F) coupe la composition en deux : tout ce qui est déjà composé
    /// passe dans ses effets, puis la suite est dessinée par-dessus.
    fn compose_layers(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        composed: (&wgpu::Texture, &wgpu::TextureView),
        layers: &[LayerDraw],
        places: &[Option<wgpu::BindGroup>],
        adjustments: &[Option<AdjustPlan>],
        clear: wgpu::Color,
    ) {
        let mut start = 0;
        for (i, adjustment) in adjustments.iter().enumerate() {
            if let Some(plan) = adjustment {
                self.compose_pass(encoder, composed.1, layers, places, start..i, clear);
                self.apply_adjustment(encoder, composed, &layers[i], plan);
                start = i + 1;
            }
        }
        self.compose_pass(
            encoder,
            composed.1,
            layers,
            places,
            start..layers.len(),
            clear,
        );
    }

    /// Dessine les calques `range` dans `view` : la première tranche (qui part de 0) efface en
    /// noir opaque, les suivantes dessinent par-dessus. `places` : calques floutés (None partout
    /// = les flous sont ignorés).
    fn compose_pass(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        layers: &[LayerDraw],
        places: &[Option<wgpu::BindGroup>],
        range: std::ops::Range<usize>,
        clear: wgpu::Color,
    ) {
        let load = if range.start == 0 {
            wgpu::LoadOp::Clear(clear)
        } else {
            wgpu::LoadOp::Load
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("compose"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        for i in range {
            let Some(draw) = layers.get(i).filter(|d| !d.adjustment) else {
                continue;
            };
            let Some(layer) = self.layers.get(&draw.key) else {
                continue;
            };
            let mixed = draw.look.blend.index();
            let pipeline = match (&layer.planes, mixed) {
                (Planes::Yuv { .. }, None) => &self.yuv_pipeline,
                (Planes::Rgba(_), None) => &self.rgba_pipeline,
                (Planes::Yuv { .. }, Some(m)) => &self.blend_pipelines[m].0,
                (Planes::Rgba(_), Some(m)) => &self.blend_pipelines[m].1,
            };
            let place = places.get(i).and_then(Option::as_ref);
            if let (Some(bind_group), Some(place_pipeline)) =
                (place, self.blur.place_pipeline(mixed))
            {
                pass.set_pipeline(place_pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.set_bind_group(1, &self.no_mask, &[]);
            } else {
                pass.set_pipeline(pipeline);
                let blended = self.blend_groups.get(&draw.key).map(|g| &g.0);
                pass.set_bind_group(0, blended.unwrap_or(&layer.bind_group), &[]);
                pass.set_bind_group(1, self.mask_of(draw), &[]);
            }
            pass.draw(0..4, 0..1);
        }
    }

    /// Ajoute à `encoder` les passes : flou des calques concernés, composition de
    /// `layers` (du dessous vers le dessus, un calque sans image est ignoré), puis dessin dans
    /// `target` (effacé en noir).
    pub fn draw(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        frame: &Frame,
        layers: &[LayerDraw],
    ) {
        let _span =
            tracing::trace_span!("compositor.draw", w = frame.compose.0, h = frame.compose.1)
                .entered();
        let visible = !frame.viewport.is_empty() && frame.compose.0 > 0 && frame.compose.1 > 0;
        let plans = self.write_layer_uniforms(frame, layers, visible);
        self.blend_groups = self.make_blend_groups(layers);
        if visible
            && self
                .composed
                .as_ref()
                .is_none_or(|c| (c.width, c.height) != frame.compose)
        {
            self.composed = Some(self.create_composed(frame.compose.0, frame.compose.1));
        }
        let adjustments = self.adjustment_plans(frame, layers, visible);
        // Textures de flou : seulement pour les calques qui en ont encore.
        self.blur.retain_targets(|key| {
            layers
                .iter()
                .zip(plans.iter().zip(&adjustments))
                .any(|(draw, (plan, adjust))| {
                    (plan.is_some() || adjust.is_some()) && draw.key == key
                })
        });
        let has_blur = plans.iter().any(Option::is_some);

        // 0. Flou : chaque calque concerné est aplati puis flouté.
        let places = if visible && has_blur {
            let _span = tracing::trace_span!("compositor.blur").entered();
            self.run_blur(encoder, layers, &plans)
        } else {
            Vec::new()
        };
        // 1. Composition des calques en lumière linéaire, sur fond noir opaque.
        // Poignées partagées (cloner ne copie rien sur le GPU) : `compose_layers` emprunte `self`.
        let target_textures = self
            .composed
            .as_ref()
            .filter(|_| visible)
            .map(|c| (c.texture.clone(), c.view.clone()));
        if let Some((texture, view)) = target_textures {
            let _span = tracing::trace_span!("compositor.compose").entered();
            // Plan de travail : le fond est transparent, la passe finale noircit le cadre seul.
            let clear = if frame.outside.is_some() {
                wgpu::Color::TRANSPARENT
            } else {
                wgpu::Color::BLACK
            };
            self.compose_layers(
                encoder,
                (&texture, &view),
                layers,
                &places,
                &adjustments,
                clear,
            );
        }

        // 2. Cible : fond partout, puis le cadre composé (encodé en sRGB) dans son rectangle.
        let [r, g, b] = frame.background;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("present"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        let Some(composed) = self.composed.as_ref().filter(|_| visible) else {
            return;
        };
        let v = frame.viewport;
        pass.set_viewport(v.x, v.y, v.width, v.height, 0.0, 1.0);
        self.queue
            .write_buffer(&composed.present, 0, &frame.present_bytes());
        pass.set_pipeline(&self.present_pipeline);
        pass.set_bind_group(0, &composed.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }

    fn make_texture(
        &self,
        label: &str,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
    ) -> wgpu::Texture {
        self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
    }

    fn create_composed(&self, width: u32, height: u32) -> Composed {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("composed"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: COMPOSE_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let present = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("present"),
            size: PRESENT_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("present"),
            layout: &self.present_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: present.as_entire_binding(),
                },
            ],
        });
        Composed {
            width,
            height,
            texture,
            view,
            bind_group,
            present,
        }
    }

    fn make_uniform(&self) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("layer"),
            size: LAYER_UNIFORM_SIZE,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn create_yuv_layer(&self, width: u32, height: u32, ten_bit: bool) -> LayerTextures {
        let (y_format, uv_format) = if ten_bit {
            (
                wgpu::TextureFormat::R16Unorm,
                wgpu::TextureFormat::Rg16Unorm,
            )
        } else {
            (wgpu::TextureFormat::R8Unorm, wgpu::TextureFormat::Rg8Unorm)
        };
        let y = self.make_texture("y", y_format, width, height);
        let uv = self.make_texture("uv", uv_format, width.div_ceil(2), height.div_ceil(2));
        self.yuv_layer_with(width, height, ten_bit, false, y, uv)
    }

    /// Groupe de liaison d'un calque YUV : ses deux plans, ceux de l'image suivante (mélange
    /// d'images ; sans elle, les mêmes plans, que le shader ne lit pas) et un jeu de paramètres.
    fn bind_yuv(
        &self,
        (y_view, uv_view): (&wgpu::TextureView, &wgpu::TextureView),
        next: Option<(&wgpu::TextureView, &wgpu::TextureView)>,
        uniform: &wgpu::Buffer,
    ) -> wgpu::BindGroup {
        let (next_y, next_uv) = next.unwrap_or((y_view, uv_view));
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yuv"),
            layout: &self.yuv_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(y_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(uv_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(next_y),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(next_uv),
                },
            ],
        })
    }

    /// Plans Y et UV d'un calque vidéo (`None` pour une image RGBA).
    fn yuv_views(&self, key: &str) -> Option<(wgpu::TextureView, wgpu::TextureView, (u32, u32))> {
        match &self.layers.get(key)?.planes {
            Planes::Yuv { y, uv, .. } => Some((view_of(y), view_of(uv), (y.width(), y.height()))),
            Planes::Rgba(_) => None,
        }
    }

    /// Mélange d'images (0.6.5) : poids de l'image suivante si le calque et son image suivante
    /// sont deux vidéos YUV de même taille, sinon `None` (l'image seule est dessinée).
    fn blend_weight(&self, draw: &LayerDraw) -> Option<f32> {
        let weight = draw.blend?.clamp(0.0, 1.0);
        let (_, _, size) = self.yuv_views(&draw.key)?;
        let (_, _, next_size) = self.yuv_views(&next_layer_key(&draw.key))?;
        (weight > 0.0 && size == next_size).then_some(weight)
    }

    /// Groupes de liaison (calque, aplati) qui lisent l'image du calque ET son image suivante,
    /// refaits à chaque image : les textures d'une image importée (zéro-copie) changent à chaque
    /// envoi.
    fn make_blend_groups(
        &self,
        layers: &[LayerDraw],
    ) -> HashMap<String, (wgpu::BindGroup, wgpu::BindGroup)> {
        let mut groups = HashMap::new();
        for draw in layers {
            if draw.adjustment || self.blend_weight(draw).is_none() {
                continue;
            }
            let (Some(layer), Some((y, uv, _)), Some((next_y, next_uv, _))) = (
                self.layers.get(&draw.key),
                self.yuv_views(&draw.key),
                self.yuv_views(&next_layer_key(&draw.key)),
            ) else {
                continue;
            };
            let next = Some((&next_y, &next_uv));
            let bind_group = self.bind_yuv((&y, &uv), next, &layer.uniform);
            let flat_bind_group = self.bind_yuv((&y, &uv), next, &layer.flat_uniform);
            groups.insert(draw.key.clone(), (bind_group, flat_bind_group));
        }
        groups
    }

    fn yuv_layer_with(
        &self,
        width: u32,
        height: u32,
        ten_bit: bool,
        imported: bool,
        y: wgpu::Texture,
        uv: wgpu::Texture,
    ) -> LayerTextures {
        let (y_view, uv_view) = (view_of(&y), view_of(&uv));
        // Deux jeux de paramètres (calque, aplati) sur les mêmes textures.
        let uniform = self.make_uniform();
        let bind_group = self.bind_yuv((&y_view, &uv_view), None, &uniform);
        let flat_uniform = self.make_uniform();
        let flat_bind_group = self.bind_yuv((&y_view, &uv_view), None, &flat_uniform);
        LayerTextures {
            width,
            height,
            planes: Planes::Yuv {
                ten_bit,
                imported,
                y,
                uv,
            },
            color: YuvColor::default(),
            rotation_quarters: 0,
            premultiplied: false,
            uniform,
            bind_group,
            flat_uniform,
            flat_bind_group,
        }
    }

    fn create_rgba_layer(&self, width: u32, height: u32) -> LayerTextures {
        let texture = self.make_texture("rgba", wgpu::TextureFormat::Rgba8Unorm, width, height);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind = |uniform: &wgpu::Buffer| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rgba"),
                layout: &self.rgba_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            })
        };
        let uniform = self.make_uniform();
        let bind_group = bind(&uniform);
        let flat_uniform = self.make_uniform();
        let flat_bind_group = bind(&flat_uniform);
        LayerTextures {
            width,
            height,
            planes: Planes::Rgba(texture),
            color: YuvColor::default(),
            rotation_quarters: 0,
            premultiplied: false,
            uniform,
            bind_group,
            flat_uniform,
            flat_bind_group,
        }
    }
}

fn view_of(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// Copie un plan (lignes compactes) dans une texture.
fn mask_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    texture: &wgpu::Texture,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("mask"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view_of(texture)),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    })
}

/// Masque d'un calque qui n'en a pas : une texture blanche 1 × 1 (tout visible).
fn white_mask(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("no mask"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    write_plane(queue, &texture, &[255], 1, 1, 1);
    mask_bind_group(device, layout, &texture, sampler)
}

fn write_plane(
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    data: &[u8],
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
) {
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        data,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * bytes_per_pixel),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

#[cfg(test)]
mod tests {
    /// Le shader est compilé et validé comme le ferait wgpu, sans GPU : une erreur WGSL
    /// fait échouer `just test` au lieu de faire planter l'app au lancement.
    #[test]
    fn the_composite_shader_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(include_str!("composite.wgsl"))
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(include_str!("composite.wgsl"))));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("shader invalide : {e:?}"));
    }
}
