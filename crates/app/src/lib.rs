//! Binaire Tauri : fenêtre, commandes IPC, orchestration. Voir `README.md`.

mod account;
mod agent;
mod ai_jobs;
mod ai_tasks;
mod bench;
pub mod bench_render;
mod brand_kits;
mod browser;
mod cloud_render;
mod commands;
mod compositions;
mod crash;
mod disk_space;
mod display;
mod effect_thumbs;
pub mod encoder_probe;
mod export;
mod export_queue;
mod export_settings;
mod extension_protocol;
mod extensions;
pub mod faces;
mod feedback;
mod folder_import;
pub mod found_media;
mod frame_cache;
mod graphics_layers;
mod hf_live;
mod hf_montage;
mod hf_vendor;
mod import;
mod library;
mod logging;
mod look;
mod luts;
mod marketplace;
mod mcp_server;
mod media_tasks;
mod memory;
mod mixer;
mod native;
mod native_worker;
#[cfg(test)]
mod parcours_tests;
mod paths;
mod playback_quality;
mod player;
mod plugin_encode;
mod plugin_frames;
mod plugin_resources;
mod project;
mod quit;
mod recovery;
mod share;
mod subtitle_files;
mod svg_import;
mod svg_layers;
mod telemetry;
mod timeline;
pub mod tracking;
mod ui_config;
mod updates;
mod video_model;
mod video_pool;
mod viewer_webview;
mod viewer_window;
mod voice;

use player::Player;

/// Tests : un seul test GPU à la fois. Créer plusieurs devices wgpu en parallèle (export,
/// déterminisme du texte et des sous-titres) a figé la suite de tests (V3).
#[cfg(test)]
pub(crate) static GPU_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());
use project::ProjectState;
use std::sync::{Arc, OnceLock};
use std::time::Instant;
use tauri::Manager;

/// Instant de démarrage du processus, pour mesurer « lancement → UI interactive ».
static STARTED_AT: OnceLock<Instant> = OnceLock::new();

