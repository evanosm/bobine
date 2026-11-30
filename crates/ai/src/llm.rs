//! Appels aux LLM en BYOK (knowledge/06, brique 3) : Anthropic, OpenAI et toute API
//! compatible OpenAI (Ollama, LM Studio en local).
//!
//! Le module ne connaît que des requêtes et des réponses JSON. Le réseau passe par le trait
//! [`Transport`] : l'app utilise [`HttpTransport`], les tests une réponse enregistrée.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use std::time::Duration;

/// Le fournisseur du modèle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    /// Toute API compatible OpenAI : Ollama, LM Studio, vLLM…
    OpenAiCompatible,
}

impl ProviderKind {
    pub fn default_base_url(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            // Ollama par défaut (LM Studio : http://localhost:1234/v1).
            ProviderKind::OpenAiCompatible => "http://localhost:11434/v1",
        }
    }

    /// Modèle proposé par défaut (vide : l'utilisateur doit le choisir).
    pub fn default_model(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "claude-opus-5-5",
            ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => "",
        }
    }

    /// Une clé API est-elle obligatoire ? (Un modèle local n'en a pas besoin.)
    pub fn needs_key(self) -> bool {
        self != ProviderKind::OpenAiCompatible
    }
}

/// De quoi joindre un modèle.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmConfig {
    pub provider: ProviderKind,
    pub model: String,
    pub base_url: String,
    pub api_key: Option<String>,
    /// Identifiant de la demande (un UUID par message de l'utilisateur), envoyé au proxy de
    /// crédits sur chaque appel de la demande (`x-bobine-demand-id`) : le serveur arrondit
    /// une seule fois par demande. `None` hors du proxy.
    pub demand_id: Option<String>,
}

/// En-tête qui relie les appels d'une même demande au proxy de crédits.
pub const DEMAND_ID_HEADER: &str = "x-bobine-demand-id";

/// Un outil proposé au modèle.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    /// Schéma JSON des arguments (un objet).
    pub input_schema: Value,
}

/// Un appel d'outil demandé par le modèle.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Value,
}

/// La réponse renvoyée au modèle pour un appel d'outil.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolResult {
    pub id: String,
    pub content: String,
    pub is_error: bool,
    /// Images jointes au texte (`look_sequence`), dans l'ordre où le texte les décrit.
    pub images: Vec<ToolImage>,
}

/// Une image donnée au modèle, encodée en base64 une seule fois, à la création. JPEG pour les
/// images de la séquence (le proxy de crédits refuse une requête de plus de 1 Mo ; un PNG d'image
/// de vidéo pèse 250 à 400 Ko à 512 px), PNG pour les tests et les images synthétiques.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ToolImage {
    pub width: u32,
    pub height: u32,
    /// `image/png` ou `image/jpeg`.
    pub media_type: &'static str,
    pub data_base64: String,
}

impl ToolImage {
    pub fn png(width: u32, height: u32, png: &[u8]) -> ToolImage {
        ToolImage::encoded(width, height, "image/png", png)
    }

    pub fn jpeg(width: u32, height: u32, jpeg: &[u8]) -> ToolImage {
        ToolImage::encoded(width, height, "image/jpeg", jpeg)
    }

    fn encoded(width: u32, height: u32, media_type: &'static str, bytes: &[u8]) -> ToolImage {
        use base64::Engine;
        ToolImage {
            width,
            height,
            media_type,
            data_base64: base64::engine::general_purpose::STANDARD.encode(bytes),
        }
    }
}

/// Texte mis à la place des images d'un tour plus ancien : une image n'est envoyée qu'une
/// fois au modèle, puis effacée de l'historique (perception-v1, §8 : payée une seule fois).
const IMAGE_ALREADY_SEEN: &str = "[The images of this result were shown once and removed to save tokens; call the tool again to see them.]";

/// Le contenu d'un résultat d'outil, avec la note qui remplace ses images si elles ont déjà
/// été vues.
fn result_text(result: &ToolResult, images_shown: bool) -> String {
    if result.images.is_empty() || images_shown {
        result.content.clone()
    } else {
        format!("{}\n{IMAGE_ALREADY_SEEN}", result.content)
    }
}

/// Rang du dernier tour de résultats d'outils : seules ses images partent avec la requête.
fn last_results_turn(turns: &[Turn]) -> Option<usize> {
    turns
        .iter()
        .rposition(|t| matches!(t, Turn::ToolResults(_)))
}

/// Copie d'une requête ou d'une réponse pour le journal local : chaque image en base64
/// (Anthropic, OpenAI, MCP) remplacée par sa taille. Sans ça, une capture pèse des centaines
/// de Ko par ligne de journal.
pub fn without_image_data(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, v)| {
                    let replaced = match v.as_str() {
                        Some(text)
                            if (key == "data" && text.len() > 256)
                                || (key == "url" && text.starts_with("data:")) =>
                        {
                            Value::String(format!("<image, {} base64 chars>", text.len()))
                        }
                        _ => without_image_data(v),
                    };
                    (key.clone(), replaced)
                })
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.iter().map(without_image_data).collect()),
        other => other.clone(),
    }
}

