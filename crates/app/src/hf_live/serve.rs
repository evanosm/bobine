//! Pages des compositions servies au Chromium de l'aperçu (`hf_live`), sur `127.0.0.1` à un port
//! choisi par le système, derrière un secret tiré au lancement.
//!
//! Une page reçue est hostile : seuls les fichiers du dossier d'une composition montrée sont servis
//! (ni lien vers ailleurs, ni `..`), 64 Mo au plus ; la CSP refuse tout réseau hors de cette origine
//! (Chromium résout en plus tout autre nom en échec, voir `chrome.rs`). GSAP et le moteur de page
//! d'HyperFrames viennent de `hf_vendor`, jamais du CDN.

use crate::extension_protocol::{content_type, percent_decode, percent_encode};
use editor_extensions::manifest::is_safe_path;
use std::collections::HashMap;
use std::hash::{BuildHasher, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// Plafond d'un fichier servi (une page, une police, une image du dossier de la composition).
const MAX_SERVED_BYTES: u64 = 64 * 1024 * 1024;
const BRIDGE_JS: &str = include_str!("bridge.js");

/// Adresse de base (`http://127.0.0.1:<port>/<secret>/`), posée au premier `start`.
static BASE: OnceLock<String> = OnceLock::new();
/// Jeton → dossier d'une page : seuls ces dossiers sont servis.
static DIRS: Mutex<Option<HashMap<String, PathBuf>>> = Mutex::new(None);

/// Lance le serveur une fois ; renvoie l'adresse de base.
pub fn start() -> Result<&'static str, String> {
    if let Some(base) = BASE.get() {
        return Ok(base);
    }
    let server = tiny_http::Server::http("127.0.0.1:0").map_err(|e| e.to_string())?;
    let port = server
        .server_addr()
        .to_ip()
        .map(|a| a.port())
        .ok_or("serveur de l'aperçu sans port")?;
    let base = format!("http://127.0.0.1:{port}/{}/", secret());
    std::thread::spawn(move || {
        for request in server.incoming_requests() {
            // Un fichier lourd (vidéo du dossier) ne retient pas les autres.
            std::thread::spawn(move || answer(request));
        }
    });
    Ok(BASE.get_or_init(|| base))
}

/// 128 bits tirés par le système (`RandomState` prend ses clés au hasard du système).
fn secret() -> String {
    let draw = || {
        std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish()
    };
    format!("{:016x}{:016x}", draw(), draw())
}

/// Adresse de la page `page` avec ces réglages (`values` en JSON). `nonce` rend chaque adresse
/// unique : sans lui, deux réglages de la même page ne diffèrent que par le fragment, et Chromium
/// ne rechargerait pas la page.
pub fn page_url(base: &str, page: &Path, values: &str, nonce: u64) -> Option<String> {
    let dir = page.parent()?;
    let name = page.file_name()?.to_str()?;
    Some(format!(
        "{base}{}/{}?n={nonce}#v={}",
        register(dir),
        percent_encode(name),
        percent_encode(values)
    ))
}

fn register(dir: &Path) -> String {
    let token = format!(
        "{:016x}",
        crate::compositions::fnv64(&dir.display().to_string())
    );
    let mut dirs = DIRS.lock().unwrap_or_else(|e| e.into_inner());
    dirs.get_or_insert_with(HashMap::new)
        .entry(token.clone())
        .or_insert_with(|| dir.to_owned());
    token
}

fn dir_of(token: &str) -> Option<PathBuf> {
    DIRS.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()?
        .get(token)
        .cloned()
}

