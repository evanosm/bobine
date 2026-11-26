//! Surface wgpu du viewer : compose les calques de la séquence dans le rectangle du viewer.
//!
//! Option A du spike M0 (knowledge/01) : la surface couvre toute la fenêtre native,
//! la webview transparente est posée par-dessus et laisse un trou à l'emplacement
//! du viewer. Ici, on peint du noir partout, puis le cadre de la séquence (letterbox)
//! dans ce trou. Le compositing lui-même est dans `compositor.rs` (partagé avec l'export).

use crate::compositor::{Compositor, Frame, LayerDraw, YuvColor, YuvFrame};
use crate::gpu::{RenderError, request_gpu};
use crate::layout::{ViewportRect, compose_size, fit_inside};

/// Une surface d'affichage et sa configuration (taille, format).
struct Output {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
}

/// Fabrique de surfaces pour une autre fenêtre (viewer détaché, 0.3.3) : même instance wgpu
/// que le viewer, donc utilisables par son device.
#[derive(Clone)]
pub struct SurfaceMaker {
    instance: wgpu::Instance,
}

/// Surface créée par `SurfaceMaker`, à confier au viewer (`Viewer::detach`).
pub struct ViewerSurface(wgpu::Surface<'static>);

impl SurfaceMaker {
    /// Crée la surface sur `target` (une fenêtre native). Sous macOS, AppKit l'exige sur le
    /// thread principal : ailleurs, erreur (et non `panic`, qui fermerait l'app).
    pub fn make(
        &self,
        target: impl Into<wgpu::SurfaceTarget<'static>>,
    ) -> Result<ViewerSurface, RenderError> {
        #[cfg(target_os = "macos")]
        if objc2::MainThreadMarker::new().is_none() {
            return Err(RenderError::UnsupportedSurface);
        }
        Ok(ViewerSurface(self.instance.create_surface(target)?))
    }
}

pub struct Viewer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    /// Surface de la fenêtre principale, gardée pendant que le viewer est détaché (la recréer
    /// au retour empilerait une couche Metal de plus dans la fenêtre à chaque aller-retour).
    main: Output,
    /// Surface de la fenêtre du viewer détaché (0.3.3) : quand elle existe, c'est elle qu'on
    /// dessine, l'image ajustée à toute la fenêtre sur fond noir.
    detached: Option<Output>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    compositor: Compositor,
    /// Taille de la séquence en pixels : le cadre est ajusté (letterbox) dans le viewer.
    canvas: (u32, u32),
    /// Qualité de lecture (0.3) : fraction du cadre affiché composée (1.0, 0.5, 0.25).
    render_scale: f32,
    /// Durées de la dernière image (attente de la surface, encodage + envoi au GPU).
    last_timing: FrameTiming,
    viewport: ViewportRect,
    /// Cadre de la séquence choisi par l'UI (zoom et déplacement du viewer). `None` = ajusté
    /// au panneau.
    frame: Option<ViewportRect>,
    /// Fond du panneau autour du cadre (sRGB, 0 à 1), distinct du noir de l'image.
    background: [f64; 3],
    adapter_info: String,
}

impl Viewer {
    /// Crée la surface sur `target` (la fenêtre native) et initialise le GPU.
    /// `width` et `height` : taille intérieure de la fenêtre en pixels physiques.
    pub fn new(
        target: impl Into<wgpu::SurfaceTarget<'static>>,
        width: u32,
        height: u32,
    ) -> Result<Viewer, RenderError> {
        let (instance, adapter_options) = crate::gpu::instance();
        let surface = instance.create_surface(target)?;
        let gpu = request_gpu(
            &instance,
            wgpu::RequestAdapterOptions {
                compatible_surface: Some(&surface),
                ..adapter_options
            },
            "viewer",
        )?;

        // Format non-sRGB : la vidéo est déjà encodée en gamma, on écrit les valeurs telles quelles.
        let capabilities = surface.get_capabilities(&gpu.adapter);
        let format = capabilities
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .or_else(|| capabilities.formats.first().copied())
            .ok_or(RenderError::UnsupportedSurface)?;
        let mut config = surface
            .get_default_config(&gpu.adapter, width.max(1), height.max(1))
            .ok_or(RenderError::UnsupportedSurface)?;
        config.format = format;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        config.desired_maximum_frame_latency = 1;
        surface.configure(&gpu.device, &config);

        let compositor = Compositor::new(&gpu.device, &gpu.queue, format, gpu.supports_16bit);
        Ok(Viewer {
            instance,
            adapter: gpu.adapter,
            main: Output { surface, config },
            detached: None,
            device: gpu.device,
            queue: gpu.queue,
            compositor,
            canvas: (1920, 1080),
            render_scale: 1.0,
            last_timing: FrameTiming::default(),
            viewport: ViewportRect::default(),
            frame: None,
            background: [0.0; 3],
            adapter_info: gpu.adapter_info,
        })
    }