/// Un tour de conversation, indépendant du fournisseur.
#[derive(Debug, Clone, PartialEq)]
pub enum Turn {
    User(String),
    /// Message du modèle, gardé tel quel (`raw`) pour le lui renvoyer sans rien changer :
    /// Anthropic exige de recevoir ses blocs de réflexion intacts.
    Assistant {
        raw: Value,
    },
    ToolResults(Vec<ToolResult>),
}

/// Pourquoi le modèle s'est arrêté.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StopReason {
    EndTurn,
    ToolUse,
    MaxTokens,
    /// Le modèle a décliné la demande (classifieurs de sécurité).
    Refusal,
    Other(String),
}

/// Tokens consommés par un appel (ou cumulés sur une demande).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Usage {
    /// Entrée facturée plein tarif (hors cache).
    pub input_tokens: u32,
    pub output_tokens: u32,
    /// Entrée lue dans le cache de prompt (Anthropic : 10 % du tarif).
    pub cache_read_tokens: u32,
    /// Entrée écrite dans le cache (Anthropic : 125 % du tarif).
    pub cache_write_tokens: u32,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
        self.cache_write_tokens += other.cache_write_tokens;
    }

    /// Toute l'entrée, cache compris.
    pub fn total_input(&self) -> u32 {
        self.input_tokens + self.cache_read_tokens + self.cache_write_tokens
    }
}

/// Une réponse du modèle, décodée.
#[derive(Debug, Clone, PartialEq)]
pub struct LlmReply {
    pub text: String,
    pub calls: Vec<ToolCall>,
    /// Le message du modèle, à remettre dans la conversation (`Turn::Assistant`).
    pub raw: Value,
    pub stop: StopReason,
    pub usage: Usage,
    /// Ce que le proxy de crédits a décompté (champ `bobine` de la réponse) ; `None` ailleurs.
    pub credits: Option<CreditReceipt>,
}

/// Décompte du proxy de crédits, renvoyé avec chaque appel (champ `bobine` du corps ; les
/// mêmes valeurs sont dans les en-têtes `x-bobine-credits-*`, que le transport ne lit pas).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
pub struct CreditReceipt {
    /// Crédits de toute la demande jusqu'ici (tous ses appels, arrondis une fois).
    pub demand_credits: u32,
    /// Solde du compte après cet appel (mois et packs).
    pub credits_remaining: u32,
}

/// Lit le champ `bobine` d'une réponse du proxy, ou `None` s'il manque ou est mal formé.
pub fn credit_receipt(body: &Value) -> Option<CreditReceipt> {
    let bobine = body.get("bobine")?;
    let read = |name: &str| {
        bobine
            .get(name)
            .and_then(Value::as_u64)
            .and_then(|v| u32::try_from(v).ok())
    };
    Some(CreditReceipt {
        demand_credits: read("demand_credits")?,
        credits_remaining: read("credits_remaining")?,
    })
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum LlmError {
    #[error("network: {0}")]
    Network(String),
    #[error("HTTP {status}: {message}")]
    Http { status: u16, message: String },
    #[error("unexpected response: {0}")]
    BadResponse(String),
    #[error("missing API key")]
    MissingKey,
    #[error("no model selected")]
    MissingModel,
}

/// Une requête HTTP POST JSON prête à partir.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// Envoi d'une requête. Remplacé par une réponse enregistrée dans les tests (aucun réseau).
pub trait Transport {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError>;
}

/// Le vrai transport HTTP (TLS rustls, synchrone : appelé depuis une tâche de fond).
pub struct HttpTransport {
    agent: ureq::Agent,
}

impl HttpTransport {
    pub fn new(timeout: Duration) -> HttpTransport {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(timeout))
            // On veut lire le message d'erreur du fournisseur, pas une erreur générique.
            .http_status_as_error(false)
            .build()
            .new_agent();
        HttpTransport { agent }
    }
}

impl Transport for HttpTransport {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        let mut call = self.agent.post(&request.url);
        for (name, value) in &request.headers {
            call = call.header(name, value);
        }
        let mut response = call
            .send_json(&request.body)
            .map_err(|e| LlmError::Network(e.to_string()))?;
        let status = response.status().as_u16();
        let body: Value = response
            .body_mut()
            .read_json()
            .map_err(|e| LlmError::BadResponse(e.to_string()))?;
        if status >= 400 {
            return Err(LlmError::Http {
                status,
                message: error_message(&body),
            });
        }
        Ok(body)
    }
}

/// Le message d'erreur lisible d'une réponse d'erreur (même forme chez les deux fournisseurs).
fn error_message(body: &Value) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| body.to_string())
}

