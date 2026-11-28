//! Viewer : compose les calques de la séquence dans le rectangle du viewer.
//!
//! Deux façons de montrer l'image, même compositing (`compositor.rs`, partagé avec l'export) :
//! - surface wgpu (option A du spike M0, knowledge/01, macOS et Windows) : la surface couvre
//!   toute la fenêtre native, la webview transparente est posée par-dessus et laisse un trou à
//!   l'emplacement du viewer. On peint le fond partout, puis le cadre de la séquence (letterbox)
//!   dans ce trou ;
//! - webview (Linux, 0.5-G) : sous WebKitGTK, surface et webview présentent dans la même
//!   fenêtre GTK et la dernière à présenter gagne (trou transparent, ou UI effacée en lecture).
//!   L'image est alors composée hors écran, à la taille de la partie VISIBLE du cadre, relue sur
//!   le CPU et dessinée par la webview (`take_webview_image`). Forcé ailleurs par
//!   `BOBINE_VIEWER_WEBVIEW=1` (choix dans `editor-app`).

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

/// Octets laissés libres au début de `WebviewImage::bytes` : l'en-tête du transport, écrit
/// par l'app. Les pixels suivent, sans copie de plus.
pub const WEBVIEW_HEADER_BYTES: usize = 48;

/// Image du viewer à dessiner par la webview (chemin webview, 0.5-G).
#[derive(Debug)]
pub struct WebviewImage {
    /// Rectangle de la fenêtre (pixels physiques) que l'image couvre : la partie visible du
    /// cadre de la séquence. L'image y est étirée (qualité de lecture ½ ou ¼).
    pub rect: ViewportRect,
    pub width: u32,
    pub height: u32,
    /// `WEBVIEW_HEADER_BYTES` octets libres, puis les pixels RGBA 8 bits, lignes compactes,
    /// opaques (alpha 255).
    pub bytes: Vec<u8>,
}

impl WebviewImage {
    /// Les pixels RGBA seuls.
    pub fn rgba(&self) -> &[u8] {
        &self.bytes[WEBVIEW_HEADER_BYTES..]
    }
}

/// Texture de rendu et tampon de relecture du chemin webview, gardés tant que la taille de
/// l'image ne change pas.
struct Readback {
    texture: wgpu::Texture,
    buffer: wgpu::Buffer,
    size: (u32, u32),
    /// Octets par ligne dans `buffer` : wgpu impose un multiple de 256.
    padded_row: u32,
}

/// Où le viewer montre son image.
enum Display {
    /// Surface de la fenêtre principale, gardée pendant que le viewer est détaché (la recréer
    /// au retour empilerait une couche Metal de plus dans la fenêtre à chaque aller-retour),
    /// et surface de la fenêtre du viewer détaché (0.3.3) : quand elle existe, c'est elle
    /// qu'on dessine, l'image ajustée à toute la fenêtre sur fond noir.
    Surface {
        main: Output,
        detached: Option<Output>,
    },
    /// Image relue pour la webview : tailles des fenêtres (pixels physiques), principale et
    /// détachée, et dernière image pas encore prise par l'app.
    Webview {
        main: (u32, u32),
        detached: Option<(u32, u32)>,
        readback: Option<Readback>,
        image: Option<WebviewImage>,
    },
}

