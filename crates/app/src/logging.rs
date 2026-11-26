//! Logs locaux tournants (pas de télémétrie, knowledge/01). Niveau réglable avec `RUST_LOG`.
//!
//! Profilage (0.3) : avec la feature `profiling` (`just profile`), les spans `trace` des chemins
//! chauds (décodage, conversion, compositing, mixage, …) partent aussi vers Tracy.
//! Sans elle, ces spans sont filtrés à l'appel : aucun coût mesurable.

use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::prelude::*;
use tracing_subscriber::{EnvFilter, fmt};

/// Filtre des logs (console et fichier) : `RUST_LOG`, sinon `info` sans le bavardage de wgpu.
fn log_filter() -> EnvFilter {
    EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu_core=warn,wgpu_hal=warn,naga=warn"))
}

/// Logs dans `log_dir/editor.log.AAAA-MM-JJ` (un fichier par jour, 7 gardés) et sur la console.
pub fn init(log_dir: &Path) -> Option<WorkerGuard> {
    let file = tracing_appender::rolling::Builder::new()
        .rotation(tracing_appender::rolling::Rotation::DAILY)
        .filename_prefix("editor.log")
        .max_log_files(7)
        .build(log_dir);
    let (file_layer, guard) = match file {
        Ok(appender) => {
            let (writer, guard) = tracing_appender::non_blocking(appender);
            (
                Some(
                    fmt::layer()
                        .with_ansi(false)
                        .with_writer(writer)
                        .with_filter(log_filter()),
                ),
                Some(guard),
            )
        }
        Err(e) => {
            eprintln!("logs fichier désactivés : {e}");
            (None, None)
        }
    };

    // Un filtre par couche : les logs restent à `info` même quand Tracy reçoit les `trace`.
    let _ = tracing_subscriber::registry()
        .with(fmt::layer().with_filter(log_filter()))
        .with(file_layer)
        .with(profiling_layer())
        .try_init();
    guard
}

/// Couche Tracy : seulement nos crates (les spans de wgpu et de naga noieraient la trace).
#[cfg(feature = "profiling")]
fn profiling_layer<S>() -> Option<impl tracing_subscriber::Layer<S>>
where
    S: tracing::Subscriber + for<'a> tracing_subscriber::registry::LookupSpan<'a>,
{
    let filter = EnvFilter::new(
        "warn,editor_app=trace,editor_media=trace,editor_render=trace,editor_audio=trace,\
        editor_graphics=trace",
    );
    Some(tracing_tracy::TracyLayer::default().with_filter(filter))
}

#[cfg(not(feature = "profiling"))]
fn profiling_layer() -> Option<tracing_subscriber::layer::Identity> {
    None
}
