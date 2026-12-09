//! Le Chromium sans fenêtre d'HyperFrames, piloté par son protocole DevTools (`hf_live`).
//!
//! Lancé par Bobine avec le GPU (sans lui, les flous des scènes coûtent 660 ms par image), son bac
//! à sable, aucun nom résolu hors de `127.0.0.1` et un profil jetable. Sous Unix, un `sh` le garde :
//! quand Bobine se ferme ou plante, son entrée se ferme et le `sh` arrête Chromium.
//! Une connexion WebSocket par page, synchrone : chaque fil de capture a la sienne.

use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

/// Délai d'une réponse de Chromium (une capture prend 30 à 60 ms).
const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// Chromium d'HyperFrames : `BOBINE_HF_CHROME`, sinon celui qu'HyperFrames a téléchargé dans son
/// cache (`~/.cache/hyperframes/chrome/chrome-headless-shell/<version>/<plateforme>/`). Le lot 2f
/// le livrera avec le programme de rendu.
pub fn find() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("BOBINE_HF_CHROME") {
        return Some(PathBuf::from(path)).filter(|p| p.is_file());
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let root = Path::new(&home).join(".cache/hyperframes/chrome/chrome-headless-shell");
    let program = if cfg!(windows) {
        "chrome-headless-shell.exe"
    } else {
        "chrome-headless-shell"
    };
    let mut found: Vec<PathBuf> = std::fs::read_dir(&root)
        .ok()?
        .flatten()
        .flat_map(|version| std::fs::read_dir(version.path()).into_iter().flatten())
        .flatten()
        .map(|platform| platform.path().join(program))
        .filter(|p| p.is_file())
        .collect();
    // La version la plus récente (les dossiers portent le numéro de version).
    found.sort();
    found.pop()
}

pub struct Browser {
    child: Child,
    port: u16,
    profile: PathBuf,
}

