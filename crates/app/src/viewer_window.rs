//! Viewer détaché (0.3.3) : l'image du lecteur dans sa propre fenêtre, sur un autre écran.
//!
//! ```text
//!  « Détacher le viewer » ─► fenêtre `viewer` (webview transparente, `?window=viewer`)
//!        │                     │ surface wgpu créée sur le thread principal (AppKit)
//!        │                     ▼
//!        └──────────────► thread `render` : même device, dessine dans la nouvelle surface
//!  fermer la fenêtre / « Rattacher » ─► l'image revient dans la fenêtre principale
//! ```
//!
//! Une seule surface dessinée à la fois ; celle de la fenêtre principale est gardée pendant le
//! détachement. Le device wgpu ne change pas : textures, cache d'images et zéro-copie restent
//! valables, la lecture ne s'arrête pas. Rien n'est persistant : au lancement, le viewer est
//! toujours rattaché.

use crate::player::Player;
use serde::Serialize;
use specta::Type;
use std::sync::Mutex;
use std::sync::mpsc;
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// Libellé de la fenêtre du viewer détaché.
pub const VIEWER_WINDOW: &str = "viewer";
/// Libellé de la fenêtre principale (`tauri.conf.json`).
const MAIN_WINDOW: &str = "main";

/// Attente maximale du thread de rendu quand l'image change de fenêtre.
const SWITCH_WAIT: Duration = Duration::from_secs(2);

/// L'image est revenue dans la fenêtre principale (fenêtre du viewer fermée).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct ViewerWindowClosed;

/// Où est l'image du lecteur.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Placement {
    #[default]
    Attached,
    /// Fenêtre en cours d'ouverture (surface pas encore acceptée).
    Opening,
    Detached,
}

/// État partagé (`app.manage`) : empêche deux ouvertures simultanées.
#[derive(Default)]
pub struct ViewerWindow {
    placement: Mutex<Placement>,
}

impl ViewerWindow {
    fn get(&self) -> Placement {
        *self.placement.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, placement: Placement) {
        *self.placement.lock().unwrap_or_else(|e| e.into_inner()) = placement;
    }

    /// Commence une ouverture ; `false` si une fenêtre existe déjà ou s'ouvre.
    pub fn begin(&self) -> bool {
        let mut placement = self.placement.lock().unwrap_or_else(|e| e.into_inner());
        if *placement != Placement::Attached {
            return false;
        }
        *placement = Placement::Opening;
        true
    }

    /// Fin de l'ouverture : détaché si la surface a été acceptée, sinon rattaché.
    pub fn finish(&self, accepted: bool) {
        self.set(if accepted {
            Placement::Detached
        } else {
            Placement::Attached
        });
    }

    /// La fenêtre du viewer est fermée : l'image est dans la fenêtre principale.
    pub fn closed(&self) {
        self.set(Placement::Attached);
    }

    pub fn is_detached(&self) -> bool {
        self.get() == Placement::Detached
    }
}

/// Événement de fenêtre, réduit à ce qui compte ici (testable sans écran).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Seen {
    Resized(u32, u32),
    /// Déplacée, ou changement de densité d'écran (nouvelle taille en pixels physiques).
    Moved,
    Rescaled(u32, u32),
    Focused,
    CloseRequested,
    Destroyed,
    Other,
}

impl Seen {
    pub fn of(event: &tauri::WindowEvent) -> Seen {
        match event {
            tauri::WindowEvent::Resized(size) => Seen::Resized(size.width, size.height),
            tauri::WindowEvent::Moved(_) => Seen::Moved,
            tauri::WindowEvent::ScaleFactorChanged { new_inner_size, .. } => {
                Seen::Rescaled(new_inner_size.width, new_inner_size.height)
            }
            tauri::WindowEvent::Focused(true) => Seen::Focused,
            tauri::WindowEvent::CloseRequested { .. } => Seen::CloseRequested,
            tauri::WindowEvent::Destroyed => Seen::Destroyed,
            _ => Seen::Other,
        }
    }
}

/// Ce que le lecteur doit faire d'un événement de fenêtre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reaction {
    Ignore,
    ResizeMain(u32, u32),
    ResizeDetached(u32, u32),
    /// Relire la fréquence de l'écran (cadence du viewer).
    RefreshHz,
    /// Croix de la fenêtre principale : quitter, sauf travail en cours (confirmation de l'UI).
    ConfirmQuit,
    /// Fenêtre principale détruite : arrêt du lecteur, la fenêtre du viewer se ferme aussi.
    Shutdown,
    /// Fenêtre du viewer fermée : l'image revient dans la principale, la lecture continue.
    Reattach,
}

