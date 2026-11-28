//! Rendu hors écran pour l'export (M4) : même compositing que le viewer, dans une texture à
//! la résolution de sortie, relue sur le CPU pour l'encodeur.
//!
//! L'export a son propre GPU « device » : il tourne en arrière-plan pendant que le viewer
//! continue d'afficher le montage, sans partager d'état avec lui.

use crate::compositor::{Compositor, Frame, LayerDraw};
use crate::gpu::{RenderError, instance, request_gpu};
use crate::layout::ViewportRect;

pub struct OffscreenRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    compositor: Compositor,
    width: u32,
    height: u32,
    /// Sortie 16 bits par composante (export 10 bits), sinon 8 bits.
    sixteen_bit: bool,
    target: wgpu::Texture,
    readback: wgpu::Buffer,
    /// Octets par ligne dans `readback` : wgpu impose un multiple de 256.
    padded_row: u32,
    /// Image relue, lignes compactes (sans le remplissage de 256).
    pixels: Vec<u8>,
}

impl OffscreenRenderer {
    /// `sixteen_bit` : sortie RGBA 16 bits (pour un export 10 bits). Erreur si le GPU ne sait
    /// pas dessiner dans une texture 16 bits normalisée.
    pub fn new(
        width: u32,
        height: u32,
        sixteen_bit: bool,
    ) -> Result<OffscreenRenderer, RenderError> {
        let (instance, options) = instance();
        let gpu = request_gpu(&instance, options, "export")?;
        let format = if sixteen_bit {
            wgpu::TextureFormat::Rgba16Unorm
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };
        if sixteen_bit {
            let renderable = gpu.supports_16bit
                && gpu
                    .adapter
                    .get_texture_format_features(format)
                    .allowed_usages
                    .contains(wgpu::TextureUsages::RENDER_ATTACHMENT);
            if !renderable {
                return Err(RenderError::Readback(
                    "10-bit output not supported by this GPU".into(),
                ));
            }
        }
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("export"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let bytes_per_pixel = if sixteen_bit { 8 } else { 4 };
        let padded_row = (width * bytes_per_pixel).div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT)
            * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("export readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let compositor = Compositor::new(&gpu.device, &gpu.queue, format, gpu.supports_16bit);
        Ok(OffscreenRenderer {
            device: gpu.device,
            queue: gpu.queue,
            compositor,
            width,
            height,
            sixteen_bit,
            target,
            readback,
            padded_row,
            pixels: Vec::new(),
        })
    }

    /// Taille de l'image rendue (largeur, hauteur), en pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Le compositor, pour y envoyer les images des calques (`upload_yuv`, `upload_rgba`).
    pub fn compositor(&mut self) -> &mut Compositor {
        &mut self.compositor
    }

    /// Compose une image et la relit. Renvoie les pixels RGBA, lignes compactes : 4 octets par
    /// pixel en 8 bits, 8 octets (4 × u16 petit-boutiste) en 16 bits. Bloquant.
    pub fn render(
        &mut self,
        canvas: (u32, u32),
        frame_scale: [f32; 2],
        layers: &[LayerDraw],
    ) -> Result<&[u8], RenderError> {
        let frame = Frame {
            canvas,
            compose: (self.width, self.height),
            viewport: ViewportRect {
                x: 0.0,
                y: 0.0,
                width: self.width as f32,
                height: self.height as f32,
            },
            frame_scale,
            frame_offset: [0.0, 0.0],
            outside: None,
            background: [0.0; 3],
        };
        let view = self
            .target
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("export"),
            });
        self.compositor.draw(&mut encoder, &view, &frame, layers);
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(self.padded_row),
                    rows_per_image: Some(self.height),
                },
            },
            wgpu::Extent3d {
                width: self.width,
                height: self.height,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([encoder.finish()]);

        // Relecture : on demande l'accès au tampon puis on attend que le GPU ait fini.
        let slice = self.readback.slice(..);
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

        let row = (self.width * if self.sixteen_bit { 8 } else { 4 }) as usize;
        self.pixels.clear();
        {
            let data = slice
                .get_mapped_range()
                .map_err(|e| RenderError::Readback(e.to_string()))?;
            for line in data
                .chunks(self.padded_row as usize)
                .take(self.height as usize)
            {
                self.pixels.extend_from_slice(&line[..row]);
            }
        }
        self.readback.unmap();
        Ok(&self.pixels)
    }
}
