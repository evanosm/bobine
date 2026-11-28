//! Serveur MCP (knowledge/06, brique 3) : les outils de l'agent exposés à une IA externe
//! (Claude Desktop, Claude Code, Cursor…). Mêmes requêtes en lecture seule que l'agent
//! intégré, puis `apply_transaction` : validée en dry-run (l'erreur repart au client), puis
//! APPLIQUÉE directement. Décision de l'utilisateur (2026-11-18) : pas de clic « Appliquer »
//! pour un client MCP ; Bobine affiche ce qui a été fait, avec « Annuler » (un seul Ctrl+Z).
//! L'agent de la palette, lui, garde la prévisualisation.
//!
//! Ce module ne fait que traiter des messages JSON-RPC 2.0. Le transport (HTTP local avec
//! jeton, et le petit binaire stdio `bobine-mcp`) est dans l'app.

use crate::agent::{self, AgentHost, PROPOSE, ToolOutput, ValidProposal};
use crate::assemble::ASSEMBLE;
use crate::captions::ADD_CAPTIONS;
use crate::cut_list::CUT_LIST;
use crate::presets::APPLY_PRESET;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

/// Outil MCP qui applique une transaction.
pub const APPLY: &str = "apply_transaction";

/// Où en est une transaction appliquée par un client MCP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TransactionStatus {
    /// Dans le projet.
    Applied,
    /// Annulée par l'utilisateur (bouton « Annuler », Ctrl+Z ou Historique).
    Undone,
}

/// Ce que l'app fait des transactions des clients MCP : les appliquer (et le montrer), et
/// dire ce qu'elles sont devenues.
pub trait TransactionSink {
    /// Applique la transaction validée. Renvoie son identifiant, ou l'erreur pour le client.
    fn apply(&self, proposal: ValidProposal) -> Result<String, String>;
    fn status(&self, id: &str) -> Option<TransactionStatus>;
}

/// Version du protocole MCP annoncée si le client n'en demande pas une connue.
pub const PROTOCOL_VERSION: &str = "2025-06-18";
const KNOWN_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// Les outils MCP : les requêtes de l'agent, `apply_transaction` (à la place de
/// `propose_transaction`, même schéma) et `get_transaction_status`.
pub fn tools() -> Vec<Value> {
    let mut tools: Vec<Value> = agent::tool_definitions()
        .into_iter()
        .map(|t| {
            if t.name == PROPOSE {
                json!({
                    "name": APPLY,
                    "description": format!(
                        "Apply ONE transaction (label + commands) to the project. It is \
                        validated on a copy of the project first; if invalid, nothing changes \
                        and the error (with the schema of the faulty command) is returned so you \
                        can fix it. If valid, it is applied immediately as a single undo step, \
                        and Bobine shows the user what was done with an Undo button. Returns a \
                        `transaction_id`. Exact fields: `describe_commands`.\n{}",
                        agent::command_catalog()
                    ),
                    "inputSchema": t.input_schema,
                })
            } else if [CUT_LIST, ADD_CAPTIONS, ASSEMBLE, APPLY_PRESET].contains(&t.name.as_str()) {
                json!({
                    "name": t.name,
                    "description": format!(
                        "{} Here it is applied immediately, like {APPLY}.",
                        t.description
                    ),
                    "inputSchema": t.input_schema,
                })
            } else {
                json!({"name": t.name, "description": t.description, "inputSchema": t.input_schema})
            }
        })
        .collect();
    tools.push(json!({
        "name": "get_transaction_status",
        "description": "Status of a transaction applied with apply_transaction: `applied` (still in \
            the project) or `undone` (the user undid it).",
        "inputSchema": {
            "type": "object",
            "properties": {"transaction_id": {"type": "string"}},
            "required": ["transaction_id"]
        }
    }));
    tools
}

/// Instructions données au client à l'initialisation (règles de l'agent intégré).
fn instructions() -> String {
    "Bobine is a video editor. Use the read-only tools to inspect the timeline, then apply ONE transaction per request with apply_transaction, or cut_list for an edit made of cuts (ranges to keep or remove per clip), or apply_preset for motion design presets (entries, exits, camera moves, groups). Times you read are frame numbers at the active sequence frame rate (`*_f`). In commands, write a time as \"<frames>f\" (\"125f\") or as integer flicks (1 second = 705600000). New ids must be unique (prefix them with `mcp-`). The commands are listed in apply_transaction; describe_commands gives the exact schema of the ones you name (`all: true` for every command). The transaction is applied immediately; the user sees what was done and can undo it in one click. To check the result visually, call look_sequence: it renders the active sequence (all tracks composited) at the frames you give."
        .to_string()
}

