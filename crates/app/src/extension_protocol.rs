//! Protocole `bobine-ext` (lot P2 de `docs/plugins/plan-v1.md`) : sert les fichiers d'un plugin
//! ACTIVÉ à son iframe isolée (`sandbox="allow-scripts"`, origine opaque), avec une CSP stricte
//! par réponse : le plugin ne charge que ses propres fichiers, n'a ni réseau ni IPC de Tauri, et
//! ne parle à Bobine que par `postMessage` (pont de `ui/src/extensions/pluginHost.ts`, qui vérifie
//! chaque appel contre les permissions accordées).
//!
//! URL : `bobine-ext://<id>/<chemin>` sous macOS et Linux, `http://bobine-ext.localhost/<id>/<chemin>`
//! sous Windows (Tauri y sert les protocoles personnalisés en `http://<schéma>.localhost`).
//! `<id>/__bobine/host.html` est la page qui charge le script `main` du manifeste ; `<id>/__bobine/font.woff2`
//! la police de l'interface, pour les panneaux.

use crate::extensions::Extensions;
use editor_extensions::manifest::is_safe_path;
use std::io::Read;
use tauri::http::{Response, StatusCode, Uri, header};
use tauri::{AppHandle, Manager};

pub const SCHEME: &str = "bobine-ext";
/// Page qui charge la logique d'un plugin (chemin réservé, jamais un fichier du paquet).
const HOST_PAGE: &str = "__bobine/host.html";
/// Police de l'interface, servie sous l'origine du plugin (sa CSP n'autorise que ses fichiers) :
/// ses panneaux ont ainsi la typographie de l'app (`@font-face { src: url(../__bobine/font.woff2) }`).
const FONT_PATH: &str = "__bobine/font.woff2";
#[cfg(ui_font)]
const UI_FONT: Option<&[u8]> = Some(include_bytes!(
    "../../../ui/src/assets/fonts/Satoshi-Variable.woff2"
));
#[cfg(not(ui_font))]
const UI_FONT: Option<&[u8]> = None;
/// Plafond d'un fichier servi à une iframe (les programmes natifs ne passent pas par ici).
const MAX_SERVED_BYTES: u64 = 32 * 1024 * 1024;

/// L'extension et le chemin demandés, depuis l'URL (les deux formes de plateforme).
pub fn parse(uri: &Uri) -> Option<(String, String)> {
    let host = uri.host().unwrap_or_default();
    let path = uri.path().trim_start_matches('/');
    let (id, rest) = if host == "bobine-ext.localhost" || host == "localhost" || host.is_empty() {
        let (id, rest) = path.split_once('/')?;
        (id.to_owned(), rest.to_owned())
    } else {
        (host.to_owned(), path.to_owned())
    };
    let rest = percent_decode(&rest)?;
    (editor_extensions::manifest::is_extension_id(&id) && !rest.is_empty()).then_some((id, rest))
}

/// Origine et chemin propres à un plugin, tels que la CSP les cite.
pub fn own_source(id: &str) -> String {
    if cfg!(windows) {
        format!("http://bobine-ext.localhost/{id}/")
    } else {
        format!("{SCHEME}://{id}/")
    }
}

/// CSP d'une réponse : seulement les fichiers du plugin lui-même ; aucun réseau, aucune autre
/// origine (ni l'IPC de Tauri, ni un autre plugin), pas de formulaire, pas de cadre.
pub fn csp(id: &str) -> String {
    let own = own_source(id);
    format!(
        "default-src 'none'; script-src {own}; style-src {own} 'unsafe-inline'; \
         img-src {own} data: blob:; font-src {own}; media-src {own} blob:; connect-src {own}; \
         frame-src 'none'; base-uri 'none'; form-action 'none'"
    )
}

/// La page qui charge la logique : rien d'autre qu'un `<script>` vers le `main` du manifeste.
pub fn host_page(main: &str) -> String {
    let src: Vec<String> = main.split('/').map(percent_encode).collect();
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><script src=\"../{}\"></script></head><body></body></html>",
        src.join("/")
    )
}