/// Décision filtrée par libellé de fenêtre : la fenêtre du viewer ne touche jamais à la taille
/// de la surface principale ni au cycle de vie du lecteur, et inversement. La cadence suit
/// l'écran de la fenêtre qui montre l'image (`detached` : celle du viewer).
pub fn react(label: &str, seen: Seen, detached: bool) -> Reaction {
    match label {
        MAIN_WINDOW => match seen {
            Seen::Resized(w, h) => Reaction::ResizeMain(w, h),
            Seen::Moved | Seen::Rescaled(..) | Seen::Focused if !detached => Reaction::RefreshHz,
            Seen::CloseRequested => Reaction::ConfirmQuit,
            Seen::Destroyed => Reaction::Shutdown,
            _ => Reaction::Ignore,
        },
        VIEWER_WINDOW => match seen {
            Seen::Resized(w, h) | Seen::Rescaled(w, h) => Reaction::ResizeDetached(w, h),
            Seen::Moved | Seen::Focused => Reaction::RefreshHz,
            Seen::CloseRequested | Seen::Destroyed => Reaction::Reattach,
            Seen::Other => Reaction::Ignore,
        },
        // Fenêtre de l'agent (V2) et toute autre : jamais le lecteur.
        _ => Reaction::Ignore,
    }
}

/// Rectangle d'écran en points (unités logiques).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Où ouvrir la fenêtre du viewer : centrée sur un AUTRE écran que celui de la fenêtre
/// principale s'il y en a un (grande, 16:9), sinon plus petite, en haut à droite de l'écran
/// de la fenêtre principale. `screens` : zones utiles des écrans.
pub fn place(screens: &[Area], main_screen: Option<usize>) -> Area {
    let other = screens
        .iter()
        .enumerate()
        .find(|(i, _)| main_screen.is_some_and(|main| main != *i))
        .map(|(_, screen)| *screen);
    if let Some(screen) = other {
        let (width, height) = fit_16_9(screen.width * 0.8, screen.height * 0.8);
        return Area {
            x: screen.x + (screen.width - width) / 2.0,
            y: screen.y + (screen.height - height) / 2.0,
            width,
            height,
        };
    }
    let screen = main_screen
        .and_then(|i| screens.get(i))
        .or(screens.first())
        .copied()
        .unwrap_or(Area {
            x: 0.0,
            y: 0.0,
            width: 1440.0,
            height: 900.0,
        });
    let margin = 32.0;
    let (width, height) = fit_16_9(screen.width * 0.45, screen.height * 0.45);
    Area {
        x: screen.x + screen.width - width - margin,
        y: screen.y + margin,
        width,
        height,
    }
}

/// Plus grand 16:9 dans `width` × `height`, au moins 320 × 180.
fn fit_16_9(width: f64, height: f64) -> (f64, f64) {
    let width = width.min(height * 16.0 / 9.0).max(320.0);
    (width.round(), (width * 9.0 / 16.0).round())
}

/// Zones utiles des écrans en points, et l'écran de la fenêtre principale.
fn screens(app: &AppHandle) -> (Vec<Area>, Option<usize>) {
    let monitors = app.available_monitors().unwrap_or_default();
    let main = app
        .get_webview_window(MAIN_WINDOW)
        .and_then(|w| w.current_monitor().ok().flatten());
    let areas = monitors
        .iter()
        .map(|m| {
            let area = m.work_area();
            let scale = m.scale_factor().max(0.1);
            Area {
                x: f64::from(area.position.x) / scale,
                y: f64::from(area.position.y) / scale,
                width: f64::from(area.size.width) / scale,
                height: f64::from(area.size.height) / scale,
            }
        })
        .collect();
    let main_index = main.and_then(|main| {
        monitors
            .iter()
            .position(|m| m.position() == main.position() && m.size() == main.size())
    });
    (areas, main_index)
}

/// Ouvre la fenêtre du viewer et y envoie l'image. Si la surface ne peut pas être créée
/// (pilote, Linux…), la fenêtre est fermée, le viewer reste rattaché et l'UI reçoit
/// `viewer_surface` (notice).
#[tauri::command]
#[specta::specta]
pub async fn detach_viewer(app: AppHandle) -> Result<(), String> {
    if !app.state::<ViewerWindow>().begin() {
        if let Some(window) = app.get_webview_window(VIEWER_WINDOW) {
            let _ = window.set_focus();
        }
        return Ok(());
    }
    let result = open(&app).await;
    app.state::<ViewerWindow>().finish(result.is_ok());
    result
}