pub struct Viewer {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    display: Display,
    device: wgpu::Device,
    queue: wgpu::Queue,
    compositor: Compositor,
    /// Format de la cible (surface, ou texture du chemin webview).
    format: wgpu::TextureFormat,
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
            display: Display::Surface {
                main: Output { surface, config },
                detached: None,
            },
            device: gpu.device,
            queue: gpu.queue,
            compositor,
            format,
            canvas: (1920, 1080),
            render_scale: 1.0,
            last_timing: FrameTiming::default(),
            viewport: ViewportRect::default(),
            frame: None,
            background: [0.0; 3],
            adapter_info: gpu.adapter_info,
        })
    }

    /// Viewer SANS surface (chemin webview, 0.5-G) : chaque image est relue et prise par
    /// `take_webview_image`. `width` × `height` : taille de la fenêtre principale (pixels
    /// physiques), repère du rectangle du viewer.
    pub fn for_webview(width: u32, height: u32) -> Result<Viewer, RenderError> {
        let (instance, adapter_options) = crate::gpu::instance();
        let gpu = request_gpu(&instance, adapter_options, "viewer")?;
        // Même encodage que la surface (valeurs gamma écrites telles quelles), en RGBA : l'ordre
        // attendu par `ImageData` côté webview.
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let compositor = Compositor::new(&gpu.device, &gpu.queue, format, gpu.supports_16bit);
        Ok(Viewer {
            instance,
            adapter: gpu.adapter,
            display: Display::Webview {
                main: (width.max(1), height.max(1)),
                detached: None,
                readback: None,
                image: None,
            },
            device: gpu.device,
            queue: gpu.queue,
            compositor,
            format,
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

    /// Vrai si l'image est dessinée par la webview (pas de surface wgpu).
    pub fn uses_webview(&self) -> bool {
        matches!(self.display, Display::Webview { .. })
    }

    /// Vrai si les vidéos 10 bits peuvent être affichées sans conversion en 8 bits.
    pub fn supports_10bit(&self) -> bool {
        self.compositor.supports_10bit()
    }

    /// À appeler quand la fenêtre principale change de taille (pixels physiques).
    pub fn resize(&mut self, width: u32, height: u32) {
        match &mut self.display {
            Display::Surface { main, .. } => resize_output(&self.device, main, width, height),
            Display::Webview { main, .. } => resize_window(main, width, height),
        }
    }

    /// À appeler quand la fenêtre du viewer détaché change de taille (pixels physiques).
    pub fn resize_detached(&mut self, width: u32, height: u32) {
        match &mut self.display {
            Display::Surface {
                detached: Some(output),
                ..
            } => resize_output(&self.device, output, width, height),
            Display::Webview {
                detached: Some(size),
                ..
            } => resize_window(size, width, height),
            _ => {}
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
        let Display::Surface { main, detached } = &mut self.display else {
            return Err(RenderError::UnsupportedSurface);
        };
        let surface = surface.0;
        let capabilities = surface.get_capabilities(&self.adapter);
        // Le compositing écrit dans le format de la surface principale : la nouvelle doit
        // l'accepter, sinon il faudrait refaire ses pipelines.
        if !capabilities.formats.contains(&main.config.format) {
            return Err(RenderError::UnsupportedSurface);
        }
        let mut config = main.config.clone();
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
        *detached = Some(Output { surface, config });
        Ok(())
    }

    /// Chemin webview : l'image va désormais à la fenêtre du viewer détaché (`width` ×
    /// `height` pixels physiques), ajustée à toute la fenêtre. Sans surface, rien à refuser.
    pub fn detach_to_webview(&mut self, width: u32, height: u32) -> Result<(), RenderError> {
        let Display::Webview { detached, .. } = &mut self.display else {
            return Err(RenderError::UnsupportedSurface);
        };
        *detached = Some((width.max(1), height.max(1)));
        Ok(())
    }

    /// Revient à la fenêtre principale (la surface détachée est libérée).
    pub fn attach(&mut self) {
        match &mut self.display {
            Display::Surface { detached, .. } => *detached = None,
            Display::Webview { detached, .. } => *detached = None,
        }
    }

    /// Vrai si l'image est dessinée dans la fenêtre du viewer détaché.
    pub fn is_detached(&self) -> bool {
        match &self.display {
            Display::Surface { detached, .. } => detached.is_some(),
            Display::Webview { detached, .. } => detached.is_some(),
        }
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

    /// Image d'alpha des masques d'un calque (0.6).
    pub fn upload_mask(&mut self, key: &str, width: u32, height: u32, alpha: &[u8]) {
        self.compositor.upload_mask(key, width, height, alpha);
    }

    pub fn has_mask(&self, key: &str) -> bool {
        self.compositor.has_mask(key)
    }

    pub fn retain_layers(&mut self, keep: impl Fn(&str) -> bool) {
        self.compositor.retain_layers(keep);
    }

    /// Plus rien à afficher : le viewer redevient noir.
    pub fn clear_layers(&mut self) {
        self.compositor.clear_layers();
    }

    /// Chemin webview : la dernière image composée, à envoyer à la webview (`None` si aucune
    /// nouvelle image, ou si le cadre n'est pas visible). Toujours `None` avec une surface.
    pub fn take_webview_image(&mut self) -> Option<WebviewImage> {
        match &mut self.display {
            Display::Webview { image, .. } => image.take(),
            Display::Surface { .. } => None,
        }
    }

    /// Compose `layers` (du dessous vers le dessus) et présente. Surface : bloque jusqu'à la
    /// VSync. Webview : bloque jusqu'à la relecture de l'image (`take_webview_image`).
    /// `false` : rien de présenté (fenêtre cachée ou occultée, surface à refaire), à redemander.
    pub fn render(&mut self, layers: &[LayerDraw]) -> Result<bool, RenderError> {
        let _span = tracing::trace_span!("viewer.render", layers = layers.len()).entered();
        match self.display {
            Display::Surface { .. } => self.render_to_surface(layers),
            Display::Webview { .. } => self.render_for_webview(layers),
        }
    }

    /// Ce que la cible de `target` pixels montre : le cadre de la séquence (letterbox, ou celui
    /// choisi par l'UI) dans le rectangle du viewer, sur le fond du panneau. Viewer détaché :
    /// toute sa fenêtre, image ajustée, fond noir (ni zoom ni panneau).
    fn window_frame(&self, target: (u32, u32), detached: bool) -> Frame {
        let (area, chosen_frame, background) = if detached {
            let whole = ViewportRect {
                x: 0.0,
                y: 0.0,
                width: target.0 as f32,
                height: target.1 as f32,
            };
            (whole, None, [0.0; 3])
        } else {
            let area = self.viewport.clamp_to(target.0, target.1);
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
        let compose = compose_size(viewport, self.canvas, self.render_scale);
        Frame {
            canvas: self.canvas,
            compose,
            viewport,
            frame_scale: [1.0, 1.0],
            clip: Some(area),
            background,
        }
    }

    fn render_to_surface(&mut self, layers: &[LayerDraw]) -> Result<bool, RenderError> {
        let Display::Surface { main, detached } = &self.display else {
            return Ok(false);
        };
        let is_detached = detached.is_some();
        let output = detached.as_ref().unwrap_or(main);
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

        let encode_started = std::time::Instant::now();
        let frame = self.window_frame((output.config.width, output.config.height), is_detached);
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
            compose: frame.compose,
        };
        Ok(true)
    }

    /// Chemin webview : compose la partie visible du cadre dans une texture à la résolution de
    /// la composition, la relit, et la garde pour `take_webview_image`. `last_timing.acquire`
    /// = attente de la relecture (GPU), `encode` = le reste.
    fn render_for_webview(&mut self, layers: &[LayerDraw]) -> Result<bool, RenderError> {
        let Display::Webview { main, detached, .. } = &self.display else {
            return Ok(false);
        };
        let started = std::time::Instant::now();
        let target = detached.unwrap_or(*main);
        let window = self.window_frame(target, detached.is_some());
        // Cadre caché (panneau fermé, viewer réduit à rien) : rien à envoyer.
        let Some(crop) = webview_crop(&window) else {
            self.last_timing = FrameTiming {
                compose: window.compose,
                ..FrameTiming::default()
            };
            return Ok(true);
        };
        self.ensure_readback(crop.size);
        let Display::Webview {
            readback: Some(readback),
            ..
        } = &self.display
        else {
            return Ok(false);
        };
        let view = readback
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("viewer webview"),
            });
        self.compositor
            .draw(&mut encoder, &view, &crop.frame, layers);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &readback.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback.buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(readback.padded_row),
                    rows_per_image: Some(crop.size.1),
                },
            },
            wgpu::Extent3d {
                width: crop.size.0,
                height: crop.size.1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);
        let encode = started.elapsed();

        // Relecture : on demande l'accès au tampon puis on attend que le GPU ait fini.
        let wait_started = std::time::Instant::now();
        let slice = readback.buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = tx.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        rx.recv()
            .map_err(|e| RenderError::Readback(e.to_string()))?
            .map_err(|e| RenderError::Readback(e.to_string()))?;
        let acquire = wait_started.elapsed();

        // Un tampon neuf par image : il part tel quel vers la webview (le transport en prend
        // possession), sans autre copie. L'en-tête est laissé à l'app.
        let row = crop.size.0 as usize * 4;
        let mut bytes = Vec::with_capacity(WEBVIEW_HEADER_BYTES + row * crop.size.1 as usize);
        bytes.resize(WEBVIEW_HEADER_BYTES, 0);
        {
            let data = slice
                .get_mapped_range()
                .map_err(|e| RenderError::Readback(e.to_string()))?;
            for line in data
                .chunks(readback.padded_row as usize)
                .take(crop.size.1 as usize)
            {
                bytes.extend_from_slice(&line[..row]);
            }
        }
        readback.buffer.unmap();
        let image = WebviewImage {
            rect: crop.rect,
            width: crop.size.0,
            height: crop.size.1,
            bytes,
        };
        if let Display::Webview { image: slot, .. } = &mut self.display {
            *slot = Some(image);
        }
        self.last_timing = FrameTiming {
            acquire,
            encode,
            compose: window.compose,
        };
        Ok(true)
    }

    /// Texture et tampon de relecture à la taille `size`, refaits seulement si elle change.
    fn ensure_readback(&mut self, size: (u32, u32)) {
        let Display::Webview { readback, .. } = &mut self.display else {
            return;
        };
        if readback.as_ref().is_some_and(|r| r.size == size) {
            return;
        }
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("viewer webview"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let padded_row = (size.0 * 4).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("viewer webview readback"),
            size: u64::from(padded_row) * u64::from(size.1),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        *readback = Some(Readback {
            texture,
            buffer,
            size,
            padded_row,
        });
    }
}

/// Partie visible du cadre, à composer pour la webview.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WebviewCrop {
    /// Ce que le compositing dessine dans la texture de l'image.
    frame: Frame,
    /// Rectangle de la fenêtre (pixels physiques) couvert par l'image.
    rect: ViewportRect,
    /// Taille de l'image (pixels).
    size: (u32, u32),
}