/// Version de l'API Anthropic utilisée.
const ANTHROPIC_VERSION: &str = "2026-10-21";
/// Si un classifieur de sécurité décline la demande, l'API la relance elle-même sur le
/// modèle de repli recommandé (paramètre `fallbacks`), au lieu de renvoyer un refus.
const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";
/// Plafond de tokens générés par appel (une transaction tient largement dedans).
const MAX_OUTPUT_TOKENS: u32 = 16_000;
/// Effort de Bob (`output_config.effort`) sur `bobine-agent` (Sonnet 5.5, `high` par défaut) et
/// `bobine-edit` (Opus 5.5) : `medium` réfléchit et écrit moins qu'`high` (la sortie coûte 5
/// fois l'entrée) sans perdre en justesse sur une transaction. Le proxy de crédits relaie
/// seulement `low`, `medium` et `high`. On n'envoie JAMAIS `thinking` ni `budget_tokens` :
/// la réflexion reste celle que le modèle règle lui-même selon l'effort.
pub const AGENT_EFFORT: &str = "medium";
/// Effort du tier léger (`bobine-light`, Haiku 5.5) : tâches courtes et cadrées.
pub const LIGHT_EFFORT: &str = "low";

/// L'effort à demander pour ce modèle, ou `None` s'il ne le prend pas (Haiku en direct,
/// modèles inconnus).
fn effort_for(model: &str) -> Option<&'static str> {
    match model {
        "bobine-light" => Some(LIGHT_EFFORT),
        "bobine-agent" | "bobine-edit" | "claude-opus-5-5" | "claude-sonnet-5-5" => {
            Some(AGENT_EFFORT)
        }
        _ => None,
    }
}

fn base_url(config: &LlmConfig) -> String {
    let base = if config.base_url.trim().is_empty() {
        config.provider.default_base_url()
    } else {
        config.base_url.trim()
    };
    base.trim_end_matches('/').to_string()
}

/// Construit la requête pour le fournisseur choisi.
pub fn build_request(
    config: &LlmConfig,
    system: &str,
    tools: &[ToolDef],
    turns: &[Turn],
) -> Result<HttpRequest, LlmError> {
    if config.model.trim().is_empty() {
        return Err(LlmError::MissingModel);
    }
    let key = config.api_key.clone().filter(|k| !k.trim().is_empty());
    if config.provider.needs_key() && key.is_none() {
        return Err(LlmError::MissingKey);
    }
    match config.provider {
        ProviderKind::Anthropic => Ok(anthropic_request(config, key, system, tools, turns)),
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => {
            Ok(openai_request(config, key, system, tools, turns))
        }
    }
}

fn anthropic_request(
    config: &LlmConfig,
    key: Option<String>,
    system: &str,
    tools: &[ToolDef],
    turns: &[Turn],
) -> HttpRequest {
    let mut messages = Vec::new();
    let last_results = last_results_turn(turns);
    for (index, turn) in turns.iter().enumerate() {
        match turn {
            Turn::User(text) => messages.push(json!({"role": "user", "content": text})),
            Turn::Assistant { raw } => {
                messages.push(json!({"role": "assistant", "content": raw}));
            }
            // Tous les résultats d'un même tour vont dans UN message utilisateur.
            Turn::ToolResults(results) => {
                let show_images = Some(index) == last_results;
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|r| {
                        let text = result_text(r, show_images);
                        // Avec des images : un bloc texte puis un bloc image par capture.
                        let content = if show_images && !r.images.is_empty() {
                            let mut parts = vec![json!({"type": "text", "text": text})];
                            parts.extend(r.images.iter().map(|image| {
                                json!({"type": "image", "source": {"type": "base64",
                                    "media_type": image.media_type, "data": image.data_base64}})
                            }));
                            Value::Array(parts)
                        } else {
                            Value::String(text)
                        };
                        json!({
                            "type": "tool_result",
                            "tool_use_id": r.id,
                            "content": content,
                            "is_error": r.is_error,
                        })
                    })
                    .collect();
                messages.push(json!({"role": "user", "content": blocks}));
            }
        }
    }
    let tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "input_schema": t.input_schema,
            })
        })
        .collect();
    let mut body = json!({
        "model": config.model,
        "max_tokens": MAX_OUTPUT_TOKENS,
        // Règles et outils (le préfixe, identique d'une demande à l'autre) gardés une heure en cache :
        // deux demandes à plus de 5 min d'écart ne les réécrivent plus (plan sobriété, perception §8.1).
        "system": [{"type": "text", "text": system,
            "cache_control": {"type": "ephemeral", "ttl": "1h"}}],
        "tools": tools,
        "messages": messages,
        // Cache de prompt : les outils, le prompt système et le début de la conversation sont
        // relus depuis le cache aux appels suivants de la boucle.
        "cache_control": {"type": "ephemeral"},
    });
    if let Some(effort) = effort_for(&config.model) {
        body["output_config"] = json!({"effort": effort});
    }
    let mut headers = vec![
        (
            "anthropic-version".to_string(),
            ANTHROPIC_VERSION.to_string(),
        ),
        ("x-api-key".to_string(), key.unwrap_or_default()),
    ];
    if let Some(demand) = &config.demand_id {
        headers.push((DEMAND_ID_HEADER.to_string(), demand.clone()));
    }
    // Modèle de repli côté serveur : seulement pour les modèles qui le proposent.
    if supports_fallbacks(&config.model) {
        body["fallbacks"] = json!("default");
        headers.push((
            "anthropic-beta".to_string(),
            ANTHROPIC_FALLBACK_BETA.to_string(),
        ));
    }
    HttpRequest {
        url: format!("{}/v1/messages", base_url(config)),
        headers,
        body,
    }
}