async fn open(app: &AppHandle) -> Result<(), String> {
    let (areas, main_screen) = screens(app);
    let area = place(&areas, main_screen);
    let url = tauri::WebviewUrl::App("index.html?window=viewer".into());
    // Cachée jusqu'à ce que la surface soit acceptée : pas de fenêtre vide en cas d'échec.
    // Transparente comme la fenêtre principale : l'image wgpu est dessinée sous la webview.
    let builder = tauri::WebviewWindowBuilder::new(app, VIEWER_WINDOW, url)
        .title("Bobine")
        .transparent(true)
        .visible(false)
        .position(area.x, area.y)
        .inner_size(area.width, area.height)
        .min_inner_size(320.0, 180.0);
    // macOS : l'image passe sous une barre de titre transparente (comme QuickTime) ; avec la
    // barre opaque par défaut, la vue couvrait quand même la fenêtre et la barre cachait le haut
    // de l'image (vu à l'écran).
    #[cfg(target_os = "macos")]
    let builder = builder
        .title_bar_style(tauri::TitleBarStyle::Overlay)
        .hidden_title(true);
    let window = builder.build().map_err(|e| {
        tracing::warn!(error = %e, "fenêtre du viewer non créée");
        "viewer_surface".to_string()
    })?;

    // La surface se crée sur le thread principal (AppKit) ; le thread de rendu répond. Chemin
    // webview (0.5-G) : pas de surface, l'image va à la webview de la nouvelle fenêtre.
    let (reply, verdict) = mpsc::channel();
    let target = window.clone();
    let handle = app.clone();
    let webview = app.state::<Player>().webview_frames().is_some();
    let scheduled = app.run_on_main_thread(move || {
        let player = handle.state::<Player>();
        let size = match target.inner_size() {
            Ok(size) => size,
            Err(e) => {
                let _ = reply.send(Err(e.to_string()));
                return;
            }
        };
        tracing::info!(width = size.width, height = size.height, "viewer détaché");
        if webview {
            player.detach_to_webview(size.width, size.height, reply);
            return;
        }
        match player.surface_maker().make(target) {
            Ok(surface) => player.detach(surface, size.width, size.height, reply),
            Err(e) => {
                let _ = reply.send(Err(e.to_string()));
            }
        }
    });
    let verdict = match scheduled {
        // `spawn_blocking` : attendre le thread de rendu sans bloquer l'exécuteur asynchrone.
        Ok(()) => tauri::async_runtime::spawn_blocking(move || verdict.recv_timeout(SWITCH_WAIT))
            .await
            .map_err(|e| e.to_string())
            .and_then(|r| r.map_err(|e| e.to_string()))
            .and_then(|r| r),
        Err(e) => Err(e.to_string()),
    };
    if let Err(e) = verdict {
        tracing::warn!(error = %e, "viewer détaché impossible, il reste rattaché");
        // Au cas où le thread de rendu aurait accepté la surface après l'attente.
        app.state::<Player>().attach(SWITCH_WAIT);
        let _ = window.destroy();
        return Err("viewer_surface".into());
    }
    if let Err(e) = window.show().and_then(|()| window.set_focus()) {
        tracing::warn!(error = %e, "fenêtre du viewer non affichée");
    }
    Ok(())
}