    /// Nom et backend du GPU (ex. « NVIDIA GeForce RTX 3060 Ti (Dx12) »), pour les stats.
    pub fn adapter_info(&self) -> &str {
        &self.adapter_info
    }

    /// Vrai si les vidéos 10 bits peuvent être affichées sans conversion en 8 bits.
    pub fn supports_10bit(&self) -> bool {
        self.compositor.supports_10bit()
    }

    /// À appeler quand la fenêtre principale change de taille (pixels physiques).
    pub fn resize(&mut self, width: u32, height: u32) {
        resize_output(&self.device, &mut self.main, width, height);
    }

    /// À appeler quand la fenêtre du viewer détaché change de taille (pixels physiques).
    pub fn resize_detached(&mut self, width: u32, height: u32) {
        if let Some(output) = &mut self.detached {
            resize_output(&self.device, output, width, height);
        }
    }

    /// Pour créer la surface d'une autre fenêtre (sur le thread principal sous macOS).
    pub fn surface_maker(&self) -> SurfaceMaker {
        SurfaceMaker {
            instance: self.instance.clone(),
        }
    }

    /// Dessine désormais dans `surface` (fenêtre du viewer détaché, `width` × `height` pixels
    /// physiques). Même device : textures, caches d'images et zéro-copie restent valables. En
    /// cas d'erreur, le viewer reste dans la fenêtre principale.
    pub fn detach(
        &mut self,
        surface: ViewerSurface,
        width: u32,
        height: u32,
    ) -> Result<(), RenderError> {
        let surface = surface.0;
        let capabilities = surface.get_capabilities(&self.adapter);
        // Le compositing écrit dans le format de la surface principale : la nouvelle doit
        // l'accepter, sinon il faudrait refaire ses pipelines.
        if !capabilities.formats.contains(&self.main.config.format) {
            return Err(RenderError::UnsupportedSurface);
        }
        let mut config = self.main.config.clone();
        config.width = width.max(1);
        config.height = height.max(1);
        if !capabilities.alpha_modes.contains(&config.alpha_mode) {
            config.alpha_mode = capabilities
                .alpha_modes
                .first()
                .copied()
                .ok_or(RenderError::UnsupportedSurface)?;
        }
        // Une configuration refusée n'est que journalisée par wgpu : on la guette ici pour
        // retomber sur la fenêtre principale au lieu de dessiner dans le vide.
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::Validation);
        surface.configure(&self.device, &config);
        if let Some(error) = pollster::block_on(scope.pop()) {
            tracing::warn!(%error, "surface du viewer détaché refusée");
            return Err(RenderError::UnsupportedSurface);
        }
        self.detached = Some(Output { surface, config });
        Ok(())
    }

    /// Revient à la fenêtre principale (la surface détachée est libérée).
    pub fn attach(&mut self) {
        self.detached = None;
    }

    /// Vrai si l'image est dessinée dans la fenêtre du viewer détaché.
    pub fn is_detached(&self) -> bool {
        self.detached.is_some()
    }

    /// Rectangle du viewer dans la fenêtre (pixels physiques), envoyé par l'UI.
    pub fn set_viewport(&mut self, rect: ViewportRect) {
        self.viewport = rect;
    }

    /// Cadre de la séquence dans la fenêtre (pixels physiques), ou `None` pour l'ajuster au
    /// viewer. Il peut déborder du viewer (zoom) : seule la partie dans le viewer est dessinée.
    pub fn set_frame(&mut self, frame: Option<ViewportRect>) {
        self.frame = frame;
    }

    /// Fond du viewer autour du cadre (sRGB, 0 à 1).
    pub fn set_background(&mut self, rgb: [f64; 3]) {
        self.background = rgb;
    }

    /// Taille de la séquence (pixels). Le cadre garde ce ratio dans le viewer.
    pub fn set_canvas(&mut self, width: u32, height: u32) {
        self.canvas = (width.max(1), height.max(1));
    }

    /// Qualité de lecture (0.3) : fraction du cadre affiché (1.0, 0.5 ou 0.25 par côté) que
    /// compose la prochaine image. L'image est ensuite agrandie à la taille du viewer.
    pub fn set_render_scale(&mut self, scale: f32) {
        self.render_scale = scale.clamp(0.05, 1.0);
    }

    /// Durées de la dernière image présentée (mesures de la lecture et du bench).
    pub fn last_timing(&self) -> FrameTiming {
        self.last_timing
    }

    pub fn upload_yuv(&mut self, key: &str, frame: &YuvFrame<'_>, color: YuvColor, rotation: i32) {
        self.compositor.upload_yuv(key, frame, color, rotation);
    }

    /// Zéro-copie (0.3, macOS) : voir `Compositor::upload_pixel_buffer`.
    #[cfg(target_os = "macos")]
    pub fn upload_pixel_buffer(
        &mut self,
        key: &str,
        buffer: &objc2_core_video::CVPixelBuffer,
        ten_bit: bool,
        color: YuvColor,
        rotation: i32,
    ) -> bool {
        self.compositor
            .upload_pixel_buffer(key, buffer, ten_bit, color, rotation)
    }

    pub fn upload_rgba(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        self.compositor.upload_rgba(key, width, height, rgba);
    }

    /// Image RGBA prémultipliée (texte, V3).
    pub fn upload_rgba_premultiplied(&mut self, key: &str, width: u32, height: u32, rgba: &[u8]) {
        self.compositor
            .upload_rgba_premultiplied(key, width, height, rgba);
    }

    pub fn has_layer(&self, key: &str) -> bool {
        self.compositor.has_layer(key)
    }

    pub fn retain_layers(&mut self, keep: impl Fn(&str) -> bool) {
        self.compositor.retain_layers(keep);
    }

    /// Plus rien à afficher : le viewer redevient noir.
    pub fn clear_layers(&mut self) {
        self.compositor.clear_layers();
    }

    /// Compose `layers` (du dessous vers le dessus) et présente. Bloque jusqu'à la VSync.
    /// `false` : rien de présenté (fenêtre cachée ou occultée, surface à refaire), à redemander.
    pub fn render(&mut self, layers: &[LayerDraw]) -> Result<bool, RenderError> {
        let _span = tracing::trace_span!("viewer.render", layers = layers.len()).entered();
        // Viewer détaché : toute sa fenêtre, image ajustée, fond noir (ni zoom ni panneau).
        let detached = self.detached.is_some();
        let output = self.detached.as_ref().unwrap_or(&self.main);
        let acquire_started = std::time::Instant::now();
        let acquired = {
            // Attente de la VSync ET du GPU (une image d'avance au plus).
            let _span = tracing::trace_span!("viewer.acquire").entered();
            output.surface.get_current_texture()
        };
        let acquire = acquire_started.elapsed();
        let surface_texture = match acquired {
            wgpu::CurrentSurfaceTexture::Success(t) => t,
            wgpu::CurrentSurfaceTexture::Suboptimal(t) => {
                output.surface.configure(&self.device, &output.config);
                t
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => {
                return Ok(false); // on réessaiera à la frame suivante
            }
            wgpu::CurrentSurfaceTexture::Outdated => {
                output.surface.configure(&self.device, &output.config);
                return Ok(false);
            }
            wgpu::CurrentSurfaceTexture::Lost => return Err(RenderError::SurfaceLost),
            wgpu::CurrentSurfaceTexture::Validation => {
                tracing::warn!("erreur de validation wgpu à l'acquisition de la surface");
                return Ok(false);
            }
        };

        let (area, chosen_frame, background) = if detached {
            let whole = ViewportRect {
                x: 0.0,
                y: 0.0,
                width: output.config.width as f32,
                height: output.config.height as f32,
            };
            (whole, None, [0.0; 3])
        } else {
            let area = self
                .viewport
                .clamp_to(output.config.width, output.config.height);
            (area, self.frame, self.background)
        };
        let viewport = match chosen_frame {
            // wgpu refuse un viewport plus grand que la taille de texture maximale.
            Some(frame)
                if !frame.is_empty()
                    && frame.width.max(frame.height)
                        <= self.device.limits().max_texture_dimension_2d as f32 =>
            {
                frame
            }
            _ => fit_inside(area, self.canvas.0, self.canvas.1),
        };
        // Texture intermédiaire à la taille du cadre affiché, plafonnée par la résolution de
        // preview (l'export compose à la résolution de sortie, voir `offscreen.rs`).
        let encode_started = std::time::Instant::now();
        let compose = compose_size(viewport, self.canvas, self.render_scale);
        let frame = Frame {
            canvas: self.canvas,
            compose,
            viewport,
            frame_scale: [1.0, 1.0],
            clip: Some(area),
            background,
        };

        let view = surface_texture
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("viewer"),
            });
        self.compositor.draw(&mut encoder, &view, &frame, layers);
        self.queue.submit([encoder.finish()]);
        self.queue.present(surface_texture);
        // Libère les ressources des soumissions terminées (tampons de transfert des textures).
        // Sans cet appel, wgpu les garde : la mémoire monte de plusieurs Mo par seconde.
        let _ = self.device.poll(wgpu::PollType::Poll);
        self.last_timing = FrameTiming {
            acquire,
            encode: encode_started.elapsed(),
            compose,
        };
        Ok(true)
    }
}

/// Durées et taille de la dernière image du viewer.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTiming {
    /// Attente de la surface : VSync, plus le GPU s'il n'a pas fini l'image précédente.
    pub acquire: std::time::Duration,
    /// Encodage du compositing, envoi au GPU et présentation (temps CPU).
    pub encode: std::time::Duration,
    /// Taille de la texture de composition (pixels).
    pub compose: (u32, u32),
}

/// Reconfigure une surface à sa nouvelle taille (pixels physiques).
fn resize_output(device: &wgpu::Device, output: &mut Output, width: u32, height: u32) {
    if width == 0 || height == 0 {
        return; // fenêtre minimisée : on garde l'ancienne configuration
    }
    output.config.width = width;
    output.config.height = height;
    output.surface.configure(device, &output.config);
}
