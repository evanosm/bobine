//! Rendu GPU (wgpu) du viewer et de l'export. Voir `README.md`.

mod blur;
mod compositor;
mod effects;
mod gpu;
mod layout;
pub mod luts;
#[cfg(target_os = "macos")]
mod macos_surface;
mod offscreen;
mod viewer;

pub use compositor::{
    ClipBox, Compositor, Frame, LayerBlend, LayerDraw, LayerLook, Matrix, TransferFn, YuvColor,
    YuvFrame, next_layer_key,
};
pub use effects::{ColorValues, EffectDraw};
pub use gpu::RenderError;
pub use layout::{
    ParentPlacement, Placement, ScaleMode, ViewportRect, compose_size, compose_size_in, fit_inside,
    layer_matrix, layer_matrix_pixels, output_frame_scale, scale_frame,
};
pub use offscreen::OffscreenRenderer;
pub use viewer::{
    FrameTiming, SurfaceMaker, Viewer, ViewerSurface, WEBVIEW_HEADER_BYTES, WebviewImage,
};
