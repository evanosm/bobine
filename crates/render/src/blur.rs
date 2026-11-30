//! Flou gaussien d'un calque (transition Flou) : le calque est aplati dans une texture, floué
//! en deux passes 1D (horizontale puis verticale), puis placé dans la composition.
//!
//! Rien n'est créé tant qu'aucun calque n'est flouté : shaders, pipelines et textures sont
//! construits au premier besoin (la RAM au repos ne bouge pas).

use std::collections::HashMap;

/// Géométrie de la texture d'un calque, pour convertir les distances.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LayerGeo {
    pub size: (u32, u32),
    /// Pixels de texture par pixel de séquence.
    pub ratio: f32,
    /// Où est l'image d'origine dans la texture (x, y, largeur, hauteur en pixels de texture) :
    /// toute la texture, sauf la marge d'un calque qui en a une.
    pub source: [f32; 4],
    /// Pixels de texture par pixel de la SOURCE (réglages du coin : pixels de la source).
    pub source_scale: f32,
}

/// Une passe GPU (distances en pixels de texture).
#[derive(Debug, Clone, Copy)]
pub(crate) enum PassSpec {
    /// Flou gaussien 1D : direction, écart type et prises.
    Blur {
        direction: (f32, f32),
        sigma: f32,
        step: f32,
        half_taps: f32,
    },
    /// Effet « par pixel » de effects.wgsl (0.5) et ses valeurs.
    Pixel {
        shader: PixelShader,
        v: [f32; PIXEL_VALUES],
    },
    /// Garde l'image en cours dans la texture 2 (FX-1) : une passe suivante la relit par `keep`
    /// (netteté, lueur, ombre : l'image d'origine à côté de sa version floutée).
    Keep,
    /// LUT `.cube` (FX-3) : la table inscrite sous `key` (`luts.rs`), mêlée à `amount`. Sautée
    /// tant que la table n'est pas inscrite.
    Lut { key: u64, amount: f32 },
}

/// Valeurs d'une passe « par pixel » : le tableau `v` du bloc `Params` de effects.wgsl (huit vec4).
pub(crate) const PIXEL_VALUES: usize = 32;

/// Une passe « par pixel » ; `values` est complété par des zéros.
pub(crate) fn pixel(shader: PixelShader, values: &[f32]) -> PassSpec {
    let mut v = [0.0; PIXEL_VALUES];
    for (slot, value) in v.iter_mut().zip(values) {
        *slot = *value;
    }
    PassSpec::Pixel { shader, v }
}

/// Point d'entrée d'un effet « par pixel » (effects.wgsl).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PixelShader {
    Color,
    Vignette,
    Flash,
    /// Mouvement d'un calque d'effets (0.6-F).
    Transform,
    /// Effet « coins » : homographie inverse (0.6.4).
    CornerPin,
    /// Flou radial et de zoom (FX-1).
    RadialBlur,
    /// Netteté : image gardée plus son écart à l'image floutée (FX-1).
    Sharpen,
    /// Lueur : ce qui dépasse le seuil, puis cette lumière floutée ajoutée (FX-2).
    GlowBright,
    GlowAdd,
    /// Aberration chromatique, grain, glitch (FX-2).
    Chromatic,
    Grain,
    Glitch,
    /// Courbes et LUT (FX-3).
    Curves,
    Lut,
    /// Clé chroma, contour, ombre portée (forme puis pose), mosaïque (FX-4).
    ChromaKey,
    Stroke,
    ShadowShape,
    OverShadow,
    Mosaic,
}