/// Déclare les commandes IPC et leurs types. Sert aussi à générer `ui/src/bindings.ts`.
pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .commands(tauri_specta::collect_commands![
            commands::ui_ready,
            commands::open_media,
            hf_montage::import_hf_montage,
            commands::sort_by_recording,
            commands::relink_media,
            project::reveal_media,
            commands::play,
            commands::pause,
            commands::seek,
            commands::set_playback_quality,
            commands::set_clean_voice_bypass,
            commands::set_playback_rate,
            commands::set_proxy_policy,
            commands::get_media_statuses,
            commands::get_audio_analysis,
            commands::set_viewer_rect,
            commands::set_viewer_view,
            commands::get_stats,
            commands::get_playhead,
            library::import_files,
            library::expand_media_paths,
            library::get_media_file_dates,
            library::get_thumbnail,
            library::get_plugin_frame,
            library::get_offline_media,
            feedback::feedback_context,
            feedback::submit_feedback,
            feedback::open_logs_folder,
            ui_config::read_ui_config,
            ui_config::write_ui_config,
            ui_config::export_easings,
            project::get_project,
            project::dispatch,
            project::preview,
            project::show_in_viewer,
            project::undo,
            project::redo,
            project::get_history,
            project::get_project_status,
            project::go_to_history,
            project::get_clip_values,
            project::get_effect_catalog,
            effect_thumbs::render_effect_thumbs,
            project::save_project,
            project::open_project,
            project::new_project,
            project::reveal_in_folder,
            project::set_source_monitor,
            project::count_moved_cuts,
            recovery::list_recoveries,
            recovery::restore_recovery,
            recovery::discard_recovery,
            quit::confirm_quit,
            crash::get_crash_notice,
            crash::resolve_crash,
            graphics_layers::measure_graphics,
            graphics_layers::layout_boxes,
            svg_import::decompose_svg_clip,
            graphics_layers::preview_text_animation,
            graphics_layers::preview_caption_style,
            graphics_layers::list_fonts,
            ai_tasks::search_transcripts,
            export::get_export_encoders,
            export::preview_export,
            export_queue::get_export_queue,
            export_queue::enqueue_export,
            export_queue::cancel_export,
            export_queue::remove_export,
            export_queue::clear_finished_exports,
            export::list_export_presets,
            export::save_export_preset,
            export::delete_export_preset,
            export::export_file_name,
            export::reveal_export,
            ai_tasks::get_ai_models,
            ai_tasks::download_model,
            ai_tasks::cancel_model_download,
            ai_tasks::get_ai_statuses,
            ai_tasks::cancel_transcription,
            ai_tasks::transcribe_media,
            ai_tasks::get_transcript,
            ai_tasks::plan_captions,
            ai_tasks::plan_layout,
            brand_kits::get_brand_kits,
            brand_kits::sync_brand_kits,
            brand_kits::save_brand_kit,
            brand_kits::delete_brand_kit,
            brand_kits::set_active_brand_kit,
            brand_kits::import_brand_logo,
            brand_kits::plan_brand_kit,
            ai_tasks::plan_reframe,
            ai_tasks::plan_track,
            subtitle_files::plan_subtitle_import,
            subtitle_files::export_subtitles,
            ai_tasks::default_silence_params,
            ai_tasks::plan_silence_removal,
            agent::get_ai_settings,
            agent::save_ai_settings,
            agent::set_ui_context,
            agent::ask_agent,
            agent::estimate_agent_credits,
            account::account_status,
            account::refresh_account,
            account::get_usage,
            account::open_pricing,
            account::get_referral,
            account::buy_credits,
            account::sign_in_with_provider,
            account::sign_in_with_email,
            account::verify_email_code,
            account::set_first_name,
            account::cancel_sign_in,
            account::sign_out,
            telemetry::get_telemetry_consent,
            telemetry::set_telemetry_consent,
            telemetry::track_event,
            agent::cancel_agent,
            // IA de la v1 : dérush et effets sur la sélection (docs/ia/derush-et-effets-v1.md).
            ai_jobs::estimate_derush,
            ai_jobs::run_derush,
            ai_jobs::cancel_derush,
            ai_jobs::derush_selection,
            ai_jobs::estimate_effect,
            ai_jobs::propose_effect,
            ai_jobs::cancel_effect,
            ai_jobs::rebase_effect,
            ai_jobs::get_library_folders,
            ai_jobs::set_library_folders,
            ai_jobs::list_library,
            agent::load_conversations,
            agent::save_conversations,
            agent::detach_agent,
            agent::attach_agent,
            viewer_window::detach_viewer,
            viewer_window::attach_viewer,
            viewer_webview::viewer_uses_webview,
            voice::start_listening,
            voice::stop_listening,
            voice::cancel_listening,
            mcp_server::get_mcp_status,
            mcp_server::undo_mcp_transaction,
            updates::get_update_settings,
            updates::save_update_settings,
            updates::get_update_status,
            updates::check_for_updates,
            updates::ignore_update,
            updates::install_update,
            native::set_native_menu,
            native::set_window_theme,
            native::show_main_window,
            native::snap_feedback,
            // 0.3 : panneau Fichiers (accès rapides).
            browser::browser_state,
            browser::browser_add_access,
            browser::browser_update_access,
            browser::browser_remove_access,
            browser::browser_move_access,
            browser::browser_set_view,
            browser::browser_set_favorite,
            browser::browser_set_label,
            browser::browser_set_preview_volume,
            browser::browser_list,
            browser::browser_search,
            browser::browser_info,
            browser::browser_waveform,
            browser::browser_thumbnail,
            browser::browser_preview_play,
            browser::browser_preview_stop,
            browser::browser_preview_status,
            browser::browser_reveal,
            extensions::list_extensions,
            extensions::inspect_extension,
            extensions::install_extension,
            extensions::set_extension_enabled,
            extensions::uninstall_extension,
            extensions::active_theme,
            extensions::extension_theme,
            marketplace::marketplace_search,
            marketplace::marketplace_fetch,
            marketplace::marketplace_install,
            marketplace::marketplace_updates,
            native_worker::extension_native_call,
            native_worker::extension_native_stop,
            plugin_frames::extension_media_frames,
            plugin_encode::extension_encode_begin,
            plugin_encode::extension_encode_append,
            plugin_encode::extension_encode_finish,
            plugin_encode::extension_encode_cancel,
            plugin_resources::extension_resources_status,
            plugin_resources::extension_resources_consent,
            plugin_resources::extension_resources_fetch,
            plugin_resources::extension_resources_cancel,
            plugin_resources::extension_resources_remove,
            cloud_render::extension_cloud_estimate,
            cloud_render::extension_cloud_start,
            cloud_render::extension_cloud_cancel,
            share::share_upload,
            share::share_upload_resume,
            share::share_upload_cancel,
            share::share_create_link,
            share::share_preflight,
            share::share_web_state,
            share::share_open_site,
            account::get_account_consents,
            account::set_account_usage_consent,
            account::open_consent,
        ])
        .events(tauri_specta::collect_events![
            project::ProjectChanged,
            project::ProjectMigrated,
            recovery::BackupWritten,
            quit::QuitBlocked,
            media_tasks::MediaStatusChanged,
            compositions::CompositionRenders,
            hf_live::CompositionCache,
            export_queue::ExportQueueChanged,
            ai_tasks::AiStatusChanged,
            ai_tasks::ModelDownload,
            mcp_server::McpStatus,
            mcp_server::McpApplied,
            mcp_server::McpRead,
            agent::AgentProgressEvent,
            agent::AgentWindowClosed,
            ai_jobs::DerushProgressEvent,
            ai_jobs::AiTaskFinished,
            viewer_window::ViewerWindowClosed,
            voice::VoiceLevel,
            updates::UpdateStatus,
            native::NativeMenuAction,
            browser::BrowserPlacesChanged,
            extensions::ExtensionsChanged,
            native_worker::ExtensionNativeProgress,
            plugin_resources::ExtensionResourcesProgress,
            cloud_render::ExtensionCloud,
            share::ShareUploadEvent
        ])
        // Les `Flicks` sont des i64 ; en TS ce sont des `number`, exacts jusqu'à 2^53 flicks
        // (environ 147 jours), largement au-delà de toute timeline.
        .dangerously_cast_bigints_to_number()
}

