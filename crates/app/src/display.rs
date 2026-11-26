//! Fréquence de rafraîchissement de l'écran (0.3, ProMotion). wgpu ne la donne pas : le lecteur
//! l'utilise pour son budget d'image et pour ne pas dessiner plus vite que nécessaire.

/// Fréquence maximale de l'écran de la fenêtre (120 pour un écran ProMotion, 60 sinon), ou `None`
/// si on ne sait pas la lire : le lecteur garde alors son comportement d'avant, cadencé par la
/// seule VSync. À appeler sur le thread principal (AppKit).
#[cfg(target_os = "macos")]
pub fn max_refresh_hz() -> Option<f64> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSScreen;
    // `MainThreadMarker::new()` vaut `None` hors du thread principal : on ne devine pas.
    let screen = NSScreen::mainScreen(MainThreadMarker::new()?)?;
    let hz = screen.maximumFramesPerSecond();
    (hz > 0).then_some(hz as f64)
}

/// Autres systèmes : fréquence inconnue (pas de limite de cadence, budget calculé à 60 Hz).
#[cfg(not(target_os = "macos"))]
pub fn max_refresh_hz() -> Option<f64> {
    None
}