/// Modèles pour lesquels l'API propose `fallbacks: "default"`.
fn supports_fallbacks(model: &str) -> bool {
    matches!(
        model,
        "claude-opus-5-5"
            | "claude-opus-5"
            | "claude-sonnet-5-5"
            | "claude-fable-5"
            | "claude-fable-5-1"
            | "claude-fable-5-2"
    )
}

fn openai_request(
    config: &LlmConfig,
    key: Option<String>,
    system: &str,
    tools: &[ToolDef],
    turns: &[Turn],
) -> HttpRequest {
    let mut messages = vec![json!({"role": "system", "content": system})];
    let last_results = last_results_turn(turns);
    for (index, turn) in turns.iter().enumerate() {
        match turn {
            Turn::User(text) => messages.push(json!({"role": "user", "content": text})),
            Turn::Assistant { raw } => messages.push(raw.clone()),
            // Chez OpenAI, un message `tool` par résultat.
            Turn::ToolResults(results) => {
                let show_images = Some(index) == last_results;
                for r in results {
                    let text = result_text(r, show_images);
                    let content = if r.is_error {
                        format!("ERROR: {text}")
                    } else {
                        text
                    };
                    messages.push(json!({
                        "role": "tool",
                        "tool_call_id": r.id,
                        "content": content,
                    }));
                }
                // Un message `tool` ne porte que du texte : les images suivent dans un message
                // utilisateur.
                let images: Vec<Value> = results
                    .iter()
                    .filter(|_| show_images)
                    .flat_map(|r| r.images.iter())
                    .map(|image| {
                        json!({"type": "image_url", "image_url":
                            {"url": format!("data:{};base64,{}", image.media_type, image.data_base64)}})
                    })
                    .collect();
                if !images.is_empty() {
                    let mut content = vec![json!({"type": "text",
                        "text": "Images returned by the tool results above, in order."})];
                    content.extend(images);
                    messages.push(json!({"role": "user", "content": content}));
                }
            }
        }
    }
    let tools: Vec<Value> = tools
        .iter()
        .map(|t| {
            json!({
                "type": "function",
                "function": {
                    "name": t.name,
                    "description": t.description,
                    "parameters": t.input_schema,
                }
            })
        })
        .collect();
    let mut headers = Vec::new();
    if let Some(key) = key {
        headers.push(("authorization".to_string(), format!("Bearer {key}")));
    }
    HttpRequest {
        url: format!("{}/chat/completions", base_url(config)),
        headers,
        body: json!({
            "model": config.model,
            "messages": messages,
            "tools": tools,
        }),
    }
}

/// Décode la réponse du fournisseur.
pub fn parse_response(provider: ProviderKind, body: &Value) -> Result<LlmReply, LlmError> {
    match provider {
        ProviderKind::Anthropic => parse_anthropic(body),
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => parse_openai(body),
    }
}

fn as_u32(value: Option<&Value>) -> u32 {
    value
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .unwrap_or(0)
}

fn parse_anthropic(body: &Value) -> Result<LlmReply, LlmError> {
    let content = body
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| LlmError::BadResponse("no content".into()))?;
    let mut text = String::new();
    let mut calls = Vec::new();
    for block in content {
        match block.get("type").and_then(Value::as_str) {
            Some("text") => text.push_str(block["text"].as_str().unwrap_or_default()),
            Some("tool_use") => calls.push(ToolCall {
                id: block["id"].as_str().unwrap_or_default().to_string(),
                name: block["name"].as_str().unwrap_or_default().to_string(),
                input: block["input"].clone(),
            }),
            // Réflexion et autres blocs : gardés dans `raw`, pas affichés.
            _ => {}
        }
    }
    let stop = match body.get("stop_reason").and_then(Value::as_str) {
        Some("end_turn") | Some("stop_sequence") => StopReason::EndTurn,
        Some("tool_use") => StopReason::ToolUse,
        Some("max_tokens") => StopReason::MaxTokens,
        Some("refusal") => StopReason::Refusal,
        other => StopReason::Other(other.unwrap_or_default().to_string()),
    };
    let usage = Usage {
        input_tokens: as_u32(body.pointer("/usage/input_tokens")),
        output_tokens: as_u32(body.pointer("/usage/output_tokens")),
        cache_read_tokens: as_u32(body.pointer("/usage/cache_read_input_tokens")),
        cache_write_tokens: as_u32(body.pointer("/usage/cache_creation_input_tokens")),
    };
    Ok(LlmReply {
        text,
        calls,
        raw: Value::Array(content.clone()),
        stop,
        usage,
        credits: credit_receipt(body),
    })
}

