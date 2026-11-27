//! Viewer dans la webview (0.5-G) : sous Linux, l'image du lecteur est dessinée par la webview.
//!
//! ```text
//!  thread render ──(Viewer::for_webview : compositing hors écran, relecture)──► Frames
//!                                                         │ dernière image seulement
//!  webview : fetch bobine-viewer://localhost/frame?after=N ◄┘ (requête gardée jusqu'à la suivante)
//!            └─► canvas sous l'overlay du viewer (`ui/src/components/viewer/webviewFrames.ts`)
//! ```
//!
//! Sous WebKitGTK, une surface wgpu et la webview présentent dans la même fenêtre GTK et la
//! dernière à présenter gagne (bug du 2026-11-26 : trou transparent à l'arrêt, UI effacée en
//! lecture). Ce chemin n'a pas de surface. macOS et Windows gardent la surface par défaut ;
//! `BOBINE_VIEWER_WEBVIEW=1` force ce chemin pour le vérifier ailleurs, `=0` remet la surface
//! sous Linux.
//!
//! Transport : protocole personnalisé tiré par la webview, une requête à la fois, en RGBA brut
//! (pas de base64, pas de JSON). La boîte ne garde que la DERNIÈRE image : une image que la
//! webview n'a pas encore prise est remplacée par la suivante (sautée, comptée), jamais empilée.
//!
//! En-tête de 48 octets en tête de chaque réponse (petit-boutiste), puis les pixels :
//! `u32 numéro, u32 largeur, u32 hauteur, u32 réservé, f32 x, f32 y, f32 largeur, f32 hauteur`
//! (rectangle de la fenêtre couvert, pixels physiques), `f64 instant de publication` (ms depuis
//! l'époque Unix), 8 octets réservés.

use editor_render::{WEBVIEW_HEADER_BYTES, WebviewImage};
use serde::Serialize;
use specta::Type;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

/// Schéma du protocole : `bobine-viewer://localhost/frame` (macOS, Linux),
/// `http://bobine-viewer.localhost/frame` (Windows).
pub const SCHEME: &str = "bobine-viewer";

/// Variable qui force le chemin : `1` = webview, `0` = surface.
pub const FORCE_VARIABLE: &str = "BOBINE_VIEWER_WEBVIEW";

/// Le viewer passe-t-il par la webview ? Linux : oui ; ailleurs : non. La variable
/// `BOBINE_VIEWER_WEBVIEW` (`1` ou `0`) a le dernier mot.
pub fn chosen(linux: bool, variable: Option<&str>) -> bool {
    match variable.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => linux,
    }
}

/// Choix pour cette machine et ce lancement.
pub fn enabled() -> bool {
    chosen(
        cfg!(target_os = "linux"),
        std::env::var(FORCE_VARIABLE).ok().as_deref(),
    )
}

/// Réponse en attente : reçoit l'image (en-tête compris), ou un tampon vide si une requête plus
/// récente la remplace.
pub type Reply = Box<dyn FnOnce(Vec<u8>) + Send>;

/// Mesures du transport, lues par les stats de lecture et le bench.
#[derive(Debug, Clone, Copy, Default, Serialize, Type)]
pub struct WebviewStats {
    /// Images composées et publiées pour la webview.
    pub published: u32,
    /// Images livrées à la webview.
    pub delivered: u32,
    /// Images remplacées avant d'être prises (la webview était en retard) : sautées.
    pub skipped: u32,
    /// De la publication à l'image dessinée dans le canvas (ms), mesuré par la webview.
    pub latency_ms_avg: f64,
    pub latency_ms_max: f64,
    /// Temps passé par la webview à recevoir puis dessiner une image (ms).
    pub draw_ms_avg: f64,
    /// Images comptées dans ces moyennes.
    pub reported: u32,
    /// Taille de la dernière image publiée (pixels).
    pub width: u32,
    pub height: u32,
}

#[derive(Default)]
struct State {
    /// Numéro de la dernière image publiée (1 pour la première).
    number: u32,
    /// Image prête, pas encore prise.
    latest: Option<Vec<u8>>,
    /// Requête de la webview qui attend une image.
    waiting: Option<Reply>,
    stats: WebviewStats,
}

/// Boîte aux lettres d'UNE image entre le thread de rendu et la webview.
#[derive(Default)]
pub struct Frames {
    state: Mutex<State>,
}