/// Retire les réflexes de navigateur de la webview (V0) : recherche, impression, code source,
/// téléchargements, menu contextuel natif… En développement, on garde le rechargement (F5) et
/// les outils de développement.
///
/// Gardés aussi : Ctrl+O (« Ouvrir un projet » de l'app) et Maj+Tab (navigation au clavier),
/// que le plugin bloque par défaut. Le script du plugin appelle `preventDefault`, et nos
/// raccourcis ignorent un événement déjà « prévenu » (`ui/src/actions/shortcuts.ts`).
fn prevent_browser_defaults<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    use tauri_plugin_prevent_default::Flags;
    // `difference` : toutes les protections sauf celles listées (ensemble de drapeaux).
    let mut flags = Flags::all().difference(Flags::OPEN | Flags::FOCUS_MOVE);
    if cfg!(debug_assertions) {
        flags = flags.difference(Flags::RELOAD | Flags::DEV_TOOLS);
    }
    tauri_plugin_prevent_default::Builder::new()
        .with_flags(flags)
        .build()
}

pub fn run() {
    STARTED_AT.get_or_init(Instant::now);
    encoder_probe::install();
    let builder = specta_builder();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(prevent_browser_defaults())
        // Fichiers des plugins, servis à leur iframe isolée avec une CSP stricte (lot P2).
        .register_asynchronous_uri_scheme_protocol(
            extension_protocol::SCHEME,
            |ctx, request, responder| {
                let app = ctx.app_handle().clone();
                let uri = request.uri().clone();
                // Lecture du disque : hors du thread de la webview.
                tauri::async_runtime::spawn_blocking(move || {
                    responder.respond(extension_protocol::respond(&app, &uri));
                });
            },
        )
        // Images du viewer dessinées par la webview (0.5-G, Linux) : la requête attend la
        // prochaine image, la réponse part du thread de rendu (jamais bloquant ici).
        .register_asynchronous_uri_scheme_protocol(
            viewer_webview::SCHEME,
            |ctx, request, responder| {
                viewer_webview::handle(ctx.app_handle(), request.uri(), responder);
            },
        )
        .manage(ProjectState::new_empty())
        .manage(project::ProjectFile::default())
        .manage(recovery::Autosave::default())
        .manage(quit::Work::default())
        .manage(extensions::Extensions::new())
        .manage(native_worker::NativeWorkers::default())
        .manage(plugin_resources::PluginResources::default())
        .manage(plugin_encode::PluginEncodes::default())
        .manage(cloud_render::CloudJobs::default())
        .manage(share::ShareUploads::default())
        .manage(project::SourceMonitor::default())
        .manage(library::ThumbnailCache::new())
        .manage(export_queue::ExportQueue::default())
        .manage(ai_tasks::AiState::default())
        .manage(agent::UiContextState::default())
        .manage(agent::AgentJob::default())
        .manage(ai_jobs::AiJobs::default())
        .manage(voice::Voice::default())
        .manage(mcp_server::McpServer::default())
        .manage(telemetry::Telemetry::default())
        .manage(updates::Updates::default())
        .manage(graphics_layers::GraphicsState::default())
        .manage(native::NativeMenuState::default())
        .manage(browser::BrowserState::default())
        .manage(viewer_window::ViewerWindow::default())
        // Menu natif macOS (refonte UI) : décrit par l'UI, un clic lui renvoie l'id de l'action.
        .on_menu_event(|app, event| native::on_menu_event(app, event.id().as_ref()))
        // Fenêtre principale cachée au lancement sous macOS : l'UI la montre à son premier rendu
        // (`show_main_window`). Filet si l'UI ne l'a pas fait 2 s après le chargement de la page.
        .on_page_load(|webview, payload| {
            if webview.label() != "main"
                || payload.event() != tauri::webview::PageLoadEvent::Finished
            {
                return;
            }
            let app = webview.app_handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(2));
                native::show_main(&app);
            });
        })
        .invoke_handler(builder.invoke_handler())
        .setup(move |app| {
            builder.mount_events(app);
            crash::install(app.handle());
            let log_dir = paths::log_dir(app.handle()).map_err(anyhow::Error::msg)?;
            let guard = logging::init(&log_dir);
            // Le « guard » doit vivre aussi longtemps que l'app, sinon les logs ne sont plus écrits.
            app.manage(guard);
            tracing::info!(log_dir = %log_dir.display(), "démarrage");
            editor_ai::init_logging();
            account::init(app.handle());
            browser::init(app.handle());
            recovery::init(app.handle());
            // Ressources et données de plugins désinstallés (désinstallation coupée) : hors du démarrage.
            let handle = app.handle().clone();
            std::thread::spawn(move || plugin_resources::remove_orphans(&handle));

            let window = app
                .get_webview_window("main")
                .ok_or_else(|| anyhow::anyhow!("fenêtre principale introuvable"))?;
            // Créé ici, sur le thread principal : obligatoire pour la surface Metal sur macOS.
            let player = Player::spawn(window)?;
            app.manage(player);

            // Tâches de fond par média (proxy, waveform, loudness), cache sur disque.
            // Rendus des compositions HyperFrames (0.9), à côté des proxys.
            compositions::set_cache_dir(app.path().app_cache_dir()?.join("compositions"));
            let handle = app.handle().clone();
            compositions::set_listener(Box::new(move |renders| {
                if let Err(e) = tauri_specta::Event::emit(&renders, &handle) {
                    tracing::warn!(error = %e, "événement CompositionRenders non émis");
                }
            }));
            let cache_dir = app.path().app_cache_dir()?.join("media");
            let handle = app.handle().clone();
            let notify: media_tasks::Notify = Arc::new(move |statuses, proxy_ready| {
                let event = media_tasks::MediaStatusChanged { statuses };
                if let Err(e) = tauri_specta::Event::emit(&event, &handle) {
                    tracing::warn!(error = %e, "événement MediaStatusChanged non émis");
                }
                if proxy_ready {
                    project::refresh_player(&handle);
                }
            });
            app.manage(media_tasks::MediaTasks::new(cache_dir, notify));

            // Serveur MCP : seulement s'il est activé dans les réglages (aucun port sinon).
            mcp_server::start_if_enabled(app.handle());

            // Projet enregistré juste avant une mise à jour : rouvert tel quel.
            project::reopen_after_restart(app.handle());
            // Mises à jour : vérifiées en arrière-plan, quelques secondes après le lancement.
            updates::start_background(app.handle().clone());
            // Mesure : seulement si l'utilisateur l'a acceptée (V8).
            telemetry::start_background(app.handle().clone());
            // Aperçu en direct des compositions HyperFrames pas encore rendues (0.9, lot 2e).
            hf_vendor::set_dir(
                paths::data_dir(app.handle())
                    .map_err(anyhow::Error::msg)?
                    .join("hf-vendor"),
            );
            let handle = app.handle().clone();
            let events = app.handle().clone();
            hf_live::start(
                Box::new(move || {
                    if let Some(player) = handle.try_state::<Player>() {
                        player.redraw();
                    }
                }),
                Box::new(move |cache| {
                    if let Err(e) = tauri_specta::Event::emit(&cache, &events) {
                        tracing::warn!(error = %e, "événement CompositionCache non émis");
                    }
                }),
            );
            Ok(())
        })
        .on_window_event(|window, event| {
            // La fenêtre de l'agent détachée (V2) n'a pas de surface wgpu : sa fermeture
            // rattache l'agent à la fenêtre principale, sans toucher au lecteur.
            if window.label() == agent::AGENT_WINDOW {
                if let tauri::WindowEvent::Destroyed = event
                    && let Err(e) =
                        tauri_specta::Event::emit(&agent::AgentWindowClosed, window.app_handle())
                {
                    tracing::warn!(error = %e, "fermeture de la fenêtre de l'agent non signalée");
                }
                return;
            }
            // Fenêtre principale ou viewer détaché (0.3.3) : décision filtrée par libellé
            // (`viewer_window::react`, testée).
            use viewer_window::{Reaction, Seen};
            let app = window.app_handle();
            let player = window.state::<Player>();
            let detached = window.state::<viewer_window::ViewerWindow>().is_detached();
            match viewer_window::react(window.label(), Seen::of(event), detached) {
                Reaction::Ignore => {}
                Reaction::ResizeMain(w, h) => player.resize(w, h),
                Reaction::ResizeDetached(w, h) => player.resize_detached(w, h),
                // Autre écran (ProMotion ou non) : le rythme du viewer suit. Ces événements
                // arrivent sur le thread principal, requis par AppKit.
                Reaction::RefreshHz => player.set_display_hz(display::max_refresh_hz()),
                // Croix de la fenêtre : la copie de secours est vidée, et la fermeture retenue seulement
                // si un export ou une analyse tourne (confirmation côté UI).
                Reaction::ConfirmQuit => {
                    if let tauri::WindowEvent::CloseRequested { api, .. } = event
                        && !quit::allow_close(app)
                    {
                        api.prevent_close();
                    }
                }
                Reaction::Shutdown => {
                    player.shutdown();
                    viewer_window::close_with_main(app);
                }
                // Fermer la fenêtre du viewer ne quitte jamais l'app ni n'arrête la lecture.
                Reaction::Reattach => viewer_window::reattach(app),
            }
        })
        .build(tauri::generate_context!())
        .unwrap_or_else(|e| {
            tracing::error!(error = %e, "l'application n'a pas pu démarrer");
            std::process::exit(1);
        })
        // Cmd+Q et le menu Quitter arrivent ici (code `None`) ; `app.exit(n)` (code `Some`) passe sans question.
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } = &event
                && !quit::allow_close(app)
            {
                api.prevent_exit();
            }
            // Fermeture confirmée : les programmes natifs des plugins s'arrêtent avec l'app.
            if let tauri::RunEvent::Exit = event {
                native_worker::stop_all(app);
                cloud_render::cancel_all(app);
                share::cancel_all(app);
            }
        });
}

#[cfg(test)]
mod tests {
    /// `just schema` lance ce test : il régénère les types TS partagés.
    /// Ne jamais modifier `ui/src/bindings.ts` à la main.
    #[test]
    fn export_typescript_bindings() {
        let path =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/bindings.ts");
        super::specta_builder()
            .export(
                specta_typescript::Typescript::default()
                    .header("// @ts-nocheck\n/* eslint-disable */"),
                &path,
            )
            .expect("export des bindings TypeScript");
    }
}