fn answer(request: tiny_http::Request) {
    let get = matches!(
        request.method(),
        tiny_http::Method::Get | tiny_http::Method::Head
    );
    let secret_path = BASE
        .get()
        .and_then(|b| b.split_once("//"))
        .and_then(|(_, rest)| rest.split_once('/'))
        .map(|(_, path)| format!("/{path}"));
    let path = request.url().split(['?', '#']).next().unwrap_or_default();
    let reply = match (get, secret_path) {
        (true, Some(prefix)) => match path.strip_prefix(prefix.as_str()) {
            Some(rest) => serve(rest),
            None => Reply::refused(404),
        },
        _ => Reply::refused(405),
    };
    if reply.status != 200 {
        tracing::warn!(
            status = reply.status,
            path,
            "aperçu des compositions : fichier non servi"
        );
    }
    let mut response = tiny_http::Response::from_data(reply.body).with_status_code(reply.status);
    for (name, value) in reply.headers {
        if let Ok(h) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response.add_header(h);
        }
    }
    let _ = request.respond(response);
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn refused(status: u16) -> Reply {
        Reply {
            status,
            headers: Vec::new(),
            body: Vec::new(),
        }
    }

    /// `cached` : fichiers figés de `hf_vendor`, gardés d'une page à l'autre ; le reste est relu.
    fn ok(path: &str, body: Vec<u8>, cached: bool) -> Reply {
        let cache = if cached { "max-age=86400" } else { "no-cache" };
        Reply {
            status: 200,
            headers: vec![
                ("Content-Type", content_type(path).to_owned()),
                ("Content-Security-Policy", CSP.to_owned()),
                ("X-Content-Type-Options", "nosniff".to_owned()),
                ("Cache-Control", cache.to_owned()),
            ],
            body,
        }
    }
}

/// CSP de toute réponse : cette origine seulement, aucun réseau, aucun formulaire.
/// `'unsafe-inline'` pour les scripts et styles écrits dans les pages.
const CSP: &str = "default-src 'none'; script-src 'self' 'unsafe-inline'; \
     style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data:; \
     media-src 'self' data: blob:; connect-src 'self'; frame-src 'self'; base-uri 'none'; \
     form-action 'none'";

/// `rest` = chemin après le secret, encore encodé.
fn serve(rest: &str) -> Reply {
    let Some(path) = percent_decode(rest) else {
        return Reply::refused(400);
    };
    if let Some(name) = path.strip_prefix("__bobine/") {
        return match name {
            "bridge.js" => Reply::ok(name, BRIDGE_JS.as_bytes().to_vec(), false),
            _ => match crate::hf_vendor::file(name).and_then(|f| read(&f)) {
                Some(body) => Reply::ok(name, body, true),
                None => Reply::refused(404),
            },
        };
    }
    let Some((token, rest)) = path.split_once('/') else {
        return Reply::refused(404);
    };
    let Some(dir) = dir_of(token) else {
        return Reply::refused(404);
    };
    if !is_safe_path(rest) {
        return Reply::refused(403);
    }
    let Some(body) = inside(&dir, rest).and_then(|f| read(&f)) else {
        return Reply::refused(404);
    };
    if content_type(rest).starts_with("text/html") {
        let page = prepare_page(&String::from_utf8_lossy(&body));
        return Reply::ok(rest, page.into_bytes(), false);
    }
    Reply::ok(rest, body, false)
}

/// Le fichier `rest` du dossier, seulement s'il y est VRAIMENT (un lien vers ailleurs, même
/// par un dossier intermédiaire, est refusé) et que c'est un fichier ordinaire.
fn inside(dir: &Path, rest: &str) -> Option<PathBuf> {
    let root = dir.canonicalize().ok()?;
    let file = dir.join(rest).canonicalize().ok()?;
    let meta = std::fs::metadata(&file).ok()?;
    (file.starts_with(&root) && meta.is_file() && meta.len() <= MAX_SERVED_BYTES).then_some(file)
}

fn read(file: &Path) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take(MAX_SERVED_BYTES).read_to_end(&mut data))
        .ok()?;
    Some(data)
}

/// Page de composition préparée pour l'aperçu : pont et moteur de page d'HyperFrames chargés en
/// tête, GSAP du CDN remplacé par celui de `hf_vendor` (la CSP refuse tout réseau). Les
/// adresses sont relatives au secret : la page est servie sous `<secret>/<jeton>/`.
fn prepare_page(html: &str) -> String {
    let html = local_gsap(html);
    let scripts = "<script src=\"../__bobine/bridge.js\"></script><script src=\"../__bobine/runtime.js\"></script>";
    let lower = html.to_ascii_lowercase();
    let at = lower
        .find("<head")
        .and_then(|start| lower[start..].find('>').map(|end| start + end + 1));
    match at {
        Some(at) => format!("{}{scripts}{}", &html[..at], &html[at..]),
        None => format!("{scripts}{html}"),
    }
}