impl Frames {
    pub fn new() -> Arc<Frames> {
        Arc::new(Frames::default())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Nouvelle image du thread de rendu : livrée tout de suite si la webview attend, sinon
    /// gardée à la place de la précédente (qui est alors sautée).
    pub fn publish(&self, image: WebviewImage) {
        let mut state = self.lock();
        state.number = state.number.wrapping_add(1).max(1);
        let mut bytes = image.bytes;
        write_header(
            &mut bytes,
            state.number,
            (image.width, image.height),
            image.rect,
            now_ms(),
        );
        state.stats.published += 1;
        state.stats.width = image.width;
        state.stats.height = image.height;
        if let Some(reply) = state.waiting.take() {
            state.stats.delivered += 1;
            drop(state); // répondre hors du verrou
            reply(bytes);
            return;
        }
        if state.latest.replace(bytes).is_some() {
            state.stats.skipped += 1;
        }
    }

    /// Requête de la webview, qui a déjà l'image `after` (0 : aucune). Répond tout de suite si
    /// une image plus récente attend, sinon à la prochaine publication. Une requête encore en
    /// attente est close sans image (vide) : une seule requête à la fois.
    pub fn request(&self, after: u32, reply: Reply) {
        let mut state = self.lock();
        let ready = if state.number != after {
            state.latest.take()
        } else {
            None
        };
        if let Some(bytes) = ready {
            state.stats.delivered += 1;
            drop(state);
            reply(bytes);
            return;
        }
        let previous = state.waiting.replace(reply);
        drop(state);
        if let Some(previous) = previous {
            previous(Vec::new());
        }
    }

    /// Mesures envoyées par la webview pour l'image qu'elle vient de dessiner.
    pub fn report(&self, latency_ms: f64, draw_ms: f64) {
        if !latency_ms.is_finite() || !draw_ms.is_finite() || latency_ms < 0.0 {
            return;
        }
        let mut state = self.lock();
        let stats = &mut state.stats;
        let n = f64::from(stats.reported);
        stats.latency_ms_avg = (stats.latency_ms_avg * n + latency_ms) / (n + 1.0);
        stats.draw_ms_avg = (stats.draw_ms_avg * n + draw_ms) / (n + 1.0);
        stats.latency_ms_max = stats.latency_ms_max.max(latency_ms);
        stats.reported += 1;
    }

    pub fn stats(&self) -> WebviewStats {
        self.lock().stats
    }
}

fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64() * 1000.0)
}

/// Écrit l'en-tête (voir l'en-tête du module) dans les octets réservés par le viewer.
fn write_header(
    bytes: &mut [u8],
    number: u32,
    size: (u32, u32),
    rect: editor_render::ViewportRect,
    published_ms: f64,
) {
    let mut fields = [0u8; WEBVIEW_HEADER_BYTES];
    fields[0..4].copy_from_slice(&number.to_le_bytes());
    fields[4..8].copy_from_slice(&size.0.to_le_bytes());
    fields[8..12].copy_from_slice(&size.1.to_le_bytes());
    fields[16..20].copy_from_slice(&rect.x.to_le_bytes());
    fields[20..24].copy_from_slice(&rect.y.to_le_bytes());
    fields[24..28].copy_from_slice(&rect.width.to_le_bytes());
    fields[28..32].copy_from_slice(&rect.height.to_le_bytes());
    fields[32..40].copy_from_slice(&published_ms.to_le_bytes());
    bytes[..WEBVIEW_HEADER_BYTES].copy_from_slice(&fields);
}

/// Paramètres d'une requête : `after` (dernière image reçue) et les mesures de l'image
/// précédente (`latency`, `draw`, en ms). Valeurs absentes ou illisibles : 0 / `None`.
pub fn parse_query(query: Option<&str>) -> (u32, Option<(f64, f64)>) {
    let mut after = 0;
    let mut latency = None;
    let mut draw = None;
    for (key, value) in form_urlencoded::parse(query.unwrap_or("").as_bytes()) {
        match key.as_ref() {
            "after" => after = value.parse().unwrap_or(0),
            "latency" => latency = value.parse::<f64>().ok(),
            "draw" => draw = value.parse::<f64>().ok(),
            _ => {}
        }
    }
    (after, latency.zip(draw))
}

/// Réponse HTTP d'une image (vide = 204, la webview redemande).
pub fn response(bytes: Vec<u8>) -> tauri::http::Response<Vec<u8>> {
    let status = if bytes.is_empty() { 204 } else { 200 };
    tauri::http::Response::builder()
        .status(status)
        .header("Content-Type", "application/octet-stream")
        .header("Cache-Control", "no-store")
        // La page (tauri://localhost ou le serveur de dev) lit ce schéma par `fetch`.
        .header("Access-Control-Allow-Origin", "*")
        .body(bytes)
        .unwrap_or_default()
}

/// Requête du protocole : la prochaine image du lecteur. `after == 0` (page neuve, autre
/// fenêtre) redemande un dessin : à l'arrêt, le lecteur ne recompose pas tout seul.
pub fn handle(
    app: &tauri::AppHandle,
    uri: &tauri::http::Uri,
    responder: tauri::UriSchemeResponder,
) {
    use tauri::Manager;
    let Some(player) = app.try_state::<crate::player::Player>() else {
        responder.respond(response(Vec::new()));
        return;
    };
    let Some(frames) = player.webview_frames() else {
        responder.respond(response(Vec::new()));
        return;
    };
    let (after, measures) = parse_query(uri.query());
    if let Some((latency, draw)) = measures {
        frames.report(latency, draw);
    }
    if after == 0 {
        player.redraw();
    }
    frames.request(
        after,
        Box::new(move |bytes| responder.respond(response(bytes))),
    );
}