pub fn content_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Répond à une requête de l'iframe d'un plugin.
pub fn respond(app: &AppHandle, uri: &Uri) -> Response<Vec<u8>> {
    let Some((id, path)) = parse(uri) else {
        return refused(StatusCode::BAD_REQUEST);
    };
    let state = app.state::<Extensions>();
    let Ok((dir, manifest)) = state.enabled_plugin(app, &id) else {
        return refused(StatusCode::NOT_FOUND);
    };
    if path == HOST_PAGE {
        let Some(main) = manifest.main.as_deref() else {
            return refused(StatusCode::NOT_FOUND);
        };
        return ok(&id, HOST_PAGE, host_page(main).into_bytes());
    }
    if path == FONT_PATH {
        return match UI_FONT {
            Some(font) => ok(&id, FONT_PATH, font.to_vec()),
            None => refused(StatusCode::NOT_FOUND),
        };
    }
    // Les programmes natifs ne se servent jamais à une page (lot P4 : processus à part).
    if !is_safe_path(&path) || manifest.native.values().any(|p| *p == path) {
        return refused(StatusCode::FORBIDDEN);
    }
    let file = dir.join(&path);
    // `symlink_metadata` ne suit pas les liens : un lien posé dans le dossier n'est pas servi.
    match std::fs::symlink_metadata(&file) {
        Ok(meta) if meta.is_file() && meta.len() <= MAX_SERVED_BYTES => {}
        _ => return refused(StatusCode::NOT_FOUND),
    }
    let mut data = Vec::new();
    match std::fs::File::open(&file).and_then(|f| f.take(MAX_SERVED_BYTES).read_to_end(&mut data)) {
        Ok(_) => ok(&id, &path, data),
        Err(_) => refused(StatusCode::NOT_FOUND),
    }
}

fn ok(id: &str, path: &str, body: Vec<u8>) -> Response<Vec<u8>> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type(path))
        .header(header::CONTENT_SECURITY_POLICY, csp(id))
        .header("X-Content-Type-Options", "nosniff")
        // L'iframe a une origine opaque (`null`) : sans cet en-tête, un plugin ne pourrait pas lire
        // ses propres fichiers de données. Un AUTRE plugin reste bloqué par sa propre CSP.
        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
        .header(header::CACHE_CONTROL, "no-store")
        .body(body)
        .unwrap_or_else(|_| refused(StatusCode::INTERNAL_SERVER_ERROR))
}

fn refused(status: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = status;
    response
}

pub(crate) fn percent_encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Décode `%XX` ; `None` si l'encodage est faux ou donne autre chose que de l'UTF-8.
pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uri(text: &str) -> Uri {
        text.parse()
            .unwrap_or_else(|_| Uri::from_static("http://invalid/"))
    }

    #[test]
    fn both_platform_url_forms_give_the_extension_and_its_file() {
        assert_eq!(
            parse(&uri("bobine-ext://genez.hello/dist/main.js")),
            Some(("genez.hello".into(), "dist/main.js".into()))
        );
        assert_eq!(
            parse(&uri("http://bobine-ext.localhost/genez.hello/dist/main.js")),
            Some(("genez.hello".into(), "dist/main.js".into()))
        );
        assert_eq!(
            parse(&uri("bobine-ext://genez.hello/ma%20page.html")),
            Some(("genez.hello".into(), "ma page.html".into()))
        );
    }

    #[test]
    fn a_bad_id_or_an_empty_path_is_refused() {
        assert_eq!(parse(&uri("bobine-ext://NotAnId/x.js")), None);
        assert_eq!(parse(&uri("bobine-ext://genez.hello/")), None);
        assert_eq!(parse(&uri("bobine-ext://genez.hello/%ZZ")), None);
    }

    #[test]
    fn the_policy_allows_only_the_plugin_own_files_and_no_network() {
        let policy = csp("genez.hello");
        assert!(policy.starts_with("default-src 'none'"));
        assert!(policy.contains(&format!("connect-src {}", own_source("genez.hello"))));
        assert!(!policy.contains("ipc:"));
        assert!(!policy.contains("http://ipc.localhost"));
        assert!(!policy.contains("'unsafe-eval'"));
        assert!(policy.contains("frame-src 'none'"));
    }

    #[test]
    fn the_host_page_only_loads_the_main_script_with_escaped_path() {
        let page = host_page("dist/main \"x\".js");
        assert!(page.contains("src=\"../dist/main%20%22x%22.js\""));
        assert_eq!(page.matches("<script").count(), 1);
    }

    #[cfg(ui_font)]
    #[test]
    fn the_interface_font_served_to_panels_is_a_woff2() {
        assert!(UI_FONT.is_some_and(|font| font.starts_with(b"wOF2")));
        assert_eq!(content_type(FONT_PATH), "font/woff2");
    }

    #[test]
    fn served_files_get_their_media_type() {
        assert_eq!(
            content_type("dist/main.js"),
            "text/javascript; charset=utf-8"
        );
        assert_eq!(content_type("ui/panel.HTML"), "text/html; charset=utf-8");
        assert_eq!(content_type("bin/worker"), "application/octet-stream");
    }
}
