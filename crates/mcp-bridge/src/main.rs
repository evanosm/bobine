//! `bobine-mcp` : relaie un client MCP stdio (Claude Desktop) vers le serveur MCP HTTP local
//! de Bobine. Voir `README.md`. Aucune logique MCP ici : on transmet, ligne par ligne.

use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

/// Identifiant de l'app (tauri.conf.json) : nom du dossier de données.
const APP_IDENTIFIER: &str = "dev.editor.poc";

#[derive(Deserialize)]
struct Endpoint {
    url: String,
    token: String,
}

/// Dossier de données de l'app, comme Tauri le calcule (`app_data_dir`).
fn data_dir() -> Option<PathBuf> {
    let home = || std::env::var_os("HOME").map(PathBuf::from);
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library/Application Support"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| home().map(|h| h.join(".local/share")))
    };
    base.map(|b| b.join(APP_IDENTIFIER))
}

/// Relu à chaque message : Bobine peut avoir été lancée (ou le port changé) entre-temps.
fn endpoint() -> Result<Endpoint, String> {
    let path = std::env::var_os("BOBINE_MCP_CONFIG")
        .map(PathBuf::from)
        .or_else(|| data_dir().map(|d| d.join("mcp.json")))
        .ok_or("data directory not found")?;
    let text = std::fs::read_to_string(&path).map_err(|_| {
        "Bobine's MCP server was never enabled (Settings > AI > MCP server).".to_string()
    })?;
    serde_json::from_str(&text).map_err(|e| e.to_string())
}

/// Réponse d'erreur JSON-RPC pour un message qui attend une réponse.
fn error_reply(message: &Value, text: &str) -> Option<Value> {
    let id = message.get("id")?;
    Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": text}}))
}

fn main() {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(60)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let mut session: Option<String> = None;
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        // Certains shells (PowerShell) ajoutent un BOM UTF-8 en tête du flux.
        let line = line.trim_start_matches('\u{feff}');
        if line.trim().is_empty() {
            continue;
        }
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            eprintln!("bobine-mcp: invalid JSON on stdin");
            continue;
        };
        let reply = match forward(&agent, &message, &mut session) {
            Ok(reply) => reply,
            Err(e) => {
                eprintln!("bobine-mcp: {e}");
                error_reply(&message, &e)
            }
        };
        if let Some(reply) = reply {
            // Une réponse par ligne (transport stdio de MCP).
            if writeln!(stdout, "{reply}")
                .and_then(|()| stdout.flush())
                .is_err()
            {
                break;
            }
        }
    }
}

fn forward(
    agent: &ureq::Agent,
    message: &Value,
    session: &mut Option<String>,
) -> Result<Option<Value>, String> {
    let endpoint = endpoint()?;
    // Deux essais : si la session a expiré (Bobine relancée, autre client connecté), on
    // renvoie le message sans session, ce que le serveur accepte.
    for _ in 0..2 {
        let mut request = agent
            .post(&endpoint.url)
            .header("Authorization", &format!("Bearer {}", endpoint.token))
            .header("Accept", "application/json, text/event-stream");
        if let Some(id) = session.as_deref() {
            request = request.header("Mcp-Session-Id", id);
        }
        let mut response = request.send_json(message).map_err(|_| {
            "Bobine is not running, or its MCP server is disabled (Settings > AI).".to_string()
        })?;
        if let Some(id) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|v| v.to_str().ok())
        {
            *session = Some(id.to_string());
        }
        match response.status().as_u16() {
            202 => return Ok(None),
            200 => {
                return response
                    .body_mut()
                    .read_json::<Value>()
                    .map(Some)
                    .map_err(|e| e.to_string());
            }
            401 => return Err("invalid token: restart the MCP client".into()),
            404 => *session = None,
            status => return Err(format!("HTTP {status}")),
        }
    }
    Err("session refused by Bobine".into())
}