fn result(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

/// Résultat d'outil MCP : du texte (JSON pour les données), avec `isError` si besoin.
fn tool_result(text: String, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": text}], "isError": is_error})
}

/// Le nom du client, lu dans `initialize` (affiché dans la barre du haut).
pub fn client_name(message: &Value) -> Option<String> {
    message
        .pointer("/params/clientInfo/name")
        .and_then(Value::as_str)
        .map(str::to_string)
}

/// Traite un message JSON-RPC. `None` pour une notification (pas de réponse attendue).
pub fn handle(host: &dyn AgentHost, sink: &dyn TransactionSink, message: &Value) -> Option<Value> {
    let id = message.get("id")?.clone();
    let method = message.get("method").and_then(Value::as_str).unwrap_or("");
    let params = message.get("params").cloned().unwrap_or(json!({}));
    Some(match method {
        "initialize" => {
            let asked = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or(PROTOCOL_VERSION);
            let version = if KNOWN_VERSIONS.contains(&asked) {
                asked
            } else {
                PROTOCOL_VERSION
            };
            result(
                &id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "bobine", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": instructions(),
                }),
            )
        }
        "ping" => result(&id, json!({})),
        "tools/list" => result(&id, json!({"tools": tools()})),
        "tools/call" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let input = params.get("arguments").cloned().unwrap_or(json!({}));
            result(&id, call_tool(host, sink, name, &input))
        }
        _ => error(&id, -32601, "method not found"),
    })
}

fn call_tool(host: &dyn AgentHost, sink: &dyn TransactionSink, name: &str, input: &Value) -> Value {
    match name {
        APPLY => apply(sink, agent::validate_proposal(&host.project(), input)),
        // Coupes construites par Bobine, appliquées comme `apply_transaction`.
        CUT_LIST => {
            let prefix = format!("mcp-{}", editor_core::ids::new_id());
            let proposed =
                agent::propose_cuts_on_words(&host.project(), input, &prefix, &|media| {
                    host.transcript(media).map(|t| t.words())
                });
            apply(sink, proposed.map(|(valid, _)| valid))
        }
        ADD_CAPTIONS => {
            let prefix = format!("mcp-{}", editor_core::ids::new_id());
            let proposed = agent::propose_captions(&host.project(), input, &prefix, &|media| {
                host.transcript(media).map(|t| t.words())
            });
            apply(sink, proposed.map(|(valid, _)| valid))
        }
        ASSEMBLE => {
            let prefix = format!("mcp-{}", editor_core::ids::new_id());
            let proposed = agent::propose_assembly(&host.project(), input, &prefix, &|media| {
                host.transcript(media).map(|t| t.words())
            });
            apply(sink, proposed.map(|(valid, _)| valid))
        }
        // Préréglages de motion design (0.6-E), construits par Bobine, appliqués directement.
        APPLY_PRESET => {
            let prefix = format!("mcp-{}", editor_core::ids::new_id());
            let playhead = host.ui_context().playhead;
            let proposed = agent::propose_preset(&host.project(), input, &prefix, playhead);
            apply(sink, proposed.map(|(valid, _)| valid))
        }
        "get_transaction_status" => {
            let id = input
                .get("transaction_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            match sink.status(id) {
                Some(status) => tool_result(json!({"status": status}).to_string(), false),
                None => tool_result(format!("unknown transaction `{id}`"), true),
            }
        }
        // `propose_transaction` est l'outil de l'agent intégré : pas exposé en MCP.
        PROPOSE => tool_result(format!("unknown tool `{PROPOSE}`, use `{APPLY}`"), true),
        _ => match agent::run_tool(host, name, input) {
            Ok(output) => tool_result_with_images(output),
            Err(e) => tool_result(e, true),
        },
    }
}

/// Applique une transaction validée (ou rend l'erreur de validation au client).
fn apply(sink: &dyn TransactionSink, validated: Result<ValidProposal, String>) -> Value {
    let notes = validated
        .as_ref()
        .map(|v| v.notes.clone())
        .unwrap_or_default();
    match validated.and_then(|valid| sink.apply(valid)) {
        Ok(transaction_id) => tool_result(
            json!({
                "transaction_id": transaction_id,
                "status": "applied",
                "message": format!("Applied as one undo step. The user can undo it from Bobine.{}", if notes.is_empty() { String::new() } else { format!(" Tracks fixed by Bobine: {}", notes.join(" ")) }),
            })
            .to_string(),
            false,
        ),
        Err(e) => tool_result(e, true),
    }
}

/// Résultat d'outil avec ses images (`look_sequence`) : le texte, puis un contenu `image` par
/// capture, dans l'ordre que le texte décrit.
fn tool_result_with_images(output: ToolOutput) -> Value {
    let mut content = vec![json!({"type": "text", "text": output.text})];
    content.extend(
        output.images.into_iter().map(
            |image| json!({"type": "image", "data": image.png_base64, "mimeType": "image/png"}),
        ),
    );
    json!({"content": content, "isError": false})
}