impl PixelShader {
    fn entry(self) -> &'static str {
        match self {
            PixelShader::Color => "fs_color",
            PixelShader::Vignette => "fs_vignette",
            PixelShader::Flash => "fs_flash",
            PixelShader::Transform => "fs_transform",
            PixelShader::CornerPin => "fs_corner_pin",
            PixelShader::RadialBlur => "fs_radial_blur",
            PixelShader::Sharpen => "fs_sharpen",
            PixelShader::GlowBright => "fs_glow_bright",
            PixelShader::GlowAdd => "fs_glow_add",
            PixelShader::Chromatic => "fs_chromatic",
            PixelShader::Grain => "fs_grain",
            PixelShader::Glitch => "fs_glitch",
            PixelShader::Curves => "fs_curves",
            PixelShader::Lut => "fs_lut",
            PixelShader::ChromaKey => "fs_chroma_key",
            PixelShader::Stroke => "fs_stroke",
            PixelShader::ShadowShape => "fs_shadow_shape",
            PixelShader::OverShadow => "fs_over_shadow",
            PixelShader::Mosaic => "fs_mosaic",
        }
    }
}

/// Étalement du flou autour du calque, en pixels de séquence (marge des calques graphiques).
pub(crate) fn spread(radius: f32) -> f32 {
    (radius * 1.5).max(0.0)
}

/// Prises d'un flou d'écart type `sigma` (pixels de texture) : jusqu'à 3 sigma, au plus 16 par
/// côté. Renvoie (pas, demi-nombre de prises).
fn taps(sigma: f32) -> (f32, f32) {
    let extent = (sigma * 3.0).ceil().max(1.0);
    let half = extent.min(16.0);
    (extent / half, half)
}

/// Les deux passes d'un flou de `radius` pixels de séquence (vide s'il ne change rien).
pub(crate) fn plan(radius: f32, geo: &LayerGeo) -> Vec<PassSpec> {
    let radius_px = radius * geo.ratio;
    if radius_px < 0.05 {
        return vec![];
    }
    // Sigma = demi-rayon.
    let sigma = (radius_px * 0.5).max(0.2);
    let (step, half_taps) = taps(sigma);
    [(1.0, 0.0), (0.0, 1.0)]
        .iter()
        .map(|&direction| PassSpec::Blur {
            direction,
            sigma,
            step,
            half_taps,
        })
        .collect()
}

/// Une passe de flou le long du vecteur `(dx, dy)` (pixels de séquence) : le flou de
/// mouvement d'un tremblement. Vide pour un déplacement de moins d'un demi-pixel.
pub(crate) fn plan_directional(dx: f32, dy: f32, geo: &LayerGeo) -> Vec<PassSpec> {
    let length = dx.hypot(dy) * geo.ratio;
    if length < 0.5 {
        return vec![];
    }
    // Le segment parcouru tient dans ± 1,5 sigma (traînée centrée sur l'image).
    let sigma = (length / 3.0).max(0.2);
    let (step, half_taps) = taps(sigma);
    let norm = dx.hypot(dy);
    vec![PassSpec::Blur {
        direction: (dx / norm, dy / norm),
        sigma,
        step,
        half_taps,
    }]
}

/// Taille d'un tampon de paramètres : le bloc `Params` de effects.wgsl (un vec4 puis huit
/// vec4), le plus grand ; blur.wgsl n'en lit que le début (un vec4 puis deux vec4).
const PARAMS_SIZE: u64 = 16 + 4 * PIXEL_VALUES as u64;
/// Taille du bloc `Place` de blur_place.wgsl : mat4x4 + deux vec4.
const PLACE_SIZE: u64 = 96;

struct Shaders {
    layout: wgpu::BindGroupLayout,
    /// Flou gaussien 1D.
    pipeline: wgpu::RenderPipeline,
    pipeline_layout: wgpu::PipelineLayout,
    /// Module des effets « par pixel » et leurs pipelines, créés au premier usage.
    effects: wgpu::ShaderModule,
    pixel: HashMap<PixelShader, wgpu::RenderPipeline>,
}