fn parse_openai(body: &Value) -> Result<LlmReply, LlmError> {
    let choice = body
        .pointer("/choices/0")
        .ok_or_else(|| LlmError::BadResponse("no choices".into()))?;
    let message = choice
        .get("message")
        .ok_or_else(|| LlmError::BadResponse("no message".into()))?;
    let text = message
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let mut calls = Vec::new();
    for call in message
        .get("tool_calls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        // Les arguments arrivent en texte JSON. Un JSON invalide devient une chaîne : l'agent
        // renverra une erreur au modèle, qui corrigera.
        let arguments = call
            .pointer("/function/arguments")
            .and_then(Value::as_str)
            .unwrap_or("{}");
        let input = serde_json::from_str(arguments)
            .unwrap_or_else(|_| Value::String(arguments.to_string()));
        calls.push(ToolCall {
            id: call["id"].as_str().unwrap_or_default().to_string(),
            name: call
                .pointer("/function/name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            input,
        });
    }
    let stop = match choice.get("finish_reason").and_then(Value::as_str) {
        Some("stop") => StopReason::EndTurn,
        Some("tool_calls") => StopReason::ToolUse,
        Some("length") => StopReason::MaxTokens,
        Some("content_filter") => StopReason::Refusal,
        other => StopReason::Other(other.unwrap_or_default().to_string()),
    };
    // Certains serveurs locaux renvoient des appels d'outils avec `finish_reason: "stop"`.
    let stop = if !calls.is_empty() {
        StopReason::ToolUse
    } else {
        stop
    };
    // OpenAI compte les tokens lus en cache DANS `prompt_tokens`.
    let prompt = as_u32(body.pointer("/usage/prompt_tokens"));
    let cached = as_u32(body.pointer("/usage/prompt_tokens_details/cached_tokens")).min(prompt);
    let usage = Usage {
        input_tokens: prompt - cached,
        output_tokens: as_u32(body.pointer("/usage/completion_tokens")),
        cache_read_tokens: cached,
        cache_write_tokens: 0,
    };
    Ok(LlmReply {
        text,
        calls,
        raw: message.clone(),
        stop,
        usage,
        credits: credit_receipt(body),
    })
}

/// Prix public en dollars par million de tokens : (entrée, sortie, lecture du cache).
/// Identifiants exacts : un modèle inconnu n'a pas d'estimation plutôt qu'une fausse. Les
/// tiers du proxy de crédits suivent le modèle qu'ils servent (`pricing.ts` du serveur).
fn price_per_million_usd(provider: ProviderKind, model: &str) -> Option<(f64, f64, f64)> {
    match provider {
        // Un modèle local ne coûte rien.
        ProviderKind::OpenAiCompatible => Some((0.0, 0.0, 0.0)),
        ProviderKind::Anthropic => match model {
            "claude-opus-5-5" | "bobine-edit" => Some((4.0, 20.0, 0.20)),
            "claude-sonnet-5-5" | "bobine-agent" => Some((2.0, 10.0, 0.10)),
            "claude-haiku-5-5" | "bobine-light" => Some((0.10, 0.50, 0.01)),
            "claude-fable-5-2" => Some((8.0, 40.0, 0.20)),
            "claude-fable-5-1" => Some((10.0, 50.0, 0.25)),
            "claude-fable-5" => Some((10.0, 50.0, 1.0)),
            _ => None,
        },
        // Les tarifs OpenAI changent souvent : pas d'estimation plutôt qu'une fausse.
        ProviderKind::OpenAi => None,
    }
}

/// 1 crédit = 1 centime de dollar de coût réel = 10 000 micro-dollars (docs/compte/credits.md).
pub const MICRO_USD_PER_CREDIT: u64 = 10_000;
/// Coefficient du serveur au lancement, en millièmes (1,00). Le vrai vient de `/v1/me/usage`.
pub const DEFAULT_FACTOR_MILLI: u32 = 1_000;

/// Coût en micro-dollars, ou `None` si le prix du modèle n'est pas connu. L'écriture dans le
/// cache coûte 1,25 fois l'entrée. Un prix « par million de tokens » est un prix en
/// micro-dollars par token.
fn cost_usd_micros(provider: ProviderKind, model: &str, usage: Usage) -> Option<u64> {
    let (input, output, cache_read) = price_per_million_usd(provider, model)?;
    let micros = f64::from(usage.input_tokens) * input
        + f64::from(usage.cache_read_tokens) * cache_read
        + f64::from(usage.cache_write_tokens) * input * 1.25
        + f64::from(usage.output_tokens) * output;
    // Arrondi au micro-dollar avant le calcul en entiers : pas d'écart de flottant à la limite
    // d'un crédit.
    Some(micros.round() as u64)
}

/// Crédits d'un coût, au même barème que le serveur : `max(1, plafond(coût × k / 10 000))`,
/// k en millièmes. Une demande coûte toujours au moins 1 crédit.
pub fn credits_for_cost(cost_usd_micros: u64, factor_milli: u32) -> u32 {
    let scaled = cost_usd_micros * u64::from(factor_milli);
    let per_credit = MICRO_USD_PER_CREDIT * 1_000;
    let credits = scaled.div_ceil(per_credit).max(1);
    u32::try_from(credits).unwrap_or(u32::MAX)
}

/// Crédits estimés pour cette consommation, ou `None` si le prix du modèle n'est pas connu.
pub fn estimate_credits(
    provider: ProviderKind,
    model: &str,
    usage: Usage,
    factor_milli: u32,
) -> Option<u32> {
    cost_usd_micros(provider, model, usage).map(|cost| credits_for_cost(cost, factor_milli))
}

/// Forme typique d'une demande, pour l'estimer avant de l'envoyer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DemandShape {
    /// Appels au modèle (tours d'outils compris).
    pub calls: u32,
    /// Sortie par appel (réflexion comprise).
    pub output_per_call: u32,
    /// Ce que chaque tour d'outils ajoute à la conversation (résultats des outils).
    pub growth_per_call: u32,
}

