//! Serveur MCP local (M6, knowledge/06) : HTTP sur `127.0.0.1` uniquement, avec un jeton.
//! Désactivé par défaut : aucun port n'est ouvert tant que l'utilisateur ne l'active pas.
//!
//! Le traitement des messages est dans `editor_ai::mcp` (mêmes outils que l'agent intégré).
//! Ici : le transport HTTP, le jeton, la session (un seul client à la fois), et le lien avec
//! l'UI. Une transaction valide d'un client est appliquée tout de suite (une étape
//! d'historique, origine `ai`) et l'UI affiche ce qui a été fait, avec « Annuler ».
//!
//! Pour Claude Desktop (transport stdio), le petit binaire `bobine-mcp` relaie stdin/stdout
//! vers ce serveur ; il lit le port et le jeton dans `mcp.json` (dossier de données de l'app).

use crate::agent::{AiSettings, AppHost, append_journal, load_settings};
use crate::project;
use editor_ai::agent::ValidProposal;
use editor_ai::mcp::{self, TransactionSink, TransactionStatus};
use editor_core::Command;
use editor_core::PreviewDiff;
use editor_core::editor::SnapshotId;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Taille maximale d'un message reçu (une transaction tient largement dedans).
const MAX_BODY: u64 = 2 * 1024 * 1024;

/// Fichier lu par le binaire `bobine-mcp` : adresse et jeton du serveur.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpEndpoint {
    pub url: String,
    pub token: String,
}

/// État du serveur, affiché dans les réglages et la barre du haut.
#[derive(Debug, Clone, Default, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct McpStatus {
    pub running: bool,
    pub url: Option<String>,
    pub token: Option<String>,
    /// Nom du client connecté (`initialize`), s'il y en a un.
    pub client: Option<String>,
    /// Erreur de démarrage (port déjà pris…).
    pub error: Option<String>,
    /// Activé dans les réglages mais fermé : ce compte n'est pas sur la liste du MCP.
    pub locked: bool,
    /// Chemin de la passerelle `bobine-mcp` livrée avec l'app (pour Claude Desktop), si
    /// elle est là (installée à côté de l'exécutable).
    pub bridge: Option<String>,
}

/// La passerelle stdio installée à côté de l'exécutable de l'app.
fn bridge_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let name = if cfg!(windows) {
        "bobine-mcp.exe"
    } else {
        "bobine-mcp"
    };
    let path = exe.parent()?.join(name);
    path.exists().then(|| path.to_string_lossy().into_owned())
}

/// Une transaction appliquée par un client MCP : l'UI montre ce qui a été fait, avec
/// « Annuler ».
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct McpApplied {
    pub id: String,
    pub label: String,
    /// Nom du client (`initialize`), par exemple « claude-ai ».
    pub client: Option<String>,
    pub commands: Vec<Command>,
    pub diff: PreviewDiff,
}

/// Un client MCP lit le projet (requête en lecture seule) : le curseur de l'agent, avec le nom
/// du client, désigne ce qu'il lit (V2).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct McpRead {
    pub client: Option<String>,
    pub tool: String,
    pub targets: Vec<editor_ai::context::ContextRef>,
}

struct Running {
    server: Arc<tiny_http::Server>,
    thread: Option<JoinHandle<()>>,
    port: u16,
}

#[derive(Default)]
pub struct McpServer {
    running: Mutex<Option<Running>>,
    status: Mutex<McpStatus>,
    /// Session du client connecté (un seul à la fois : le dernier `initialize` gagne).
    session: Mutex<Option<String>>,
    /// Transactions appliquées par un client : l'état d'historique qu'elles ont créé.
    transactions: Mutex<HashMap<String, SnapshotId>>,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

fn emit_status(app: &AppHandle) {
    let status = lock(&app.state::<McpServer>().status).clone();
    if let Err(e) = status.emit(app) {
        tracing::warn!(error = %e, "événement McpStatus non émis");
    }
}

/// Le jeton : gardé d'une fois sur l'autre (le client n'a pas à être reconfiguré), créé au
/// premier démarrage. 2 ULID = 160 bits d'aléa.
fn token(app: &AppHandle) -> Result<String, String> {
    let path = endpoint_path(app)?;
    if let Some(existing) = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<McpEndpoint>(&t).ok())
    {
        return Ok(existing.token);
    }
    Ok(format!(
        "{}{}",
        editor_core::ids::new_id(),
        editor_core::ids::new_id()
    )
    .to_lowercase())
}

fn endpoint_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    Ok(crate::paths::data_dir(app)?.join("mcp.json"))
}

