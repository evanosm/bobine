//! Zéro-copie macOS (0.3) : un `CVPixelBuffer` de VideoToolbox devient deux textures wgpu (Y et
//! UV) SANS copie, par un `CVMetalTextureCache` créé sur le `MTLDevice` de wgpu.
//!
//! ```text
//!  CVPixelBuffer ──CVMetalTextureCache──► CVMetalTexture ──► MTLTexture ──► wgpu::Texture
//!   (IOSurface)        (plan 0 : Y, plan 1 : UV)                  (create_texture_from_hal)
//! ```
//!
//! Durée de vie : chaque texture wgpu garde, dans son « drop guard », la `CVMetalTexture` ET le
//! `CVPixelBuffer`. wgpu ne détruit une texture qu'après la fin des soumissions GPU qui la lisent :
//! le décodeur ne peut donc pas réutiliser le tampon pendant que le GPU le lit.
//!
//! Module d'interop GPU : `unsafe` y est autorisé, chaque bloc indique son invariant.
#![allow(unsafe_code)]

use objc2_core_foundation::{CFRetained, Type};
use objc2_core_video::{
    CVMetalTexture, CVMetalTextureCache, CVMetalTextureGetTexture, CVPixelBuffer,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidthOfPlane,
    kCVReturnSuccess,
};
use objc2_metal::{MTLPixelFormat, MTLTextureType};
use std::ptr::{self, NonNull};

/// Ce que la texture wgpu doit garder vivant tant que le GPU peut la lire.
struct KeepAlive {
    _texture: CFRetained<CVMetalTexture>,
    _buffer: CFRetained<CVPixelBuffer>,
}

// SAFETY : objets Core Foundation à compteur de références atomique ; `KeepAlive` ne fait que
// les relâcher (CFRelease) quand wgpu détruit la texture, éventuellement depuis un autre thread.
unsafe impl Send for KeepAlive {}
// SAFETY : aucun accès partagé au contenu, seulement la libération (voir `Send`).
unsafe impl Sync for KeepAlive {}

/// Cache de textures Metal de Core Video, lié au device wgpu qui l'a créé.
pub(crate) struct MetalTextureCache {
    cache: CFRetained<CVMetalTextureCache>,
}

// SAFETY : Core Video documente le cache de textures comme utilisable depuis plusieurs threads ;
// on ne s'en sert que depuis le thread de rendu qui possède le `Compositor`.
unsafe impl Send for MetalTextureCache {}
// SAFETY : voir `Send`.
unsafe impl Sync for MetalTextureCache {}

impl MetalTextureCache {
    /// `None` si le device wgpu n'est pas sur Metal (WGPU_BACKEND forcé…) ou si Core Video refuse.
    pub(crate) fn new(device: &wgpu::Device) -> Option<MetalTextureCache> {
        // SAFETY : on ne garde pas le device HAL au-delà de ce bloc et on n'en détruit rien ;
        // `raw_device` renvoie le MTLDevice qu'utilise wgpu.
        let hal = unsafe { device.as_hal::<wgpu::hal::api::Metal>() }?;
        let mut out: *mut CVMetalTextureCache = ptr::null_mut();
        // SAFETY : allocateur et attributs nuls (autorisés par l'API) ; `out` est un pointeur de
        // sortie valide, rempli seulement en cas de succès.
        let status = unsafe {
            CVMetalTextureCache::create(None, None, hal.raw_device(), None, NonNull::from(&mut out))
        };
        drop(hal);
        if status != kCVReturnSuccess {
            tracing::warn!(status, "CVMetalTextureCache indisponible, chemin CPU");
            return None;
        }
        // SAFETY : fonction « Create » : le cache nous appartient (+1), `from_raw` le relâchera.
        let cache = unsafe { CFRetained::from_raw(NonNull::new(out)?) };
        Some(MetalTextureCache { cache })
    }