/// Découpe le dessin d'une fenêtre (`window_frame`) pour la webview : seule la partie du cadre
/// dans le viewer, à la résolution de la composition (un pixel composé = un pixel envoyé ; la
/// qualité ½ ou ¼ divise donc aussi ce qui transite). Le fond autour du cadre n'est pas dans
/// l'image : la webview le peint. `None` si rien n'est visible.
fn webview_crop(window: &Frame) -> Option<WebviewCrop> {
    let v = window.viewport;
    if v.is_empty() || window.compose.0 == 0 || window.compose.1 == 0 {
        return None;
    }
    let area = window.clip.unwrap_or(v);
    let left = v.x.max(area.x);
    let top = v.y.max(area.y);
    let right = (v.x + v.width).min(area.x + area.width);
    let bottom = (v.y + v.height).min(area.y + area.height);
    if right - left < 1.0 || bottom - top < 1.0 {
        return None;
    }
    // Pixels de composition par pixel de fenêtre, sur chaque axe.
    let kx = window.compose.0 as f32 / v.width;
    let ky = window.compose.1 as f32 / v.height;
    let size = (
        ((right - left) * kx).round().max(1.0) as u32,
        ((bottom - top) * ky).round().max(1.0) as u32,
    );
    let frame = Frame {
        viewport: ViewportRect {
            x: (v.x - left) * kx,
            y: (v.y - top) * ky,
            width: window.compose.0 as f32,
            height: window.compose.1 as f32,
        },
        // L'image entière est du cadre : ni découpe ni fond.
        clip: None,
        background: [0.0; 3],
        ..*window
    };
    Some(WebviewCrop {
        frame,
        rect: ViewportRect {
            x: left,
            y: top,
            width: size.0 as f32 / kx,
            height: size.1 as f32 / ky,
        },
        size,
    })
}