/// Écrit `mcp.json` (adresse et jeton). Sous macOS et Linux, lisible par l'utilisateur seul
/// (droits 0600) : le jeton ne doit pas être lu par un autre compte de la machine.
fn write_endpoint(path: &std::path::Path, endpoint: &McpEndpoint) -> std::io::Result<()> {
    // Créé en 0600 dès le départ (même écriture atomique que la session du compte).
    crate::account::write_private(
        path,
        &serde_json::to_string_pretty(endpoint).unwrap_or_default(),
    )
}

/// Compare le jeton reçu au vrai en temps constant (pas de fuite par le temps de réponse).
fn token_matches(header: &str, token: &str) -> bool {
    let Some(given) = header.strip_prefix("Bearer ") else {
        return false;
    };
    let (given, token) = (given.as_bytes(), token.as_bytes());
    // La longueur du jeton n'est pas secrète ; le contenu est comparé sans s'arrêter au premier écart.
    given.len() == token.len()
        && given
            .iter()
            .zip(token)
            .fold(0u8, |diff, (a, b)| diff | (a ^ b))
            == 0
}

/// Démarre, arrête ou redémarre le serveur selon les réglages ET les droits du compte : le MCP est
/// réservé à une liste privée de comptes (`account::mcp_allowed`). Hors liste, le réglage est gardé
/// mais le serveur reste fermé (`locked`).
pub fn apply_settings(app: &AppHandle, settings: &AiSettings) {
    let state = app.state::<McpServer>();
    let enabled = settings.mcp_enabled && crate::account::mcp_allowed();
    let same_port = lock(&state.running)
        .as_ref()
        .is_some_and(|r| r.port == settings.mcp_port);
    if enabled && same_port {
        return;
    }
    stop(app);
    if enabled {
        start(app, settings.mcp_port);
    } else if settings.mcp_enabled {
        lock(&state.status).locked = true;
    }
    emit_status(app);
}

/// Après un changement du compte (connexion, droits renouvelés, déconnexion) : ouvre ou ferme le
/// serveur selon le nouveau droit.
pub fn enforce_access(app: &AppHandle) {
    apply_settings(app, &load_settings(app));
}

/// Au lancement de l'app : seulement si l'utilisateur l'a activé.
pub fn start_if_enabled(app: &AppHandle) {
    let settings = load_settings(app);
    if settings.mcp_enabled {
        apply_settings(app, &settings);
    }
}

fn start(app: &AppHandle, port: u16) {
    let state = app.state::<McpServer>();
    let token = match token(app) {
        Ok(t) => t,
        Err(e) => {
            lock(&state.status).error = Some(e);
            return;
        }
    };
    // 127.0.0.1 : jamais exposé sur le réseau.
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => Arc::new(s),
        Err(e) => {
            tracing::warn!(error = %e, port, "serveur MCP non démarré");
            *lock(&state.status) = McpStatus {
                error: Some(e.to_string()),
                ..McpStatus::default()
            };
            return;
        }
    };
    let url = format!("http://127.0.0.1:{port}/mcp");
    let endpoint = McpEndpoint {
        url: url.clone(),
        token: token.clone(),
    };
    if let Ok(path) = endpoint_path(app)
        && let Err(e) = write_endpoint(&path, &endpoint)
    {
        tracing::warn!(error = %e, "mcp.json non écrit");
    }
    let handle = app.clone();
    let listener = server.clone();
    let thread = std::thread::Builder::new()
        .name("mcp".into())
        .spawn(move || {
            // S'arrête quand `unblock` est appelé (arrêt du serveur).
            for request in listener.incoming_requests() {
                serve(&handle, &token, request);
            }
        })
        .ok();
    tracing::info!(%url, "serveur MCP démarré");
    *lock(&state.status) = McpStatus {
        running: true,
        url: Some(url),
        token: Some(endpoint.token),
        client: None,
        error: None,
        locked: false,
        bridge: bridge_path(),
    };
    *lock(&state.running) = Some(Running {
        server,
        thread,
        port,
    });
}

fn stop(app: &AppHandle) {
    let state = app.state::<McpServer>();
    let running = lock(&state.running).take();
    if let Some(mut running) = running {
        running.server.unblock();
        if let Some(thread) = running.thread.take() {
            let _ = thread.join();
        }
        tracing::info!("serveur MCP arrêté");
    }
    *lock(&state.session) = None;
    *lock(&state.status) = McpStatus::default();
}

fn header<'a>(request: &'a tiny_http::Request, name: &str) -> Option<&'a str> {
    request
        .headers()
        .iter()
        .find(|h| h.field.as_str().as_str().eq_ignore_ascii_case(name))
        .map(|h| h.value.as_str())
}

/// `127.0.0.1:47615`, `localhost`, `[::1]:80`… : vrai si l'hôte (sans le port) est local.
fn is_loopback_host(host: &str) -> bool {
    let name = if let Some(rest) = host.strip_prefix('[') {
        rest.split(']').next().unwrap_or("")
    } else {
        host.split(':').next().unwrap_or("")
    };
    matches!(name, "127.0.0.1" | "localhost" | "::1")
}