/// Consommation probable d'une demande. Le préfixe (outils, prompt système) est lu dans le
/// cache s'il est encore chaud (`warm`, 5 min), sinon écrit ; la conversation entière est mise
/// en cache à chaque appel (`cache_control` de la requête) : l'appel suivant relit tout et
/// n'écrit que ce que le tour précédent a ajouté.
pub fn demand_usage(
    prefix_tokens: u32,
    state_tokens: u32,
    shape: DemandShape,
    warm: bool,
) -> Usage {
    let mut usage = Usage::default();
    if warm {
        usage.cache_read_tokens += prefix_tokens;
        usage.cache_write_tokens += state_tokens;
    } else {
        usage.cache_write_tokens += prefix_tokens + state_tokens;
    }
    let step = shape.growth_per_call + shape.output_per_call;
    let mut context = prefix_tokens + state_tokens;
    for _ in 1..shape.calls {
        usage.cache_read_tokens += context;
        usage.cache_write_tokens += step;
        context += step;
    }
    usage.output_tokens = shape.calls * shape.output_per_call;
    usage
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn config(provider: ProviderKind) -> LlmConfig {
        LlmConfig {
            provider,
            model: match provider.default_model() {
                "" => "test-model".to_string(),
                model => model.to_string(),
            },
            base_url: String::new(),
            api_key: Some("sk-test".into()),
            demand_id: None,
        }
    }

    #[test]
    fn anthropic_request_has_version_key_and_fallbacks() {
        let request = build_request(
            &config(ProviderKind::Anthropic),
            "sys",
            &[],
            &[Turn::User("hi".into())],
        )
        .unwrap();
        assert_eq!(request.url, "https://api.anthropic.com/v1/messages");
        assert!(
            request
                .headers
                .contains(&("x-api-key".into(), "sk-test".into()))
        );
        assert!(
            request
                .headers
                .contains(&("anthropic-version".into(), "2026-10-21".into()))
        );
        assert_eq!(request.body["fallbacks"], "default");
        assert_eq!(request.body["cache_control"]["type"], "ephemeral");
        assert_eq!(request.body["system"][0]["text"], "sys");
        assert_eq!(request.body["system"][0]["cache_control"]["ttl"], "1h");
    }

    #[test]
    fn bob_asks_for_a_medium_effort_and_never_sends_thinking() {
        let mut c = config(ProviderKind::Anthropic);
        for (model, effort) in [
            ("bobine-agent", Some("medium")),
            ("bobine-edit", Some("medium")),
            ("bobine-light", Some("low")),
            ("claude-haiku-5-5", None),
        ] {
            c.model = model.into();
            let body = build_request(&c, "", &[], &[Turn::User("hi".into())])
                .unwrap()
                .body;
            assert_eq!(
                body.pointer("/output_config/effort")
                    .and_then(Value::as_str),
                effort,
                "{model}"
            );
            let text = body.to_string();
            assert!(!text.contains("thinking") && !text.contains("budget_tokens"));
        }
        let openai = build_request(&config(ProviderKind::OpenAi), "", &[], &[]).unwrap();
        assert!(openai.body.get("output_config").is_none());
    }

    #[test]
    fn haiku_requests_have_no_fallbacks() {
        let mut c = config(ProviderKind::Anthropic);
        c.model = "claude-haiku-5-5".into();
        let request = build_request(&c, "", &[], &[]).unwrap();
        assert!(request.body.get("fallbacks").is_none());
    }

    #[test]
    fn missing_key_is_refused_except_for_local_servers() {
        let mut c = config(ProviderKind::OpenAi);
        c.api_key = None;
        assert_eq!(build_request(&c, "", &[], &[]), Err(LlmError::MissingKey));
        c.provider = ProviderKind::OpenAiCompatible;
        let request = build_request(&c, "", &[], &[]).unwrap();
        assert_eq!(request.url, "http://localhost:11434/v1/chat/completions");
        assert!(request.headers.is_empty());
    }

    #[test]
    fn tool_results_are_grouped_for_anthropic_and_split_for_openai() {
        let results = Turn::ToolResults(vec![
            ToolResult {
                id: "a".into(),
                content: "1".into(),
                is_error: false,
                images: Vec::new(),
            },
            ToolResult {
                id: "b".into(),
                content: "bad".into(),
                is_error: true,
                images: Vec::new(),
            },
        ]);
        let a = build_request(
            &config(ProviderKind::Anthropic),
            "",
            &[],
            std::slice::from_ref(&results),
        )
        .unwrap();
        assert_eq!(a.body["messages"].as_array().unwrap().len(), 1);
        assert_eq!(a.body["messages"][0]["content"][1]["is_error"], true);
        let o = build_request(&config(ProviderKind::OpenAi), "", &[], &[results]).unwrap();
        // Message système + deux messages `tool`.
        assert_eq!(o.body["messages"].as_array().unwrap().len(), 3);
        assert_eq!(o.body["messages"][2]["content"], "ERROR: bad");
    }

    fn look_result(id: &str) -> Turn {
        Turn::ToolResults(vec![ToolResult {
            id: id.into(),
            content: "{\"images\":[{\"frame\":12}]}".into(),
            is_error: false,
            images: vec![ToolImage::png(4, 2, &[1, 2, 3])],
        }])
    }

    #[test]
    fn images_of_the_last_tool_results_are_sent_and_older_ones_are_removed() {
        let turns = [
            look_result("old"),
            Turn::Assistant { raw: json!([]) },
            look_result("new"),
        ];
        let a = build_request(&config(ProviderKind::Anthropic), "", &[], &turns).unwrap();
        let old = &a.body["messages"][0]["content"][0]["content"];
        assert!(old.as_str().unwrap().contains("removed to save tokens"));
        let new = &a.body["messages"][2]["content"][0]["content"];
        assert_eq!(new[0]["type"], "text");
        assert_eq!(new[1]["type"], "image");
        assert_eq!(new[1]["source"]["media_type"], "image/png");

        let o = build_request(&config(ProviderKind::OpenAi), "", &[], &turns).unwrap();
        let messages = o.body["messages"].as_array().unwrap();
        // Système, `tool` (ancien, sans image), assistant, `tool`, puis l'utilisateur avec l'image.
        assert_eq!(messages.len(), 5);
        let last = &messages[4]["content"];
        assert!(
            last[1]["image_url"]["url"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,")
        );
    }

    #[test]
    fn the_journal_keeps_the_image_size_not_its_data() {
        let image = "A".repeat(1000);
        let body = json!({"content": [
            {"type": "image", "data": image, "mimeType": "image/png"},
            {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{image}")}},
            {"type": "text", "text": "short"}
        ]});
        let logged = without_image_data(&body).to_string();
        assert!(!logged.contains(&image));
        assert!(logged.contains("short"));
    }

    #[test]
    fn openai_tool_calls_are_decoded_from_json_text() {
        let body = json!({
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": null,
                    "tool_calls": [{
                        "id": "call_1",
                        "type": "function",
                        "function": {"name": "get_playhead", "arguments": "{\"x\":1}"}
                    }]
                },
                "finish_reason": "tool_calls"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        });
        let reply = parse_response(ProviderKind::OpenAi, &body).unwrap();
        assert_eq!(reply.stop, StopReason::ToolUse);
        assert_eq!(reply.calls[0].input, json!({"x": 1}));
        assert_eq!(reply.usage.input_tokens, 10);
    }

    #[test]
    fn anthropic_refusal_is_reported() {
        let body = json!({"content": [], "stop_reason": "refusal", "usage": {}});
        let reply = parse_response(ProviderKind::Anthropic, &body).unwrap();
        assert_eq!(reply.stop, StopReason::Refusal);
    }

    #[test]
    fn the_demand_id_is_sent_on_every_call_to_the_credits_proxy() {
        let mut with_demand = config(ProviderKind::Anthropic);
        with_demand.demand_id = Some("6f1c3c1e-6c55-4a43-9d4e-0a8f3f5b2c11".into());
        let request = build_request(&with_demand, "sys", &[], &[Turn::User("hi".into())]).unwrap();
        assert!(request.headers.contains(&(
            "x-bobine-demand-id".to_string(),
            "6f1c3c1e-6c55-4a43-9d4e-0a8f3f5b2c11".to_string()
        )));
        let without = build_request(
            &config(ProviderKind::Anthropic),
            "sys",
            &[],
            &[Turn::User("hi".into())],
        )
        .unwrap();
        assert!(
            without
                .headers
                .iter()
                .all(|(name, _)| name != DEMAND_ID_HEADER)
        );
    }

    #[test]
    fn the_credits_charged_by_the_proxy_are_read_from_the_bobine_field() {
        let body = json!({"content": [{"type": "text", "text": "ok"}], "stop_reason": "end_turn",
            "usage": {"input_tokens": 10, "output_tokens": 5},
            "bobine": {"demand_credits": 7, "credits_remaining": 1_233}});
        let reply = parse_response(ProviderKind::Anthropic, &body).unwrap();
        assert_eq!(
            reply.credits,
            Some(CreditReceipt {
                demand_credits: 7,
                credits_remaining: 1_233
            })
        );
        // Une réponse de l'API directe, ou un champ mal formé : rien de décompté.
        let direct = json!({"content": [], "stop_reason": "end_turn", "usage": {}});
        assert_eq!(
            parse_response(ProviderKind::Anthropic, &direct)
                .unwrap()
                .credits,
            None
        );
        assert_eq!(
            credit_receipt(&json!({"bobine": {"demand_credits": "7"}})),
            None
        );
    }

    #[test]
    fn credits_follow_the_server_scale_with_a_minimum_of_one() {
        // 1 crédit = 10 000 micro-dollars, arrondi au-dessus, au moins 1.
        assert_eq!(credits_for_cost(0, 1_000), 1);
        assert_eq!(credits_for_cost(3_000, 1_000), 1);
        assert_eq!(credits_for_cost(10_000, 1_000), 1);
        assert_eq!(credits_for_cost(10_001, 1_000), 2);
        assert_eq!(credits_for_cost(45_000, 1_000), 5);
        // k = 1,20 : 45 000 × 1,2 = 54 000 → 6 crédits.
        assert_eq!(credits_for_cost(45_000, 1_200), 6);
    }

    #[test]
    fn credits_are_estimated_per_model_and_proxy_tier() {
        let usage = Usage {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            ..Usage::default()
        };
        // Opus 5.5 : 4 $ + 2 $ = 6 $ = 600 crédits ; le tier `bobine-edit` le sert.
        let opus = estimate_credits(ProviderKind::Anthropic, "claude-opus-5-5", usage, 1_000);
        assert_eq!(opus, Some(600));
        assert_eq!(
            estimate_credits(ProviderKind::Anthropic, "bobine-edit", usage, 1_000),
            opus
        );
        // Sonnet 5.5 (`bobine-agent`) : 2 $ + 1 $ ; Haiku 5.5 (`bobine-light`) : 0,10 $ + 0,05 $.
        assert_eq!(
            estimate_credits(ProviderKind::Anthropic, "bobine-agent", usage, 1_000),
            Some(300)
        );
        assert_eq!(
            estimate_credits(ProviderKind::Anthropic, "bobine-light", usage, 1_000),
            Some(15)
        );
        // Lecture du cache : 1 M de tokens à 0,20 $ pour Opus ; écriture à 1,25 fois l'entrée.
        let cached = Usage {
            cache_read_tokens: 1_000_000,
            cache_write_tokens: 1_000_000,
            ..Usage::default()
        };
        assert_eq!(
            estimate_credits(ProviderKind::Anthropic, "bobine-edit", cached, 1_000),
            Some(20 + 500)
        );
        assert_eq!(
            estimate_credits(ProviderKind::Anthropic, "claude-opus-5", usage, 1_000),
            None
        );
        assert_eq!(
            estimate_credits(ProviderKind::OpenAi, "x", usage, 1_000),
            None
        );
    }

    #[test]
    fn a_usual_sonnet_demand_is_estimated_around_five_credits_and_a_cold_one_higher() {
        // Repères de docs/compte/credits.md §1.5 : préfixe de 12 000 tokens, état de 4 000,
        // 3 appels, ~800 tokens de sortie par appel.
        let shape = DemandShape {
            calls: 3,
            output_per_call: 800,
            growth_per_call: 1_500,
        };
        let warm = demand_usage(12_000, 4_000, shape, true);
        let cold = demand_usage(12_000, 4_000, shape, false);
        assert_eq!(warm.output_tokens, 2_400);
        assert!(cold.cache_write_tokens > warm.cache_write_tokens);
        let credits =
            |usage| estimate_credits(ProviderKind::Anthropic, "bobine-agent", usage, 1_000);
        let warm_credits = credits(warm).unwrap();
        let cold_credits = credits(cold).unwrap();
        assert!((4..=7).contains(&warm_credits), "{warm_credits}");
        assert!((7..=10).contains(&cold_credits), "{cold_credits}");
    }
}