/// Durées et taille de la dernière image du viewer.
#[derive(Debug, Clone, Copy, Default)]
pub struct FrameTiming {
    /// Attente de la surface : VSync, plus le GPU s'il n'a pas fini l'image précédente.
    /// Chemin webview : attente de la relecture de l'image (fin du travail du GPU).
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

/// Nouvelle taille d'une fenêtre du chemin webview (pixels physiques).
fn resize_window(size: &mut (u32, u32), width: u32, height: u32) {
    if width > 0 && height > 0 {
        *size = (width, height);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use crate::compositor::LayerLook;
    use crate::layout::Placement;

    fn rect(x: f32, y: f32, width: f32, height: f32) -> ViewportRect {
        ViewportRect {
            x,
            y,
            width,
            height,
        }
    }

    fn window(viewport: ViewportRect, compose: (u32, u32), clip: ViewportRect) -> Frame {
        Frame {
            canvas: (1920, 1080),
            compose,
            viewport,
            frame_scale: [1.0, 1.0],
            clip: Some(clip),
            background: [0.2, 0.2, 0.2],
        }
    }

    #[test]
    fn a_fitted_frame_is_sent_whole_at_the_compose_size() {
        let frame = rect(100.0, 80.0, 1400.0, 787.5);
        let area = rect(100.0, 0.0, 1400.0, 950.0);
        let crop = webview_crop(&window(frame, (1400, 788), area)).unwrap();
        assert_eq!(crop.size, (1400, 788));
        assert_eq!((crop.rect.x, crop.rect.y), (100.0, 80.0));
        assert!((crop.rect.height - 787.5).abs() < 1.0);
        // Un pixel composé = un pixel de l'image : le cadre remplit exactement la texture.
        assert_eq!(crop.frame.viewport, rect(0.0, 0.0, 1400.0, 788.0));
        assert_eq!(crop.frame.clip, None);
    }

    #[test]
    fn a_zoomed_frame_is_cut_to_the_viewer() {
        // Cadre deux fois plus grand que le panneau, composé à la taille de la séquence.
        let frame = rect(-500.0, -200.0, 2880.0, 1620.0);
        let area = rect(0.0, 0.0, 1440.0, 810.0);
        let crop = webview_crop(&window(frame, (1920, 1080), area)).unwrap();
        assert_eq!((crop.rect.x, crop.rect.y), (0.0, 0.0));
        assert_eq!(crop.size, (960, 540));
        let k = 1920.0 / 2880.0;
        assert_eq!(
            crop.frame.viewport,
            rect(-500.0 * k, -200.0 * k, 1920.0, 1080.0)
        );
    }

    #[test]
    fn the_half_playback_quality_halves_the_image_sent_to_the_webview() {
        let frame = rect(0.0, 0.0, 1400.0, 787.5);
        let crop = webview_crop(&window(frame, (700, 394), frame)).unwrap();
        assert_eq!(crop.size, (700, 394));
        // L'image couvre toujours tout le cadre affiché : la webview l'agrandit.
        assert!((crop.rect.width - 1400.0).abs() < 1.0);
    }

    #[test]
    fn a_frame_outside_the_viewer_sends_nothing() {
        let frame = rect(2000.0, 0.0, 1400.0, 787.5);
        let area = rect(0.0, 0.0, 1400.0, 900.0);
        assert!(webview_crop(&window(frame, (1400, 788), area)).is_none());
        let hidden = rect(0.0, 0.0, 0.0, 0.0);
        assert!(webview_crop(&window(hidden, (1, 1), hidden)).is_none());
    }

    const WINDOW: (u32, u32) = (800, 600);

    fn webview_viewer() -> Option<Viewer> {
        match Viewer::for_webview(WINDOW.0, WINDOW.1) {
            Ok(viewer) => Some(viewer),
            Err(e) => {
                eprintln!("pas de GPU disponible, test ignoré : {e}");
                None
            }
        }
    }

    /// Mire de 480 × 270 : dégradés et rayures fines, pour voir tout décalage d'un pixel.
    fn upload_pattern(viewer: &mut Viewer) -> Vec<LayerDraw> {
        let (w, h) = (480u32, 270u32);
        let rgba: Vec<u8> = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| {
                    let stripe = if (x / 3 + y / 5) % 2 == 0 { 255 } else { 0 };
                    [(x * 255 / w) as u8, (y * 255 / h) as u8, stripe, 255]
                })
            })
            .collect();
        viewer.upload_rgba("mire", w, h, &rgba);
        vec![LayerDraw {
            key: "mire".into(),
            source_size: (w, h),
            pixel_size: None,
            placement: Placement::default(),
            opacity: 1.0,
            look: LayerLook::default(),
            blur: 0.0,
            effects: Vec::new(),
            adjustment: false,
            mask: false,
        }]
    }

    /// Ce que la SURFACE montrerait : le dessin de toute la fenêtre (`window_frame`, même
    /// appel au compositing que `render_to_surface`) dans une texture à la taille de la
    /// fenêtre, relu.
    fn draw_like_the_surface(viewer: &mut Viewer, layers: &[LayerDraw]) -> Vec<u8> {
        let frame = viewer.window_frame(WINDOW, false);
        let texture = viewer.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("fenêtre"),
            size: wgpu::Extent3d {
                width: WINDOW.0,
                height: WINDOW.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: viewer.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let row = WINDOW.0 * 4;
        let padded =
            row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let buffer = viewer.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("fenêtre relue"),
            size: u64::from(padded * WINDOW.1),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = viewer
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        viewer.compositor.draw(&mut encoder, &view, &frame, layers);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(WINDOW.1),
                },
            },
            wgpu::Extent3d {
                width: WINDOW.0,
                height: WINDOW.1,
                depth_or_array_layers: 1,
            },
        );
        viewer.queue.submit([encoder.finish()]);
        let slice = buffer.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| {});
        viewer
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        let data = slice.get_mapped_range().unwrap();
        data.chunks(padded as usize)
            .take(WINDOW.1 as usize)
            .flat_map(|line| line[..row as usize].to_vec())
            .collect()
    }

    /// Pixels de la fenêtre dans `r` (coordonnées entières).
    fn cut(window: &[u8], r: ViewportRect) -> Vec<u8> {
        let (x, y) = (r.x as usize, r.y as usize);
        let (w, h) = (r.width as usize, r.height as usize);
        (y..y + h)
            .flat_map(|line| {
                let start = (line * WINDOW.0 as usize + x) * 4;
                window[start..start + w * 4].to_vec()
            })
            .collect()
    }

    /// Rend par les deux chemins et compare l'image de la webview au même rectangle de la
    /// fenêtre dessinée comme la surface.
    fn assert_same_picture(viewer: &mut Viewer) {
        let layers = upload_pattern(viewer);
        let window = draw_like_the_surface(viewer, &layers);
        assert!(viewer.render(&layers).unwrap());
        let image = viewer.take_webview_image().unwrap();
        assert_eq!(
            image.rgba().len(),
            (image.width * image.height * 4) as usize
        );
        assert_eq!(
            (image.width as f32, image.height as f32),
            (image.rect.width, image.rect.height)
        );
        let expected = cut(&window, image.rect);
        let max = expected
            .iter()
            .zip(image.rgba())
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert_eq!(max, 0, "écart maximal {max}/255 avec le chemin surface");
        // Une mire, pas une image vide.
        assert!(image.rgba().chunks(4).any(|p| p[2] == 255));
        assert!(viewer.take_webview_image().is_none(), "image déjà prise");
    }

    #[test]
    fn the_webview_image_is_identical_to_the_surface_picture() {
        let Some(mut viewer) = webview_viewer() else {
            return;
        };
        viewer.set_canvas(1920, 1080);
        viewer.set_viewport(rect(40.0, 50.0, 700.0, 500.0));
        viewer.set_background([0.3, 0.1, 0.1]);
        // Cadre aux pixels entiers (une composition 1:1 des deux côtés).
        viewer.set_frame(Some(rect(70.0, 100.0, 640.0, 360.0)));
        assert_same_picture(&mut viewer);
    }

    #[test]
    fn a_zoomed_webview_image_is_identical_to_the_visible_part_of_the_surface_picture() {
        let Some(mut viewer) = webview_viewer() else {
            return;
        };
        viewer.set_canvas(1920, 1080);
        viewer.set_viewport(rect(40.0, 50.0, 700.0, 500.0));
        // Cadre plus grand que le viewer, composé à 1:1 (1280 px < 1920).
        viewer.set_frame(Some(rect(-100.0, -60.0, 1280.0, 720.0)));
        assert_same_picture(&mut viewer);
    }
}
