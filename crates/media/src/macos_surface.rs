//! Zéro-copie macOS (0.3) : une image décodée par VideoToolbox reste dans son `CVPixelBuffer`
//! (mémoire IOSurface, partagée avec le GPU sur Apple Silicon). Le rendu la lit comme texture
//! Metal (`editor_render`) au lieu de la recopier sur le CPU (`av_hwframe_transfer_data`) puis
//! de la renvoyer au GPU.
//!
//! Module d'interop : `unsafe` y est autorisé, chaque bloc indique son invariant.
#![allow(unsafe_code)]

use crate::decode::PixelLayout;
use objc2_core_foundation::CFRetained;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRowOfPlane,
    CVPixelBufferGetHeightOfPlane, CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount,
    CVPixelBufferGetWidthOfPlane, CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags,
    CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
    kCVPixelFormatType_420YpCbCr10BiPlanarFullRange,
    kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange,
    kCVPixelFormatType_422YpCbCr8BiPlanarFullRange,
    kCVPixelFormatType_422YpCbCr8BiPlanarVideoRange,
    kCVPixelFormatType_422YpCbCr10BiPlanarFullRange,
    kCVPixelFormatType_422YpCbCr10BiPlanarVideoRange, kCVReturnSuccess,
};
use std::ffi::c_void;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Images VideoToolbox retenues en ce moment (toutes instances confondues) : chacune garde un
/// tampon du pool du décodeur. Sert au test de non-fuite et aux statistiques du lecteur.
static LIVE: AtomicUsize = AtomicUsize::new(0);

/// Nombre de `MacSurface` vivantes.
pub fn live_surfaces() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// Un `CVPixelBuffer` retenu (CFRetain), relâché au `Drop`.
pub struct MacSurface {
    buffer: CFRetained<CVPixelBuffer>,
}

// SAFETY : un CVPixelBuffer est un objet Core Foundation dont le compteur de références est
// atomique (CFRetain / CFRelease sont sûrs entre threads). On ne fait que lire l'image (verrou
// en lecture seule pour la copie CPU, texture Metal en lecture), jamais l'écrire.
unsafe impl Send for MacSurface {}
// SAFETY : voir `Send` ; aucune méthode ne mute l'objet par une référence partagée.
unsafe impl Sync for MacSurface {}

impl std::fmt::Debug for MacSurface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (width, height) = self.size();
        f.debug_struct("MacSurface")
            .field("format", &self.format_code())
            .field("width", &width)
            .field("height", &height)
            .finish()
    }
}

impl MacSurface {
    /// Retient le `CVPixelBufferRef` d'une image FFmpeg (`ffi::videotoolbox_buffer`).
    pub(crate) fn retain(buffer: NonNull<c_void>) -> MacSurface {
        // SAFETY : `buffer` est le CVPixelBufferRef vivant d'un AVFrame encore emprunté par
        // l'appelant ; `CFRetained::retain` ajoute NOTRE référence (CFRetain), relâchée au Drop.
        let buffer = unsafe { CFRetained::retain(buffer.cast::<CVPixelBuffer>()) };
        LIVE.fetch_add(1, Ordering::Relaxed);
        MacSurface { buffer }
    }

    /// Le tampon, pour en faire des textures Metal (`editor_render`).
    pub fn pixel_buffer(&self) -> &CVPixelBuffer {
        &self.buffer
    }

    fn format_code(&self) -> String {
        let code = CVPixelBufferGetPixelFormatType(&self.buffer);
        String::from_utf8_lossy(&code.to_be_bytes()).into_owned()
    }

    /// Organisation des plans, si le rendu sait la lire telle quelle : biplanaire 8 ou 10 bits,
    /// en 4:2:0 (décodeurs matériels H.264 / HEVC) ou en 4:2:2 (proxys ProRes : plan UV en demi-
    /// largeur et PLEINE hauteur, que le shader lit tel quel car il échantillonne en coordonnées
    /// normalisées). `None` : autre format (4:4:4…), passer par le chemin CPU.
    pub fn layout(&self) -> Option<PixelLayout> {
        if CVPixelBufferGetPlaneCount(&self.buffer) != 2 || !self.chroma_is_half_width() {
            return None;
        }
        // `#[allow]` : les noms des constantes Core Video ne suivent pas les conventions Rust.
        #[allow(non_upper_case_globals)]
        match CVPixelBufferGetPixelFormatType(&self.buffer) {
            kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
            | kCVPixelFormatType_420YpCbCr8BiPlanarFullRange
            | kCVPixelFormatType_422YpCbCr8BiPlanarVideoRange
            | kCVPixelFormatType_422YpCbCr8BiPlanarFullRange => Some(PixelLayout::Nv12),
            kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange
            | kCVPixelFormatType_420YpCbCr10BiPlanarFullRange
            | kCVPixelFormatType_422YpCbCr10BiPlanarVideoRange
            | kCVPixelFormatType_422YpCbCr10BiPlanarFullRange => Some(PixelLayout::P010),
            _ => None,
        }
    }

    /// Le plan UV a la moitié de la largeur du plan Y, et la moitié (4:2:0) ou la totalité
    /// (4:2:2) de sa hauteur.
    fn chroma_is_half_width(&self) -> bool {
        let (width, height) = self.size();
        let uv_width = CVPixelBufferGetWidthOfPlane(&self.buffer, 1) as u32;
        let uv_height = CVPixelBufferGetHeightOfPlane(&self.buffer, 1) as u32;
        uv_width == width.div_ceil(2) && (uv_height == height.div_ceil(2) || uv_height == height)
    }