/// Pipeline d'une passe plein cadre (`vs_fullscreen` puis `entry`), sans mélange.
fn fullscreen_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    module: &wgpu::ShaderModule,
    entry: &str,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(entry),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module,
            entry_point: Some("vs_fullscreen"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(entry),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

struct PlaceGpu {
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    mixed: Vec<wgpu::RenderPipeline>,
}

/// Textures d'un calque flouté, réutilisées d'une image à l'autre.
struct Targets {
    size: (u32, u32),
    textures: Vec<(wgpu::Texture, wgpu::TextureView)>,
    /// Un tampon de paramètres par passe : les écritures ne sont appliquées qu'au `submit`,
    /// deux passes ne peuvent donc pas partager le même.
    uniforms: Vec<wgpu::Buffer>,
    place_uniform: wgpu::Buffer,
}

/// Une LUT sur le GPU : la table d'où elle vient (pour la renvoyer si elle change) et sa
/// texture 3D `Rgba32Float`.
struct GpuLut {
    table: std::sync::Arc<crate::luts::LutTable>,
    /// Gardée avec sa vue (la vue seule ne dit pas d'où elle vient).
    _texture: wgpu::Texture,
    view: wgpu::TextureView,
}

pub(crate) struct BlurEngine {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    sampler: wgpu::Sampler,
    shaders: Option<Shaders>,
    place: Option<PlaceGpu>,
    targets: HashMap<String, Targets>,
    /// Groupe 1 du placement : le masque du calque (0.6), celui du compositing.
    mask_layout: wgpu::BindGroupLayout,
    /// Tables des LUT envoyées au GPU (FX-3), par clé, avec la table d'où elles viennent.
    luts: HashMap<u64, GpuLut>,
    /// LUT 1 × 1 × 1 liée quand une passe n'en a pas (la liaison 4 est toujours remplie).
    no_lut: Option<GpuLut>,
}

fn texture_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn sampler_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        count: None,
    }
}