/// `https://cdn.jsdelivr.net/npm/gsap@<version>/dist/<fichier>` → `../__bobine/gsap/<fichier>` quand
/// `hf_vendor` a ce fichier ; sinon l'adresse reste (et la CSP la refuse).
fn local_gsap(html: &str) -> String {
    const CDN: &str = "https://cdn.jsdelivr.net/npm/gsap@";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(start) = rest.find(CDN) {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let end = tail.find(['"', '\'', ' ', '>']).unwrap_or(tail.len());
        let url = &tail[..end];
        let file = url.split_once("/dist/").map(|(_, f)| f).filter(|f| {
            crate::hf_vendor::FILES
                .iter()
                .any(|v| v.name == format!("gsap/{f}"))
        });
        match file {
            Some(file) => out.push_str(&format!("../__bobine/gsap/{file}")),
            None => out.push_str(url),
        }
        rest = &tail[end..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_gets_the_bridge_then_the_runtime_first_and_gsap_from_bobine() {
        let page = r#"<!doctype html><html><HEAD lang="fr"><script src="https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/gsap.min.js"></script><script src='https://cdn.jsdelivr.net/npm/gsap@3/dist/CustomEase.min.js'></script></head><body></body></html>"#;
        let prepared = prepare_page(page);
        let bridge = prepared.find("../__bobine/bridge.js").unwrap();
        let runtime = prepared.find("../__bobine/runtime.js").unwrap();
        let gsap = prepared.find("../__bobine/gsap/gsap.min.js").unwrap();
        assert!(prepared.find(r#"<HEAD lang="fr">"#).unwrap() < bridge);
        assert!(bridge < runtime && runtime < gsap);
        assert!(prepared.contains("'../__bobine/gsap/CustomEase.min.js'"));
        assert!(!prepared.contains("cdn.jsdelivr.net"));
    }

    #[test]
    fn an_unknown_gsap_file_keeps_its_address_for_the_csp_to_refuse() {
        let page = r#"<script src="https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/SplitText.min.js"></script>"#;
        assert!(
            prepare_page(page)
                .contains("https://cdn.jsdelivr.net/npm/gsap@3.15.0/dist/SplitText.min.js")
        );
    }

    #[test]
    fn only_files_inside_a_shown_composition_folder_are_served() {
        let root = std::env::temp_dir().join(format!("bobine-hf-live-{}", std::process::id()));
        let dir = root.join("page");
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("assets/a.css"), "body{}").unwrap();
        std::fs::write(root.join("secret.txt"), "secret").unwrap();
        let token = register(&dir);
        let get = |path: &str| serve(path).status;
        assert_eq!(get(&format!("{token}/assets/a.css")), 200);
        assert_eq!(get(&format!("{token}/../secret.txt")), 403);
        assert_eq!(get(&format!("{token}/%2E%2E/secret.txt")), 403);
        assert_eq!(get("0000000000000000/assets/a.css"), 404);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&root, dir.join("out")).unwrap();
            assert_eq!(get(&format!("{token}/out/secret.txt")), 404);
        }
        let reply = serve(&format!("{token}/assets/a.css"));
        let csp = &reply
            .headers
            .iter()
            .find(|(n, _)| *n == "Content-Security-Policy")
            .unwrap()
            .1;
        assert!(csp.starts_with("default-src 'none'") && !csp.contains("http"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn two_settings_of_one_page_get_two_addresses_in_the_same_folder() {
        let page = Path::new("/projets/titre/index.html");
        let a = page_url("http://127.0.0.1:1/s/", page, r#"{"t":"A"}"#, 1).unwrap();
        let b = page_url("http://127.0.0.1:1/s/", page, r#"{"t":"B"}"#, 2).unwrap();
        assert_ne!(a.split('#').next(), b.split('#').next());
        assert_eq!(a.rsplit_once('/').unwrap().0, b.rsplit_once('/').unwrap().0);
    }
}