/// Le viewer de cette app passe-t-il par la webview ? (L'UI pose alors un canvas dans le trou.)
#[tauri::command]
#[specta::specta]
pub fn viewer_uses_webview(player: tauri::State<'_, crate::player::Player>) -> bool {
    player.webview_frames().is_some()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)] // code de test

    use super::*;
    use editor_render::ViewportRect;
    use std::sync::mpsc;

    #[test]
    fn linux_uses_the_webview_and_the_variable_has_the_last_word() {
        assert!(chosen(true, None));
        assert!(!chosen(false, None), "macOS et Windows gardent la surface");
        assert!(
            chosen(false, Some("1")),
            "forcé sous macOS pour le vérifier"
        );
        assert!(!chosen(true, Some("0")), "surface remise sous Linux");
        assert!(chosen(true, Some("")));
        assert!(!chosen(false, Some("oui")));
    }

    fn image(marker: u8) -> WebviewImage {
        let mut bytes = vec![0; WEBVIEW_HEADER_BYTES];
        bytes.extend_from_slice(&[marker, marker, marker, 255]);
        WebviewImage {
            rect: ViewportRect {
                x: 10.0,
                y: 20.0,
                width: 1.0,
                height: 1.0,
            },
            width: 1,
            height: 1,
            bytes,
        }
    }

    /// Une requête dont la réponse arrive dans `rx`.
    fn request(frames: &Frames, after: u32) -> mpsc::Receiver<Vec<u8>> {
        let (tx, rx) = mpsc::channel();
        frames.request(
            after,
            Box::new(move |bytes| {
                let _ = tx.send(bytes);
            }),
        );
        rx
    }

    fn number(bytes: &[u8]) -> u32 {
        u32::from_le_bytes(bytes[0..4].try_into().unwrap())
    }

    #[test]
    fn a_late_frame_is_skipped_never_queued() {
        let frames = Frames::default();
        frames.publish(image(1));
        frames.publish(image(2)); // la webview n'a pas encore pris la 1
        frames.publish(image(3));
        let first = request(&frames, 0).try_recv().unwrap();
        assert_eq!(first[WEBVIEW_HEADER_BYTES], 3, "la plus récente seulement");
        assert_eq!(number(&first), 3);
        // Plus rien en réserve : la requête suivante attend la prochaine image.
        let next = request(&frames, 3);
        assert!(next.try_recv().is_err());
        frames.publish(image(4));
        assert_eq!(next.try_recv().unwrap()[WEBVIEW_HEADER_BYTES], 4);
        let stats = frames.stats();
        assert_eq!((stats.published, stats.delivered, stats.skipped), (4, 2, 2));
    }

    #[test]
    fn a_waiting_request_gets_the_next_frame_with_its_header() {
        let frames = Frames::default();
        let rx = request(&frames, 0);
        frames.publish(image(7));
        let bytes = rx.try_recv().unwrap();
        assert_eq!(number(&bytes), 1);
        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 1);
        assert_eq!(f32::from_le_bytes(bytes[16..20].try_into().unwrap()), 10.0);
        assert_eq!(f32::from_le_bytes(bytes[20..24].try_into().unwrap()), 20.0);
        let published = f64::from_le_bytes(bytes[32..40].try_into().unwrap());
        assert!(published > 1.7e12, "instant en ms depuis l'époque Unix");
        assert_eq!(&bytes[WEBVIEW_HEADER_BYTES..], &[7, 7, 7, 255]);
    }

    #[test]
    fn a_newer_request_closes_the_older_one_empty() {
        let frames = Frames::default();
        let old = request(&frames, 0);
        let new = request(&frames, 0);
        assert!(old.try_recv().unwrap().is_empty());
        frames.publish(image(1));
        assert!(!new.try_recv().unwrap().is_empty());
    }

    #[test]
    fn the_webview_measures_feed_the_averages() {
        let frames = Frames::default();
        frames.report(10.0, 2.0);
        frames.report(20.0, 4.0);
        frames.report(f64::NAN, 1.0);
        let stats = frames.stats();
        assert_eq!(stats.reported, 2);
        assert!((stats.latency_ms_avg - 15.0).abs() < 1e-9);
        assert!((stats.latency_ms_max - 20.0).abs() < 1e-9);
        assert!((stats.draw_ms_avg - 3.0).abs() < 1e-9);
    }

    #[test]
    fn the_query_gives_the_last_frame_and_its_measures() {
        assert_eq!(parse_query(None), (0, None));
        assert_eq!(
            parse_query(Some("after=12&latency=8.5&draw=1.25")),
            (12, Some((8.5, 1.25)))
        );
        assert_eq!(parse_query(Some("after=x&latency=3")), (0, None));
    }
}