fn uniform_entry(binding: u32, visibility: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Octets d'une liste de flottants (copiés tels quels dans le tampon du GPU).
fn float_bytes(floats: &[f32]) -> Vec<u8> {
    floats.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

/// Le bloc `Params` d'une passe (blur.wgsl ou effects.wgsl), complété à `PARAMS_SIZE`.
fn pass_params(geo: &LayerGeo, p: &PassSpec) -> Vec<u8> {
    let mut floats = vec![
        geo.size.0 as f32,
        geo.size.1 as f32,
        1.0 / geo.size.0 as f32,
        1.0 / geo.size.1 as f32,
    ];
    match p {
        PassSpec::Blur {
            direction,
            sigma,
            step,
            half_taps,
        } => floats.extend([
            direction.0,
            direction.1,
            *sigma,
            *step,
            *half_taps,
            0.0,
            0.0,
            0.0,
        ]),
        PassSpec::Pixel { v, .. } => floats.extend(v),
        PassSpec::Keep => {}
        PassSpec::Lut { amount, .. } => floats.push(*amount),
    }
    floats.resize(PARAMS_SIZE as usize / 4, 0.0);
    float_bytes(&floats)
}

impl BlurEngine {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        mask_layout: &wgpu::BindGroupLayout,
    ) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blur"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        BlurEngine {
            device: device.clone(),
            queue: queue.clone(),
            format,
            sampler,
            shaders: None,
            place: None,
            targets: HashMap::new(),
            mask_layout: mask_layout.clone(),
            luts: HashMap::new(),
            no_lut: None,
        }
    }

    /// Libère les textures des calques qui ne sont plus floutés.
    pub fn retain_targets(&mut self, keep: impl Fn(&str) -> bool) {
        self.targets.retain(|key, _| keep(key));
    }

    // --- Création paresseuse ---

    fn shaders(&mut self) -> &Shaders {
        if self.shaders.is_none() {
            let device = &self.device;
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("blur"),
                source: wgpu::ShaderSource::Wgsl(include_str!("blur.wgsl").into()),
            });
            let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("blur"),
                entries: &[
                    texture_entry(0),
                    sampler_entry(1),
                    uniform_entry(2, wgpu::ShaderStages::FRAGMENT),
                    // Image gardée par `PassSpec::Keep` (effects.wgsl seulement).
                    texture_entry(3),
                    // Table d'une LUT (3D, lue sans filtre).
                    wgpu::BindGroupLayoutEntry {
                        binding: 4,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: false },
                            view_dimension: wgpu::TextureViewDimension::D3,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
            let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("blur"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
            let pipeline =
                fullscreen_pipeline(device, &pipeline_layout, &module, "fs_blur", self.format);
            // Effets « par pixel » (0.5) : même liaison (texture, échantillonneur, paramètres).
            let effects = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("effects"),
                source: wgpu::ShaderSource::Wgsl(include_str!("effects.wgsl").into()),
            });
            self.shaders = Some(Shaders {
                layout,
                pipeline,
                pipeline_layout,
                effects,
                pixel: HashMap::new(),
            });
        }
        self.shaders.as_ref().expect("shaders were just created")
    }

    /// Prépare le pipeline d'un effet « par pixel » (créé au premier usage).
    fn ensure_pixel(&mut self, shader: PixelShader) {
        self.shaders();
        let format = self.format;
        let device = &self.device;
        if let Some(shaders) = self.shaders.as_mut()
            && !shaders.pixel.contains_key(&shader)
        {
            let pipeline = fullscreen_pipeline(
                device,
                &shaders.pipeline_layout,
                &shaders.effects,
                shader.entry(),
                format,
            );
            shaders.pixel.insert(shader, pipeline);
        }
    }

    /// Prépare le pipeline qui place le résultat dans la composition.
    pub fn ensure_place(&mut self) {
        if self.place.is_some() {
            return;
        }
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("blur place"),
                source: wgpu::ShaderSource::Wgsl(include_str!("blur_place.wgsl").into()),
            });
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("blur place"),
                entries: &[
                    texture_entry(0),
                    sampler_entry(1),
                    uniform_entry(2, wgpu::ShaderStages::VERTEX_FRAGMENT),
                ],
            });
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("blur place"),
                bind_group_layouts: &[Some(&layout), Some(&self.mask_layout)],
                immediate_size: 0,
            });
        let make = |blend: wgpu::BlendState| {
            self.device
                .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("blur place"),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &module,
                        entry_point: Some("vs_place"),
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
                        module: &module,
                        entry_point: Some("fs_place"),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: self.format,
                            blend: Some(blend),
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
        };
        let pipeline = make(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        // Un pipeline par mode de fusion (P2), dans l'ordre de `LayerBlend::MIXED`.
        let mixed = crate::compositor::LayerBlend::MIXED
            .iter()
            .map(|mode| make(mode.state()))
            .collect();
        self.place = Some(PlaceGpu {
            layout,
            pipeline,
            mixed,
        });
    }

    /// Pipeline de placement (après `ensure_place`) ; `mixed` = place du mode de fusion dans
    /// `LayerBlend::MIXED` (`None` : Normal).
    pub fn place_pipeline(&self, mixed: Option<usize>) -> Option<&wgpu::RenderPipeline> {
        let place = self.place.as_ref()?;
        match mixed {
            Some(m) => place.mixed.get(m),
            None => Some(&place.pipeline),
        }
    }

    // --- Textures d'un calque ---

    /// S'assure que le calque a deux textures de travail de cette taille (recréées si la taille
    /// change).
    pub fn ensure_targets(&mut self, key: &str, size: (u32, u32)) {
        let stale = self.targets.get(key).is_none_or(|t| t.size != size);
        if stale {
            let place_uniform = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("blur place"),
                size: PLACE_SIZE,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.targets.insert(
                key.to_owned(),
                Targets {
                    size,
                    textures: Vec::new(),
                    uniforms: Vec::new(),
                    place_uniform,
                },
            );
        }
        self.ensure_textures(key, 2);
    }

    /// Le calque a au moins `count` textures de travail (la 2 garde une image, créée seulement
    /// pour un effet qui en a besoin).
    fn ensure_textures(&mut self, key: &str, count: usize) {
        let device = &self.device;
        let format = self.format;
        if let Some(targets) = self.targets.get_mut(key) {
            let size = targets.size;
            while targets.textures.len() < count {
                let texture = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("blur"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    // COPY_DST : un calque d'effets (0.6-F) y copie l'image composée ; COPY_SRC :
                    // `PassSpec::Keep` copie l'image en cours dans la texture 2.
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_DST
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                });
                let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
                targets.textures.push((texture, view));
            }
        }
    }

    /// Vue d'une texture de travail du calque (la 0 reçoit le calque aplati).
    pub fn view(&self, key: &str, index: usize) -> Option<&wgpu::TextureView> {
        self.targets.get(key)?.textures.get(index).map(|t| &t.1)
    }

    /// Texture de travail du calque (un calque d'effets copie l'image composée dans la 0).
    pub fn texture(&self, key: &str, index: usize) -> Option<&wgpu::Texture> {
        self.targets.get(key)?.textures.get(index).map(|t| &t.0)
    }

    /// Envoie une table au GPU (texture 3D `Rgba32Float`, `size`³ texels).
    fn upload_lut(&self, table: std::sync::Arc<crate::luts::LutTable>) -> GpuLut {
        let size = wgpu::Extent3d {
            width: table.size,
            height: table.size,
            depth_or_array_layers: table.size,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("lut"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba32Float,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        self.queue.write_texture(
            texture.as_image_copy(),
            &float_bytes(&table.rgba),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(table.size * 16),
                rows_per_image: Some(table.size),
            },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        GpuLut {
            table,
            _texture: texture,
            view,
        }
    }

    /// La table de la clé est sur le GPU (envoyée ou renvoyée si elle a changé) ; faux si elle
    /// n'est pas inscrite (`luts::register`).
    fn ensure_lut(&mut self, key: u64) -> bool {
        let Some(table) = crate::luts::get(key) else {
            self.luts.remove(&key);
            return false;
        };
        let fresh = self
            .luts
            .get(&key)
            .is_some_and(|gpu| std::sync::Arc::ptr_eq(&gpu.table, &table));
        if !fresh {
            let gpu = self.upload_lut(table);
            self.luts.insert(key, gpu);
        }
        true
    }

    /// La LUT vide liée aux passes qui n'en lisent pas.
    fn ensure_no_lut(&mut self) {
        if self.no_lut.is_none() {
            let table = std::sync::Arc::new(crate::luts::LutTable {
                size: 1,
                rgba: vec![0.0; 4],
            });
            self.no_lut = Some(self.upload_lut(table));
        }
    }

    /// Exécute les passes à la suite, à partir de la texture 0. Renvoie l'index de la texture
    /// qui contient le résultat.
    pub fn run_passes(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        key: &str,
        geo: &LayerGeo,
        passes: &[PassSpec],
    ) -> usize {
        self.shaders();
        // Une LUT pas encore inscrite ne dessine rien : sa passe est retirée.
        let mut ready = Vec::with_capacity(passes.len());
        for p in passes {
            match p {
                PassSpec::Lut { key, .. } => {
                    if self.ensure_lut(*key) {
                        self.ensure_pixel(PixelShader::Lut);
                        ready.push(*p);
                    }
                }
                PassSpec::Pixel { shader, .. } => {
                    self.ensure_pixel(*shader);
                    ready.push(*p);
                }
                _ => ready.push(*p),
            }
        }
        let passes = ready.as_slice();
        self.ensure_no_lut();
        if passes.iter().any(|p| matches!(p, PassSpec::Keep)) {
            self.ensure_textures(key, 3);
        }
        let device = &self.device;
        let Some(targets) = self.targets.get_mut(key) else {
            return 0;
        };
        while targets.uniforms.len() < passes.len() {
            targets
                .uniforms
                .push(device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("blur params"),
                    size: PARAMS_SIZE,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                }));
        }
        let Some(shaders) = self.shaders.as_ref() else {
            return 0;
        };
        // Une passe de rendu par étape, en alternant les deux textures.
        let mut current = 0;
        for (i, p) in passes.iter().enumerate() {
            if let PassSpec::Keep = p {
                if let (Some(src), Some(kept)) =
                    (targets.textures.get(current), targets.textures.get(2))
                {
                    encoder.copy_texture_to_texture(
                        src.0.as_image_copy(),
                        kept.0.as_image_copy(),
                        src.0.size(),
                    );
                }
                continue;
            }
            let target = 1 - current;
            let (Some(src), Some(dst)) =
                (targets.textures.get(current), targets.textures.get(target))
            else {
                break;
            };
            // Image gardée ; sans `Keep`, la source elle-même (jamais la cible de la passe).
            let kept = targets.textures.get(2).unwrap_or(src);
            let lut = match p {
                PassSpec::Lut { key, .. } => self.luts.get(key),
                _ => None,
            }
            .or(self.no_lut.as_ref());
            let Some(lut) = lut else {
                break;
            };
            self.queue
                .write_buffer(&targets.uniforms[i], 0, &pass_params(geo, p));
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("blur"),
                layout: &shaders.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&src.1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: targets.uniforms[i].as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&kept.1),
                    },
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: wgpu::BindingResource::TextureView(&lut.view),
                    },
                ],
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &dst.1,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            let pipeline = match p {
                PassSpec::Blur { .. } => Some(&shaders.pipeline),
                PassSpec::Pixel { shader, .. } => shaders.pixel.get(shader),
                PassSpec::Lut { .. } => shaders.pixel.get(&PixelShader::Lut),
                PassSpec::Keep => None,
            };
            let Some(pipeline) = pipeline else {
                break;
            };
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.draw(0..3, 0..1);
            drop(pass);
            current = target;
        }
        current
    }

    /// Écrit les paramètres de placement et renvoie le groupe de liaison qui lit la texture
    /// `index` du calque. `matrix` : colonnes ; `margin` : marge du quad (fractions du calque).
    pub fn place_bind_group(
        &self,
        key: &str,
        index: usize,
        matrix: &[f32],
        tint: [f32; 4],
        opacity: f32,
        margin: [f32; 2],
    ) -> Option<wgpu::BindGroup> {
        let place = self.place.as_ref()?;
        let targets = self.targets.get(key)?;
        let view = &targets.textures.get(index)?.1;
        let mut floats = matrix.to_vec();
        floats.extend(tint);
        floats.extend([opacity, margin[0], margin[1], 0.0]);
        self.queue
            .write_buffer(&targets.place_uniform, 0, &float_bytes(&floats));
        Some(self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blur place"),
            layout: &place.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: targets.place_uniform.as_entire_binding(),
                },
            ],
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate(source: &str) {
        let module = naga::front::wgsl::parse_str(source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("shader invalide : {e:?}"));
    }

    #[test]
    fn the_blur_shader_is_valid_wgsl() {
        validate(include_str!("blur.wgsl"));
    }

    #[test]
    fn the_blur_place_shader_is_valid_wgsl() {
        validate(include_str!("blur_place.wgsl"));
    }

    #[test]
    fn a_blur_is_two_passes_and_a_zero_radius_is_none() {
        let geo = LayerGeo {
            size: (64, 36),
            ratio: 1.0,
            source: [0.0, 0.0, 64.0, 36.0],
            source_scale: 1.0,
        };
        let passes = plan(20.0, &geo);
        assert_eq!(passes.len(), 2);
        let direction = |p: &PassSpec| match p {
            PassSpec::Blur { direction, .. } => *direction,
            _ => (0.0, 0.0),
        };
        assert_eq!(direction(&passes[0]), (1.0, 0.0));
        assert_eq!(direction(&passes[1]), (0.0, 1.0));
        assert!(plan(0.0, &geo).is_empty());
    }

    #[test]
    fn the_params_block_matches_the_shader_size() {
        let geo = LayerGeo {
            size: (64, 36),
            ratio: 1.0,
            source: [0.0, 0.0, 64.0, 36.0],
            source_scale: 1.0,
        };
        let passes = plan(20.0, &geo);
        assert_eq!(pass_params(&geo, &passes[0]).len() as u64, PARAMS_SIZE);
    }
}