/// `http://127.0.0.1:1234` : vrai si l'origine est une page servie par la machine locale.
fn is_loopback_origin(origin: &str) -> bool {
    origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
        .is_some_and(|rest| is_loopback_host(rest.split('/').next().unwrap_or("")))
}

fn respond(request: tiny_http::Request, status: u16, body: Option<Value>, session: Option<&str>) {
    let text = body.map(|b| b.to_string()).unwrap_or_default();
    let mut response = tiny_http::Response::from_string(text).with_status_code(status);
    let mut add = |name: &str, value: &str| {
        if let Ok(h) = tiny_http::Header::from_bytes(name.as_bytes(), value.as_bytes()) {
            response.add_header(h);
        }
    };
    add("Content-Type", "application/json");
    if let Some(session) = session {
        add("Mcp-Session-Id", session);
    }
    if let Err(e) = request.respond(response) {
        tracing::debug!(error = %e, "réponse MCP non envoyée");
    }
}

/// Une requête HTTP du client.
fn serve(app: &AppHandle, token: &str, mut request: tiny_http::Request) {
    let state = app.state::<McpServer>();
    // Une page web ouverte dans un navigateur ne doit pas pouvoir parler au serveur, même
    // par un nom de domaine qui pointe vers 127.0.0.1 (« DNS rebinding ») : l'hôte demandé
    // et l'origine, s'il y en a une, doivent être la machine locale.
    let local_origin = header(&request, "Origin").is_none_or(is_loopback_origin);
    let local_host = header(&request, "Host").is_none_or(is_loopback_host);
    if !local_origin || !local_host {
        return respond(request, 403, None, None);
    }
    let authorized =
        header(&request, "Authorization").is_some_and(|value| token_matches(value, token));
    if !authorized {
        return respond(request, 401, None, None);
    }
    if request.url().split('?').next() != Some("/mcp") {
        return respond(request, 404, None, None);
    }
    let session = header(&request, "Mcp-Session-Id").map(str::to_string);
    match request.method() {
        tiny_http::Method::Post => {}
        // Fin de session demandée par le client.
        tiny_http::Method::Delete => {
            if session.is_some() && *lock(&state.session) == session {
                *lock(&state.session) = None;
                lock(&state.status).client = None;
                emit_status(app);
            }
            return respond(request, 200, None, None);
        }
        // Pas de flux SSE : toutes les réponses arrivent dans la réponse au POST.
        _ => return respond(request, 405, None, None),
    }
    let mut body = String::new();
    if request
        .as_reader()
        .take(MAX_BODY)
        .read_to_string(&mut body)
        .is_err()
    {
        return respond(request, 400, None, None);
    }
    let Ok(message) = serde_json::from_str::<Value>(&body) else {
        let error = json!({"jsonrpc": "2.0", "id": null,
            "error": {"code": -32700, "message": "parse error"}});
        return respond(request, 400, Some(error), None);
    };
    let journal = load_settings(app).journal;
    if journal {
        append_journal(app, "mcp.jsonl", "request", &message);
    }

    let initialize = message.get("method").and_then(Value::as_str) == Some("initialize");
    let current = if initialize {
        // Nouveau client : il remplace l'ancien (un seul client connecté au POC).
        let id = editor_core::ids::new_id();
        *lock(&state.session) = Some(id.clone());
        lock(&state.status).client = Some(mcp::client_name(&message).unwrap_or_default());
        emit_status(app);
        Some(id)
    } else {
        let current = lock(&state.session).clone();
        // Session inconnue (remplacée par un autre client, ou app relancée) : le client
        // doit se réinitialiser (code 404 du protocole).
        if session.is_some() && session != current {
            return respond(request, 404, None, None);
        }
        current
    };

    let host = AppHost {
        app: app.clone(),
        outline_llm: None,
        video_demand: None,
        task_cancel: None,
    };
    let sink = AppSink { app: app.clone() };
    if message.get("method").and_then(Value::as_str) == Some("tools/call") {
        let tool = message
            .pointer("/params/name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let input = message
            .pointer("/params/arguments")
            .cloned()
            .unwrap_or(Value::Null);
        let targets =
            editor_ai::context::query_targets(&tool, &input, &project::current_project(app));
        let client = lock(&state.status).client.clone();
        if let Err(e) = (McpRead {
            client,
            tool,
            targets,
        })
        .emit(app)
        {
            tracing::warn!(error = %e, "lecture MCP non signalée à l'UI");
        }
    }
    let reply = mcp::handle(&host, &sink, &message);
    if journal && let Some(reply) = &reply {
        // Les captures de `look_sequence` n'y laissent que leur taille.
        let logged = editor_ai::llm::without_image_data(reply);
        append_journal(app, "mcp.jsonl", "response", &logged);
    }
    match reply {
        Some(reply) => respond(request, 200, Some(reply), current.as_deref()),
        // Notification : accusé de réception sans contenu.
        None => respond(request, 202, None, current.as_deref()),
    }
}

/// Les transactions des clients MCP sont appliquées tout de suite (décision de
/// l'utilisateur), puis montrées dans l'UI avec « Annuler ».
struct AppSink {
    app: AppHandle,
}

impl TransactionSink for AppSink {
    fn apply(&self, proposal: ValidProposal) -> Result<String, String> {
        // Rejoue la validation sur l'état courant : rien n'est appliqué si elle échoue.
        project::apply(&self.app, &proposal.transaction).map_err(|e| e.to_string())?;
        let snapshot = project::current_snapshot(&self.app);
        let id = format!("mcp-{}", editor_core::ids::new_id().to_lowercase());
        let server = self.app.state::<McpServer>();
        lock(&server.transactions).insert(id.clone(), snapshot);
        let client = lock(&server.status).client.clone();
        let event = McpApplied {
            id: id.clone(),
            label: proposal.transaction.label,
            client,
            commands: proposal.transaction.commands,
            diff: proposal.diff,
        };
        if let Err(e) = event.emit(&self.app) {
            tracing::warn!(error = %e, "transaction MCP non signalée à l'UI");
        }
        Ok(id)
    }

    /// Appliquée tant que son état est dans l'historique, au plus tard l'état courant
    /// (sinon elle a été annulée, par le bouton, Ctrl+Z ou l'Historique).
    fn status(&self, id: &str) -> Option<TransactionStatus> {
        let snapshot = *lock(&self.app.state::<McpServer>().transactions).get(id)?;
        let history = project::history(&self.app);
        let current = history.iter().position(|h| h.current);
        let at = history.iter().position(|h| h.snapshot == snapshot);
        Some(match (at, current) {
            (Some(at), Some(current)) if at <= current => TransactionStatus::Applied,
            _ => TransactionStatus::Undone,
        })
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_mcp_status(state: State<'_, McpServer>) -> McpStatus {
    lock(&state.status).clone()
}

/// Pourquoi « Annuler » n'a rien fait (traduit par l'UI).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum McpUndoError {
    /// D'autres modifications ont suivi : annuler celle-ci les annulerait aussi.
    NotLast,
    Unknown,
}

/// « Annuler » sur la notification : un Ctrl+Z, seulement si la transaction est encore la
/// dernière action (sinon on annulerait aussi ce que l'utilisateur a fait depuis).
#[tauri::command]
#[specta::specta]
pub fn undo_mcp_transaction(id: String, app: AppHandle) -> Result<(), McpUndoError> {
    let snapshot = *lock(&app.state::<McpServer>().transactions)
        .get(&id)
        .ok_or(McpUndoError::Unknown)?;
    if project::current_snapshot(&app) != snapshot {
        return Err(McpUndoError::NotLast);
    }
    project::undo(app).map_err(|_| McpUndoError::Unknown)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_the_exact_bearer_token_is_accepted() {
        use super::token_matches;
        assert!(token_matches("Bearer abc", "abc"));
        assert!(!token_matches("Bearer abd", "abc"));
        assert!(!token_matches("Bearer abcd", "abc"));
        assert!(!token_matches("abc", "abc"));
    }

    /// Le serveur désactivé n'ouvre aucun port : rien n'écoute sur le port par défaut tant
    /// que `start` n'a pas été appelé (le lancement de l'app n'appelle que `start_if_enabled`).
    #[test]
    fn only_loopback_hosts_and_origins_are_accepted() {
        use super::{is_loopback_host, is_loopback_origin};
        assert!(is_loopback_host("127.0.0.1:47615"));
        assert!(is_loopback_host("localhost"));
        assert!(is_loopback_host("[::1]:47615"));
        assert!(!is_loopback_host("localhost.evil.com"));
        assert!(!is_loopback_host("127.0.0.1.evil.com:80"));
        assert!(is_loopback_origin("http://localhost:3000"));
        assert!(!is_loopback_origin("http://localhost.evil.com"));
        assert!(!is_loopback_origin("https://evil.com"));
    }

    /// Désactivé par défaut. Le seul endroit qui ouvre un port est `start`, appelé par
    /// `apply_settings` uniquement quand `mcp_enabled` est vrai (lancement compris :
    /// `start_if_enabled`). Ne pas tester le port réel : un serveur actif sur la machine de
    /// dev le prendrait.
    #[test]
    fn mcp_server_is_disabled_by_default() {
        let defaults = crate::agent::AiSettings::default();
        assert!(!defaults.mcp_enabled);
        let old_file: crate::agent::AiSettings = serde_json::from_str("{}").unwrap_or_default();
        assert!(!old_file.mcp_enabled);
    }
}
