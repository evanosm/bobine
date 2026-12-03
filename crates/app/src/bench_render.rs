//! Export réduit d'une plage de la séquence active, par le MÊME chemin que l'export de l'app
//! (compositing hors écran d'`editor-render`, mixeur et encodeur) : proxy de visionnage du modèle
//! vidéo de Bob (`video_model`) et aperçus du banc en duel (`tests/duel`, Bob v2 contre Atelier),
//! avec les images de `look_sequence`. Rien de neuf ici : des portes vers `look` et `export`.

use crate::export::{self, ExportRange};
use crate::export_settings::builtin_presets;
use editor_core::Flicks;
use editor_core::model::Project;
use editor_core::time::FLICKS_PER_SECOND;
use editor_media::EncoderInfo;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

pub use crate::look::{render_media, render_sequence};

/// Encodeurs de la machine, testés une fois par processus (environ une seconde).
fn encoders() -> &'static [EncoderInfo] {
    static ENCODERS: OnceLock<Vec<EncoderInfo>> = OnceLock::new();
    ENCODERS.get_or_init(editor_media::available_video_encoders)
}

/// Taille de l'export réduit : `height` pixels de haut, au rapport de la séquence, côtés pairs.
pub fn small_size(width: u32, height: u32, target_height: u32) -> (u32, u32) {
    let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
    let k = f64::from(target_height) / f64::from(height.max(1));
    (even(f64::from(width) * k), even(f64::from(target_height)))
}

/// Réglages d'un export réduit : hauteur, cadence plafond, débits, canaux du son.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SmallExport {
    pub height: u32,
    pub max_fps: u32,
    pub video_kbps: u32,
    pub audio_kbps: u32,
    pub channels: u16,
}

/// Proxy de visionnage du modèle vidéo de Bob (2026-12-01) : 480 px de haut, 10 i/s (le modèle en
/// lit 1 ou 2), son mono à débit bas. Environ 3 Mo par minute.
pub const VIDEO_PROXY: SmallExport = SmallExport {
    height: 480,
    max_fps: 10,
    video_kbps: 350,
    audio_kbps: 48,
    channels: 1,
};

/// Aperçu jugé par le banc : ~90 s tiennent sous 10 Mo (le juge envoie la vidéo en ligne), son
/// stéréo, 30 i/s au plus (une séquence à 60 i/s sort à 30).
const PREVIEW: SmallExport = SmallExport {
    height: 540,
    max_fps: 30,
    video_kbps: 700,
    audio_kbps: 128,
    channels: 2,
};

/// Exporte les `max_seconds` premières secondes de la séquence active de `project` dans `path`
/// (MP4 H.264 + AAC), `height` pixels de haut : le préréglage YouTube 1080p de l'app (son
/// normalisé à -14 LUFS compris), réduit en taille, en cadence et en débit. Bloquant.
pub fn export_small(
    project: &Project,
    path: &Path,
    height: u32,
    max_seconds: f64,
) -> Result<(), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let end = sequence
        .duration()
        .min(Flicks((max_seconds * FLICKS_PER_SECOND as f64) as i64));
    let look = SmallExport { height, ..PREVIEW };
    export_range(
        project,
        path,
        ExportRange {
            start: Flicks::ZERO,
            end,
        },
        &look,
    )
}

/// Exporte la plage `range` de la séquence active de `project` dans `path` par l'export de l'app
/// (préréglage YouTube 1080p réduit selon `look`). Bloquant : jamais dans le thread de l'UI.
pub fn export_range(
    project: &Project,
    path: &Path,
    range: ExportRange,
    look: &SmallExport,
) -> Result<(), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let mut settings = builtin_presets()
        .into_iter()
        .find(|p| p.id == "builtin:youtube-1080p")
        .ok_or("no YouTube preset")?
        .settings;
    let video = settings.video.as_mut().ok_or("no video settings")?;
    let (w, h) = small_size(sequence.width, sequence.height, look.height);
    video.width = Some(w);
    video.height = Some(h);
    video.max_fps = Some(look.max_fps);
    video.bitrate_kbps = look.video_kbps;
    video.bitrate_kbps_high_fps = None;
    settings.audio.bitrate_kbps = look.audio_kbps;
    settings.audio.channels = look.channels;
    let frozen = export::freeze(project, &settings, Some(range), encoders())?;
    export::run(
        &frozen.timeline,
        &frozen.settings,
        &frozen.resolved,
        frozen.range,
        path,
        &AtomicBool::new(false),
        &mut |_| {},
    )
}