/// « Rattacher » : ferme la fenêtre du viewer (sa fermeture ramène l'image, voir `react`).
#[tauri::command]
#[specta::specta]
pub fn attach_viewer(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(VIEWER_WINDOW) {
        window.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Ramène l'image dans la fenêtre principale (fermeture de la fenêtre du viewer) et prévient
/// l'UI. Attend le thread de rendu : la surface détachée est libérée avant la fenêtre.
pub fn reattach(app: &AppHandle) {
    let state = app.state::<ViewerWindow>();
    if state.get() == Placement::Attached {
        return;
    }
    app.state::<Player>().attach(SWITCH_WAIT);
    state.closed();
    if let Err(e) = tauri_specta::Event::emit_to(&ViewerWindowClosed, app, MAIN_WINDOW) {
        tracing::warn!(error = %e, "retour du viewer non signalé");
    }
}

/// Fenêtre principale fermée : la fenêtre du viewer part avec elle (l'app quitte).
pub fn close_with_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(VIEWER_WINDOW) {
        let _ = window.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closing_the_viewer_window_brings_the_image_back_without_stopping_the_player() {
        for seen in [Seen::CloseRequested, Seen::Destroyed] {
            assert_eq!(react(VIEWER_WINDOW, seen, true), Reaction::Reattach);
        }
        assert_eq!(
            react(MAIN_WINDOW, Seen::Destroyed, true),
            Reaction::Shutdown
        );
    }

    #[test]
    fn resizing_the_viewer_window_resizes_only_the_detached_surface() {
        assert_eq!(
            react(VIEWER_WINDOW, Seen::Resized(1920, 1080), true),
            Reaction::ResizeDetached(1920, 1080)
        );
        assert_eq!(
            react(MAIN_WINDOW, Seen::Resized(2880, 1800), true),
            Reaction::ResizeMain(2880, 1800)
        );
        assert_eq!(
            react(VIEWER_WINDOW, Seen::Rescaled(800, 450), true),
            Reaction::ResizeDetached(800, 450)
        );
    }

    #[test]
    fn the_frame_rate_follows_the_screen_of_the_window_showing_the_image() {
        assert_eq!(react(MAIN_WINDOW, Seen::Moved, false), Reaction::RefreshHz);
        assert_eq!(react(MAIN_WINDOW, Seen::Moved, true), Reaction::Ignore);
        assert_eq!(react(MAIN_WINDOW, Seen::Focused, true), Reaction::Ignore);
        assert_eq!(react(VIEWER_WINDOW, Seen::Moved, true), Reaction::RefreshHz);
        assert_eq!(
            react(VIEWER_WINDOW, Seen::Focused, true),
            Reaction::RefreshHz
        );
    }

    #[test]
    fn the_agent_window_never_touches_the_player() {
        for seen in [
            Seen::Resized(400, 760),
            Seen::Moved,
            Seen::CloseRequested,
            Seen::Destroyed,
        ] {
            assert_eq!(
                react(crate::agent::AGENT_WINDOW, seen, true),
                Reaction::Ignore
            );
        }
    }

    #[test]
    fn a_second_detach_while_the_window_is_open_does_not_open_another() {
        let state = ViewerWindow::default();
        assert!(state.begin());
        assert!(!state.begin(), "ouverture en cours");
        state.finish(true);
        assert!(state.is_detached());
        assert!(!state.begin(), "fenêtre déjà ouverte");
    }

    #[test]
    fn a_refused_surface_leaves_the_viewer_attached() {
        let state = ViewerWindow::default();
        assert!(state.begin());
        state.finish(false);
        assert!(!state.is_detached());
        assert!(state.begin(), "on peut réessayer");
    }

    #[test]
    fn closing_the_window_makes_the_viewer_attached_again() {
        let state = ViewerWindow::default();
        state.begin();
        state.finish(true);
        state.closed();
        assert_eq!(state.get(), Placement::Attached);
    }

    const LAPTOP: Area = Area {
        x: 0.0,
        y: 25.0,
        width: 1512.0,
        height: 920.0,
    };
    const MONITOR: Area = Area {
        x: 1512.0,
        y: 0.0,
        width: 2560.0,
        height: 1415.0,
    };

    #[test]
    fn the_viewer_window_opens_centred_on_the_other_screen() {
        let area = place(&[LAPTOP, MONITOR], Some(0));
        assert!(area.x >= MONITOR.x && area.x + area.width <= MONITOR.x + MONITOR.width);
        assert!(area.y >= MONITOR.y && area.y + area.height <= MONITOR.y + MONITOR.height);
        let centre = area.x + area.width / 2.0;
        assert!((centre - (MONITOR.x + MONITOR.width / 2.0)).abs() <= 1.0);
        assert!((area.width / area.height - 16.0 / 9.0).abs() < 0.01);
        // Fenêtre principale sur le grand écran : le viewer part sur le portable.
        let back = place(&[LAPTOP, MONITOR], Some(1));
        assert!(back.x + back.width <= LAPTOP.width);
    }

    #[test]
    fn with_a_single_screen_the_viewer_window_opens_inside_it_on_the_right() {
        let area = place(&[LAPTOP], Some(0));
        assert!(area.x > LAPTOP.width / 2.0 - area.width);
        assert!(area.x + area.width <= LAPTOP.x + LAPTOP.width);
        assert!(area.y >= LAPTOP.y);
        // Écran de la fenêtre principale inconnu : jamais un autre écran au hasard.
        assert_eq!(place(&[LAPTOP, MONITOR], None), place(&[LAPTOP], None));
        // Aucun écran connu : une taille raisonnable quand même.
        assert!(place(&[], None).width >= 320.0);
    }
}