impl Browser {
    pub fn launch(program: &Path) -> Result<Browser, String> {
        remove_orphan_profiles();
        let profile = std::env::temp_dir().join(format!("bobine-hf-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&profile);
        std::fs::create_dir_all(&profile).map_err(|e| e.to_string())?;
        let mut args: Vec<String> = vec![
            "--remote-debugging-port=0".into(),
            format!("--user-data-dir={}", profile.display()),
            "--no-first-run".into(),
            "--no-default-browser-check".into(),
            "--hide-scrollbars".into(),
            "--mute-audio".into(),
            "--force-color-profile=srgb".into(),
            "--enable-gpu".into(),
            "--ignore-gpu-blocklist".into(),
            "--enable-gpu-rasterization".into(),
            // Une page reçue est hostile : aucun autre nom que 127.0.0.1 ne se résout.
            "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1".into(),
            "--disable-background-networking".into(),
            "--disable-component-update".into(),
            "--disable-sync".into(),
            "--disable-extensions".into(),
            // Pages jamais affichées : sans ça, Chromium ralentit leurs minuteries et leurs images.
            "--disable-background-timer-throttling".into(),
            "--disable-renderer-backgrounding".into(),
            "--disable-backgrounding-occluded-windows".into(),
            "about:blank".into(),
        ];
        if cfg!(target_os = "macos") {
            args.insert(0, "--use-angle=metal".into());
        }
        let mut command = if cfg!(unix) {
            // `$0` = nom du `sh`, `$@` = Chromium et ses arguments.
            let mut sh = Command::new("sh");
            sh.arg("-c")
                .arg(r#""$@" </dev/null >/dev/null 2>&1 & pid=$!; read _; kill $pid"#)
                .arg("bobine-hf-live")
                .arg(program)
                .args(&args);
            sh
        } else {
            let mut chrome = Command::new(program);
            chrome
                .args(&args)
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            chrome
        };
        let child = command
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let mut browser = Browser {
            child,
            port: 0,
            profile,
        };
        browser.port = browser.wait_port()?;
        Ok(browser)
    }

    /// Chromium écrit son port dans `DevToolsActivePort` du profil une fois prêt.
    fn wait_port(&mut self) -> Result<u16, String> {
        let file = self.profile.join("DevToolsActivePort");
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(15) {
            if let Ok(text) = std::fs::read_to_string(&file)
                && let Some(port) = text.lines().next().and_then(|l| l.trim().parse().ok())
            {
                return Ok(port);
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!("Chromium arrêté au lancement ({status})"));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("Chromium ne répond pas".into())
    }

    /// Nouvel onglet vide et sa connexion.
    pub fn new_page(&self) -> Result<Page, String> {
        let answer = http_put(self.port, "/json/new?about:blank")?;
        let target: Value = serde_json::from_str(&answer).map_err(|e| e.to_string())?;
        let id = target["id"].as_str().ok_or("onglet sans identifiant")?;
        let path = format!("/devtools/page/{id}");
        let stream = TcpStream::connect(("127.0.0.1", self.port)).map_err(|e| e.to_string())?;
        stream
            .set_read_timeout(Some(CALL_TIMEOUT))
            .map_err(|e| e.to_string())?;
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        let url = format!("ws://127.0.0.1:{}{path}", self.port);
        let (ws, _) = tungstenite::client(url.as_str(), stream).map_err(|e| e.to_string())?;
        Ok(Page { ws, next: 0 })
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Entrée fermée : le `sh` arrête Chromium (sous Windows, on l'arrête nous-mêmes).
        drop(self.child.stdin.take());
        if cfg!(windows) {
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.profile);
    }
}

/// Profils laissés par une session finie : l'app qui se ferme ne libère pas le sien (Chromium,
/// lui, est arrêté par le `sh`). Retirés quand leur processus n'existe plus (Unix : `kill -0`).
fn remove_orphan_profiles() {
    if !cfg!(unix) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name
            .to_str()
            .and_then(|n| n.strip_prefix("bobine-hf-live-"))
            .and_then(|p| p.parse::<u32>().ok())
        else {
            continue;
        };
        let alive = Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !alive {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// `PUT` sur le point d'entrée HTTP de DevTools (Chromium refuse `GET` pour `/json/new`).
fn http_put(port: u16, path: &str) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).map_err(|e| e.to_string())?;
    stream
        .set_read_timeout(Some(CALL_TIMEOUT))
        .map_err(|e| e.to_string())?;
    write!(
        stream,
        "PUT {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
    .map_err(|e| e.to_string())?;
    // Chromium garde la connexion ouverte : on lit jusqu'à la longueur annoncée, pas la fin du flux.
    let mut answer: Vec<u8> = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        answer.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&answer);
        if let Some((head, body)) = text.split_once("\r\n\r\n") {
            let length = head
                .lines()
                .find_map(|l| {
                    let (name, value) = l.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())?
                })
                .unwrap_or(usize::MAX);
            if body.len() >= length || read == 0 {
                if !head.starts_with("HTTP/1.1 200") {
                    return Err(head.lines().next().unwrap_or_default().to_owned());
                }
                return Ok(body.to_owned());
            }
        }
        if read == 0 {
            return Err("réponse illisible".into());
        }
    }
}

/// Échec d'un échange avec Chromium.
#[derive(Debug)]
pub enum Fault {
    /// La page a répondu par une erreur (page absente, exception) : la connexion reste bonne.
    Page(String),
    /// Pas de réponse à temps : la page tourne peut-être en boucle.
    Timeout,
    /// Connexion perdue : Chromium s'est arrêté.
    Link(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fault::Page(e) => write!(f, "{e}"),
            Fault::Timeout => write!(f, "pas de réponse"),
            Fault::Link(e) => write!(f, "connexion perdue : {e}"),
        }
    }
}

fn link(e: tungstenite::Error) -> Fault {
    match e {
        tungstenite::Error::Io(io)
            if matches!(
                io.kind(),
                std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
            ) =>
        {
            Fault::Timeout
        }
        e => Fault::Link(e.to_string()),
    }
}

pub struct Page {
    ws: WebSocket<TcpStream>,
    next: u64,
}

impl Page {
    /// Envoie une commande et attend SA réponse (les événements sont ignorés).
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value, Fault> {
        self.next += 1;
        let id = self.next;
        let text = json!({ "id": id, "method": method, "params": params }).to_string();
        self.ws.send(Message::text(text)).map_err(link)?;
        loop {
            let Message::Text(text) = self.ws.read().map_err(link)? else {
                continue;
            };
            let mut answer: Value =
                serde_json::from_str(text.as_str()).map_err(|e| Fault::Link(e.to_string()))?;
            if answer["id"].as_u64() != Some(id) {
                continue;
            }
            if let Some(error) = answer.get("error") {
                return Err(Fault::Page(format!("{method} : {error}")));
            }
            return Ok(answer["result"].take());
        }
    }

    /// Évalue `expression` dans la page (promesse attendue) ; renvoie sa valeur.
    pub fn eval(&mut self, expression: &str) -> Result<Value, Fault> {
        let mut result = self.call(
            "Runtime.evaluate",
            json!({ "expression": expression, "awaitPromise": true, "returnByValue": true }),
        )?;
        if let Some(e) = result.get("exceptionDetails") {
            return Err(Fault::Page(format!("exception : {e}")));
        }
        Ok(result["result"]["value"].take())
    }
}