    /// Plans Y et UV d'un tampon 4:2:0 biplanaire en textures wgpu (R8/RG8, ou R16/RG16 si
    /// `ten_bit`). `None` : à faire passer par le chemin CPU.
    pub(crate) fn import(
        &self,
        device: &wgpu::Device,
        buffer: &CVPixelBuffer,
        ten_bit: bool,
    ) -> Option<(wgpu::Texture, wgpu::Texture)> {
        if CVPixelBufferGetPlaneCount(buffer) != 2 {
            return None;
        }
        let ((y_wgpu, y_mtl), (uv_wgpu, uv_mtl)) = if ten_bit {
            (
                (wgpu::TextureFormat::R16Unorm, MTLPixelFormat::R16Unorm),
                (wgpu::TextureFormat::Rg16Unorm, MTLPixelFormat::RG16Unorm),
            )
        } else {
            (
                (wgpu::TextureFormat::R8Unorm, MTLPixelFormat::R8Unorm),
                (wgpu::TextureFormat::Rg8Unorm, MTLPixelFormat::RG8Unorm),
            )
        };
        // Retient le tampon pour les deux drop guards (CFRetain, relâché avec la texture).
        let retained = buffer.retain();
        // `autoreleasepool` : vide les objets Objective-C « autoreleased » éventuels de cet appel
        // (le thread de rendu n'a pas de boucle Cocoa qui le ferait).
        let planes = objc2::rc::autoreleasepool(|_| {
            let y = self.plane(device, &retained, 0, y_wgpu, y_mtl)?;
            let uv = self.plane(device, &retained, 1, uv_wgpu, uv_mtl)?;
            Some((y, uv))
        });
        // Ménage du cache recommandé par Apple, une fois par image.
        self.cache.flush(0);
        planes
    }

    fn plane(
        &self,
        device: &wgpu::Device,
        buffer: &CFRetained<CVPixelBuffer>,
        index: usize,
        format: wgpu::TextureFormat,
        metal_format: MTLPixelFormat,
    ) -> Option<wgpu::Texture> {
        let width = CVPixelBufferGetWidthOfPlane(buffer, index);
        let height = CVPixelBufferGetHeightOfPlane(buffer, index);
        if width == 0 || height == 0 {
            return None;
        }
        let mut out: *mut CVMetalTexture = ptr::null_mut();
        // SAFETY : cache et tampon vivants ; pas d'attributs (autorisé) ; le format Metal
        // correspond à l'organisation du plan (vérifiée par l'appelant : 4:2:0 biplanaire 8 ou
        // 10 bits) ; `out` est un pointeur de sortie valide, rempli seulement en cas de succès.
        let status = unsafe {
            CVMetalTextureCache::create_texture_from_image(
                None,
                &self.cache,
                buffer,
                None,
                metal_format,
                width,
                height,
                index,
                NonNull::from(&mut out),
            )
        };
        if status != kCVReturnSuccess {
            tracing::debug!(status, index, "CVMetalTexture refusée, chemin CPU");
            return None;
        }
        // SAFETY : fonction « Create » : la CVMetalTexture nous appartient (+1).
        let cv_texture = unsafe { CFRetained::from_raw(NonNull::new(out)?) };
        let raw = CVMetalTextureGetTexture(&cv_texture)?;
        let keep = KeepAlive {
            _texture: cv_texture,
            _buffer: buffer.clone(),
        };
        let (width, height) = (width as u32, height as u32);
        // SAFETY : `raw` est une MTLTexture 2D vivante, de ce format et de cette taille, sans
        // mipmap ni tableau ; le drop guard garde vivants la CVMetalTexture et le tampon qui la
        // portent jusqu'à la destruction de la texture HAL.
        let hal_texture = unsafe {
            wgpu::hal::metal::Device::texture_from_raw(
                raw,
                format,
                MTLTextureType::Type2D,
                1,
                1,
                wgpu::hal::CopyExtent {
                    width,
                    height,
                    depth: 1,
                },
                Some(Box::new(move || drop(keep))),
            )
        };
        let descriptor = wgpu::TextureDescriptor {
            label: Some("videotoolbox plane"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        // SAFETY : la texture HAL vient du MTLDevice de ce même `device` (cache créé dessus),
        // respecte le descripteur (taille, format, 2D, lecture en shader) et elle est déjà
        // remplie par le décodeur : état initial = ressource lue par les shaders.
        Some(unsafe {
            device.create_texture_from_hal::<wgpu::hal::api::Metal>(
                hal_texture,
                &descriptor,
                wgpu::TextureUses::RESOURCE,
            )
        })
    }
}