    /// Vrai pour un tampon 4:2:2 (chrominance en pleine hauteur).
    pub fn is_422(&self) -> bool {
        let (_, height) = self.size();
        height > 1 && CVPixelBufferGetHeightOfPlane(&self.buffer, 1) as u32 == height
    }

    /// Mémoire des deux plans (hors remplissage des lignes), pour le cache de frames.
    pub fn byte_size(&self, layout: PixelLayout) -> usize {
        let (width, height) = self.size();
        let bytes = layout.bytes_per_sample() as usize;
        let luma = width as usize * height as usize;
        let chroma =
            width.div_ceil(2) as usize * 2 * CVPixelBufferGetHeightOfPlane(&self.buffer, 1);
        (luma + chroma) * bytes
    }

    /// Taille du plan de luminance (en pixels).
    pub fn size(&self) -> (u32, u32) {
        (
            CVPixelBufferGetWidthOfPlane(&self.buffer, 0) as u32,
            CVPixelBufferGetHeightOfPlane(&self.buffer, 0) as u32,
        )
    }

    /// Copie les deux plans en mémoire CPU, lignes compactes (comme `VideoFrame.y` et `.uv`).
    /// Repli quand le rendu ne peut pas lire la surface, ou pour un traitement CPU. Un tampon
    /// 4:2:2 est ramené en 4:2:0 (moyenne de deux lignes de chrominance), car `VideoFrame`
    /// promet un plan UV en demi-hauteur.
    pub(crate) fn copy_planes(
        &self,
        layout: PixelLayout,
        width: u32,
        height: u32,
    ) -> Option<(Vec<u8>, Vec<u8>)> {
        let bytes = layout.bytes_per_sample() as usize;
        let y_row = width as usize * bytes;
        let uv_row = width.div_ceil(2) as usize * 2 * bytes;
        let uv_rows = height.div_ceil(2) as usize;
        let full_height_chroma = self.is_422();
        let flags = CVPixelBufferLockFlags::ReadOnly;
        // SAFETY : tampon vivant (retenu par `self`) ; verrou en lecture seule, rendu juste après
        // avec les MÊMES drapeaux (exigé par Core Video).
        if unsafe { CVPixelBufferLockBaseAddress(&self.buffer, flags) } != kCVReturnSuccess {
            return None;
        }
        // Lignes compactes du plan `index`, `rows` lignes disponibles à lire.
        let plane = |index: usize, row_bytes: usize, rows: usize| -> Option<Vec<u8>> {
            let base = CVPixelBufferGetBaseAddressOfPlane(&self.buffer, index);
            let stride = CVPixelBufferGetBytesPerRowOfPlane(&self.buffer, index);
            let available = CVPixelBufferGetHeightOfPlane(&self.buffer, index);
            if base.is_null() || stride < row_bytes || available < rows {
                return None;
            }
            // SAFETY : tant que le verrou est tenu, `base` désigne `available` lignes de `stride`
            // octets ; on n'en lit que `rows` ≤ `available`.
            let data = unsafe { std::slice::from_raw_parts(base.cast::<u8>(), stride * rows) };
            let mut out = Vec::with_capacity(row_bytes * rows);
            for line in data.chunks(stride).take(rows) {
                out.extend_from_slice(&line[..row_bytes]);
            }
            Some(out)
        };
        let luma = plane(0, y_row, height as usize);
        let chroma = if full_height_chroma {
            plane(1, uv_row, height as usize).map(|rows| halve_chroma_rows(&rows, uv_row, bytes))
        } else {
            plane(1, uv_row, uv_rows)
        };
        // SAFETY : rend le verrou pris plus haut, mêmes drapeaux.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.buffer, flags) };
        luma.zip(chroma)
    }
}

/// Chrominance 4:2:2 (une ligne UV par ligne d'image) en 4:2:0 : moyenne de chaque paire de
/// lignes (la dernière ligne d'une hauteur impaire est gardée telle quelle).
fn halve_chroma_rows(rows: &[u8], row_bytes: usize, bytes_per_sample: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(rows.len().div_ceil(2));
    let mut lines = rows.chunks(row_bytes);
    while let Some(upper) = lines.next() {
        let lower = lines.next().unwrap_or(upper);
        if bytes_per_sample == 1 {
            out.extend(
                upper
                    .iter()
                    .zip(lower)
                    .map(|(a, b)| (u16::from(*a) + u16::from(*b)).div_ceil(2) as u8),
            );
        } else {
            // Mots de 16 bits petit-boutistes (P010 : 10 bits dans les poids forts).
            let (upper, _) = upper.as_chunks::<2>();
            let (lower, _) = lower.as_chunks::<2>();
            for (a, b) in upper.iter().zip(lower) {
                let a = u32::from(u16::from_le_bytes(*a));
                let b = u32::from(u16::from_le_bytes(*b));
                out.extend_from_slice(&(((a + b).div_ceil(2)) as u16).to_le_bytes());
            }
        }
    }
    out
}

impl Drop for MacSurface {
    fn drop(&mut self) {
        // Le CFRelease est fait par `CFRetained` ; on tient seulement le compte.
        LIVE.fetch_sub(1, Ordering::Relaxed);
    }
}
