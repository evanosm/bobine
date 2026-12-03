//! Agent intégré (M6, V2) côté app : réglages, contexte de l'interface, demande à l'agent en
//! tâche de fond (étapes émises au fil de l'eau), conversations par projet, fenêtre détachée.
//!
//! Plus de BYOK (décision de l'utilisateur, 2026-11-20) : ni choix du fournisseur ni clé API,
//! même en développement. L'agent intégré passe TOUJOURS par les crédits Bobine (session du
//! compte, proxy de l'API) ; le MCP, réservé à certains comptes, reste l'accès « avec sa propre IA ».
//!
//! La transaction proposée par l'agent repart vers l'UI, qui l'affiche en prévisualisation :
//! elle n'est JAMAIS appliquée ici (« l'IA propose, l'utilisateur dispose »).

use crate::{ai_tasks, project};
use editor_ai::agent::{
    self, AgentError, AgentHost, AgentOutcome, AgentProgress, AgentRequest, ChatTurn, UiContext,
};
use editor_ai::context::ContextRef;
use editor_ai::llm::{HttpTransport, LlmConfig, LlmError, ProviderKind};
use editor_ai::silences::{SilenceParams, SilencePlan};
use editor_ai::transcript::Transcript;
use editor_core::Flicks;
use editor_core::Transaction;
use editor_core::ids::{ClipId, MediaId};
use editor_core::model::Project;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Réglages de l'IA (fichier `ai_settings.json` du dossier de config, jamais dans le projet).
/// Les anciens champs du BYOK (`provider`, `model`, `base_url`) y sont ignorés à la lecture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(default)]
pub struct AiSettings {
    /// Nombre maximal de clips décrits dans le contexte envoyé (taille du contexte bornée).
    pub max_context_clips: u32,
    /// Journal local des requêtes et réponses (activé pendant le POC, pour le debug).
    pub journal: bool,
    /// Serveur MCP local (désactivé par défaut : aucun port ouvert).
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    /// Appliquer les propositions de l'agent sans attendre « Appliquer » (V2). Désactivé par
    /// défaut : « demander avant chaque transaction ». Ne concerne pas le MCP.
    pub auto_apply: bool,
    /// Envoyer la dictée dès la fin de la transcription (sinon : texte éditable avant envoi).
    pub voice_auto_send: bool,
    /// Détecter la langue de la dictée (sinon : langue de l'interface).
    pub voice_detect_language: bool,
    /// Skills choisis dans la conversation de Bob (ids), gardés d'un lancement à l'autre. Aucun
    /// par défaut : Bob monte à sa façon tant que l'utilisateur n'a pas choisi de style.
    pub skills: Vec<String>,
    /// Bibliothèques de l'utilisateur (E4, 2026-12-03) : dossiers d'effets et de sons où l'habillage
    /// de la sélection peut puiser (chemins canonisés, `ai_jobs::set_library_folders`).
    pub library_folders: Vec<String>,
}

impl Default for AiSettings {
    fn default() -> Self {
        AiSettings {
            max_context_clips: 200,
            journal: true,
            mcp_enabled: false,
            mcp_port: 47615,
            auto_apply: false,
            voice_auto_send: false,
            voice_detect_language: false,
            skills: Vec::new(),
            library_folders: Vec::new(),
        }
    }
}

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::config_dir(app)?.join("ai_settings.json"))
}

pub fn load_settings(app: &AppHandle) -> AiSettings {
    settings_path(app)
        .ok()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

#[tauri::command]
#[specta::specta]
pub fn get_ai_settings(app: AppHandle) -> AiSettings {
    load_settings(&app)
}

/// Écrit les réglages de l'IA (sans toucher au serveur MCP).
pub fn write_settings(app: &AppHandle, settings: &AiSettings) -> Result<(), String> {
    let path = settings_path(app)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())
}

#[tauri::command]
#[specta::specta]
pub async fn save_ai_settings(settings: AiSettings, app: AppHandle) -> Result<AiSettings, String> {
    write_settings(&app, &settings)?;
    // Le serveur MCP suit le réglage : démarré, arrêté ou redémarré sur le nouveau port.
    // Hors du thread principal : l'arrêt attend la fin de la requête MCP en cours.
    let applied = settings.clone();
    tauri::async_runtime::spawn_blocking(move || {
        crate::mcp_server::apply_settings(&app, &applied);
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(settings)
}

// --- Contexte de l'interface et hôte de l'agent ------------------------------------------

/// Sélection courante, envoyée par l'UI à chaque changement (la tête de lecture, elle, est
/// lue dans le lecteur).
#[derive(Default)]
pub struct UiContextState(pub Mutex<UiContext>);

#[tauri::command]
#[specta::specta]
pub fn set_ui_context(context: UiContext, state: State<'_, UiContextState>) {
    *state.0.lock().unwrap_or_else(|p| p.into_inner()) = context;
}

/// L'agent et le client MCP voient l'app à travers cet hôte.
pub struct AppHost {
    /// Petit modèle qui fait le sommaire d'un média la première fois (`bobine-light`, même demande
    /// que Bob) ; `None` : sommaires du cache seulement (MCP, estimation).
    pub outline_llm: Option<LlmConfig>,
    /// Demande à laquelle le modèle vidéo rattache ses crédits quand `outline_llm` n'en donne pas
    /// (dérush de l'app : vidéo permise, mais aucun sommaire payé en plus de l'estimation).
    pub video_demand: Option<String>,
    /// Tâche de fond (dérush, effets) : son annulation, et rien n'est montré comme une étape de
    /// Bob. `None` : Bob ou MCP.
    pub task_cancel: Option<Arc<AtomicBool>>,
    pub app: AppHandle,
}

impl AppHost {
    fn task_cancelled(&self) -> bool {
        self.task_cancel
            .as_ref()
            .is_some_and(|c| c.load(Ordering::Relaxed))
    }
}

impl AgentHost for AppHost {
    fn project(&self) -> Project {
        project::current_project(&self.app)
    }

    fn ui_context(&self) -> UiContext {
        let mut context = self
            .app
            .state::<UiContextState>()
            .0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let seconds = self
            .app
            .state::<crate::player::Player>()
            .stats()
            .position_seconds;
        context.playhead =
            Flicks((seconds * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64);
        context
    }

    fn note(&self, media: &str, key: &str) -> Option<String> {
        ai_tasks::note_of(&self.app, &MediaId(media.to_string()), key)
    }

    fn keep_note(&self, media: &str, key: &str, text: &str) {
        ai_tasks::keep_note(&self.app, &MediaId(media.to_string()), key, text)
    }

    fn outline(&self, media: &str) -> Option<editor_ai::outline::Outline> {
        ai_tasks::outline_of(
            &self.app,
            &MediaId(media.to_string()),
            self.outline_llm.as_ref(),
        )
    }

    fn loudness(&self, media: &str) -> Option<std::sync::Arc<editor_ai::voice::Loudness>> {
        ai_tasks::loudness_of(&self.app, &MediaId(media.to_string()))
    }

    fn signals(&self, media: &str) -> Option<editor_ai::signals::Signals> {
        ai_tasks::signals_now(&self.app, &MediaId(media.to_string()))
    }

    fn signals_eta(&self, media: &str) -> Option<u32> {
        ai_tasks::signals_eta(&self.app, &MediaId(media.to_string()))
    }

    fn faces(
        &self,
        media: &str,
        range: (Flicks, Flicks),
    ) -> Result<editor_ai::faces::Faces, String> {
        if self.task_cancelled() {
            return Err("cancelled".into());
        }
        let mut report = |fraction: f32| {
            if self.task_cancel.is_some() {
                return;
            }
            // L'étape en cours de Bob montre l'avancement (« cherche les visages… 40 % »).
            let progress = AgentProgress::StepProgress { fraction };
            if let Err(e) = (AgentProgressEvent { progress }).emit(&self.app) {
                tracing::warn!(error = %e, "avancement de l'étape non émis");
            }
        };
        ai_tasks::faces_of(
            &self.app,
            &MediaId(media.to_string()),
            range,
            true,
            &mut report,
        )
    }

    fn track_region(
        &self,
        media: &str,
        request: &editor_ai::track::Request,
    ) -> Result<editor_ai::track::Track, String> {
        ai_tasks::track_region(&self.app, &MediaId(media.to_string()), request)
    }

    fn decompose_svg(
        &self,
        project: &Project,
        clip: &ClipId,
    ) -> Result<Vec<editor_core::Command>, String> {
        crate::svg_import::decompose_reading_file(project, clip, String::new())
            .map(|t| t.commands)
            .map_err(|e| crate::svg_import::decompose_error_text(&e))
    }

    fn replace_transcript(
        &self,
        media: &str,
        transcript: &editor_ai::transcript::Transcript,
    ) -> Result<(), String> {
        ai_tasks::replace_transcript(&self.app, &MediaId(media.to_string()), transcript)
    }

    fn transcript(&self, media: &str) -> Option<Transcript> {
        ai_tasks::transcript_of(&self.app, &MediaId(media.to_string()))
    }

    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        ai_tasks::compute_silence_plan(&self.app, clips, params)
    }

    fn default_silence_params(&self) -> SilenceParams {
        SilenceParams::defaults(&self.ui_context().language)
    }

    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<editor_ai::llm::ToolImage>, String> {
        crate::look::render_sequence(project, times, size)
    }

    fn render_media(
        &self,
        media: &editor_core::model::MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<editor_ai::llm::ToolImage>, String> {
        crate::look::render_media(media, times, size)
    }

    fn sound_file(
        &self,
        sound: &editor_sounds::Sound,
    ) -> Result<editor_ai::sfx::SoundFile, String> {
        let dir = crate::paths::sounds_dir(&self.app)?;
        let path = sound.extract(&dir).map_err(|e| e.to_string())?;
        let fingerprint = editor_media::fingerprint(&path).map_err(|e| e.to_string())?;
        Ok((path.to_string_lossy().into_owned(), fingerprint))
    }

    fn find_media(
        &self,
        request: &editor_ai::found::FindRequest,
    ) -> Result<Vec<editor_ai::found::FoundMedia>, String> {
        crate::found_media::search(request)
    }

    fn found_previews(
        &self,
        items: &[editor_ai::found::FoundMedia],
    ) -> Vec<Option<editor_ai::llm::ToolImage>> {
        crate::found_media::previews(&self.app, items)
    }

    fn fetch_found(
        &self,
        item: &editor_ai::found::FoundMedia,
    ) -> Result<editor_ai::found::FetchedMedia, String> {
        crate::found_media::fetch(&self.app, item)
    }

    fn found_credit(&self, fingerprint: &str) -> Option<editor_ai::found::FoundMedia> {
        crate::found_media::credit(&self.app, fingerprint)
    }

    fn skills(&self) -> Vec<editor_ai::mcp::McpSkill> {
        crate::extensions::mcp_skills(&self.app)
    }
    fn brand_kit(&self) -> Option<editor_core::brand::BrandKit> {
        crate::brand_kits::active_kit(&self.app)
    }

    fn ask_video(
        &self,
        ask: &editor_ai::video::VideoAsk,
    ) -> Result<editor_ai::video::VideoAnswer, String> {
        // Un appel déjà parti va au bout (requête bloquante), mais aucun ne part après l'annulation.
        if self.task_cancelled() {
            return Err("cancelled".into());
        }
        // Même demande que Bob : les crédits de Gemini rejoignent ceux de la demande.
        let demand_id = self
            .outline_llm
            .as_ref()
            .and_then(|c| c.demand_id.clone())
            .or_else(|| self.video_demand.clone());
        crate::video_model::ask(&self.app, &self.project(), ask, demand_id.as_deref())
    }

    fn library(&self) -> Vec<editor_ai::effects::LibraryItem> {
        crate::ai_jobs::library_items(&self.app)
    }
}

// --- Journal local --------------------------------------------------------------------------

/// Ajoute une ligne JSON au journal (`logs/<nom>.jsonl`), si le journal est activé.
pub fn append_journal(app: &AppHandle, file: &str, kind: &str, data: &Value) {
    let Ok(dir) = crate::paths::log_dir(app) else {
        return;
    };
    let line = json!({
        "at": std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0),
        "kind": kind,
        "data": data,
    });
    let written = fs::create_dir_all(&dir).and_then(|()| {
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(dir.join(file))?;
        writeln!(f, "{line}")
    });
    if let Err(e) = written {
        tracing::warn!(error = %e, "journal IA non écrit");
    }
}

// --- Demande à l'agent ----------------------------------------------------------------------

/// Annulation de la demande en cours, et l'heure de la dernière demande (le préfixe de Bob reste
/// 5 min dans le cache de prompt : l'estimation de la suivante en dépend).
#[derive(Default)]
pub struct AgentJob {
    cancel: Arc<AtomicBool>,
    last_ask: Mutex<Option<Instant>>,
}

/// Durée de vie du cache de prompt chez le fournisseur.
const PROMPT_CACHE_TTL: Duration = Duration::from_secs(5 * 60);

impl AgentJob {
    fn cache_is_warm(&self) -> bool {
        let last = *self.last_ask.lock().unwrap_or_else(|p| p.into_inner());
        last.is_some_and(|at| at.elapsed() < PROMPT_CACHE_TTL)
    }

    fn mark_asked(&self) {
        *self.last_ask.lock().unwrap_or_else(|p| p.into_inner()) = Some(Instant::now());
    }
}

/// Catégorie d'échec, traduite par l'UI (`agent.errors.<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AgentErrorCode {
    MissingKey,
    MissingModel,
    Network,
    Provider,
    Refused,
    InvalidProposals,
    Unfinished,
    Cancelled,
    /// Release sans fournisseur direct : l'agent intégré arrive avec l'offre Pro (V8).
    Unavailable,
    /// Le proxy Bobine a répondu 402 (`credits_exhausted`) : plus de crédits, ni du mois ni des
    /// packs. Seul Bob s'arrête ; l'UI propose d'acheter des crédits.
    CreditsExhausted,
    /// Release avec comptes, sans session : l'UI propose de se connecter.
    SignInRequired,
    /// Le proxy Bobine a répondu 503 : panne de notre côté (solde ou clé du fournisseur), déjà signalée.
    ServiceDown,
}

/// Un échec de l'agent : le code pour l'UI, le détail technique pour le tooltip et les logs.
#[derive(Debug, Clone, Serialize, Type)]
pub struct AgentFailure {
    pub code: AgentErrorCode,
    pub detail: String,
}

fn failure(error: &AgentError) -> AgentFailure {
    let code = match error {
        AgentError::Llm(LlmError::MissingKey) => AgentErrorCode::MissingKey,
        AgentError::Llm(LlmError::MissingModel) => AgentErrorCode::MissingModel,
        AgentError::Llm(LlmError::Network(_)) => AgentErrorCode::Network,
        AgentError::Llm(LlmError::Http { status: 402, .. }) => AgentErrorCode::CreditsExhausted,
        AgentError::Llm(LlmError::Http { status: 503, .. }) => AgentErrorCode::ServiceDown,
        AgentError::Llm(_) => AgentErrorCode::Provider,
        AgentError::Refused => AgentErrorCode::Refused,
        AgentError::InvalidProposals { .. } => AgentErrorCode::InvalidProposals,
        AgentError::Unfinished => AgentErrorCode::Unfinished,
        AgentError::Cancelled => AgentErrorCode::Cancelled,
    };
    AgentFailure {
        code,
        detail: error.to_string(),
    }
}

/// Une demande de l'UI : le texte, les puces de contexte, la conversation et la proposition
/// encore en prévisualisation (une relance la modifie).
#[derive(Debug, Clone, Deserialize, Type)]
pub struct AgentAsk {
    pub prompt: String,
    pub language: String,
    pub references: Vec<ContextRef>,
    pub history: Vec<ChatTurn>,
    pub pending: Option<Transaction>,
    /// Skills choisis dans la conversation (ids) ; Rust ne garde que ceux installés, activés et
    /// compatibles, 5 au plus.
    pub skills: Vec<String>,
}

/// Étape de l'agent, émise au fil de l'eau (texte, requête en lecture seule, nouvel essai).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct AgentProgressEvent {
    pub progress: AgentProgress,
}

/// Modèle demandé au proxy : c'est le serveur qui choisit le vrai modèle et décompte.
const CREDITS_MODEL: &str = "bobine-agent";
/// Palier du proxy qui fait les sommaires de médias (Sonnet : leurs bornes guident toutes les
/// réponses de Bob ; une fois par média, ≈ 10 crédits pour 45 min, plan sobriété de la perception).
const OUTLINE_MODEL: &str = "bobine-agent";

/// Une session Bobine : l'API et un jeton d'accès à jour.
pub(crate) struct Session {
    api_url: String,
    token: String,
}

/// Transport du proxy de crédits qui reprend le jeton de session À CHAQUE appel (renouvelé s'il
/// arrive à expiration) : une longue demande de Bob, avec les dossiers vidéo, dépassait la vie du
/// jeton lu au début et finissait en « HTTP 401: missing or invalid token » (2026-12-02).
pub(crate) struct FreshTokenTransport {
    inner: HttpTransport,
    /// Le jeton écrit dans la configuration de la demande, remplacé par le jeton du moment.
    stale: String,
}

impl FreshTokenTransport {
    pub(crate) fn new(timeout: Duration, stale: Option<String>) -> FreshTokenTransport {
        FreshTokenTransport {
            inner: HttpTransport::new(timeout),
            stale: stale.unwrap_or_default(),
        }
    }
}

impl editor_ai::llm::Transport for FreshTokenTransport {
    fn send(
        &self,
        request: &editor_ai::llm::HttpRequest,
    ) -> Result<Value, editor_ai::llm::LlmError> {
        let fresh = (!self.stale.is_empty())
            .then(read_session)
            .flatten()
            .filter(|s| s.token != self.stale);
        let Some(fresh) = fresh else {
            return self.inner.send(request);
        };
        let mut request = request.clone();
        for (_, value) in &mut request.headers {
            if value.contains(&self.stale) {
                *value = value.replace(&self.stale, &fresh.token);
            }
        }
        self.inner.send(&request)
    }
}

/// Peut renouveler la session sur le réseau : à appeler hors du runtime async.
pub(crate) fn read_session() -> Option<Session> {
    // `?` sur une Option : renvoie None dès qu'une des deux valeurs manque.
    let api_url = crate::account::config()?.api_url;
    let token = crate::account::fresh_session()?.access_token;
    Some(Session { api_url, token })
}

/// Le proxy de crédits (V8, knowledge/13 §8) parle l'API Messages : le jeton de session remplace
/// la clé du fournisseur. C'est le seul chemin vers un modèle. `demand_id` relie les appels d'une
/// même demande (le serveur arrondit les crédits une fois par demande).
pub(crate) fn credits_config(session: Session, demand_id: Option<String>) -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::Anthropic,
        model: CREDITS_MODEL.to_string(),
        base_url: format!("{}/v1/llm", session.api_url.trim_end_matches('/')),
        api_key: Some(session.token),
        demand_id,
    }
}

/// La demande telle que Bob la reçoit : skills installés et cochés, nouveau préfixe d'ids.
fn agent_request(app: &AppHandle, ask: AgentAsk, settings: &AiSettings) -> AgentRequest {
    let skills = crate::extensions::active_skills(app, &ask.language, &ask.skills);
    AgentRequest {
        prompt: ask.prompt,
        language: ask.language,
        max_context_clips: settings.max_context_clips as usize,
        id_prefix: format!("ai-{}", editor_core::ids::new_id().to_lowercase()),
        references: ask.references,
        history: ask.history,
        pending: ask.pending,
        skills,
        // `watch` attend son passage par le proxy de crédits et l'accord de l'utilisateur.
        watch: false,
        self_review: true,
    }
}

/// Une demande en langage naturel. Renvoie la proposition (à prévisualiser) ou la réponse
/// du modèle (une réponse à une question, ou une question s'il manque une information).
#[tauri::command]
#[specta::specta]
pub async fn ask_agent(
    request: AgentAsk,
    app: AppHandle,
    job: State<'_, AgentJob>,
) -> Result<AgentOutcome, AgentFailure> {
    let settings = load_settings(&app);
    // Le renouvellement de la session passe par le réseau : hors du runtime async.
    let session = tauri::async_runtime::spawn_blocking(read_session)
        .await
        .ok()
        .flatten();
    let config = match session {
        // Un identifiant par message de l'utilisateur, le même pour tous les appels de Bob.
        Some(session) => credits_config(session, Some(editor_account::pkce::random_uuid())),
        // Un build avec comptes demande de se connecter (15 crédits offerts par mois) ; sans
        // services de compte, l'agent n'existe pas.
        None if crate::account::config().is_some() => {
            return Err(AgentFailure {
                code: AgentErrorCode::SignInRequired,
                detail: "no Bobine session".into(),
            });
        }
        None => {
            return Err(AgentFailure {
                code: AgentErrorCode::Unavailable,
                detail: "no account services in this build".into(),
            });
        }
    };
    let cancel = job.cancel.clone();
    cancel.store(false, Ordering::Relaxed);
    job.mark_asked();
    let busy = app.state::<crate::quit::Work>().begin_agent();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let request = agent_request(&app, request, &settings);
        let host = AppHost {
            app: app.clone(),
            // Sommaire fait une fois par média, décompté dans la même demande (même `demand_id`).
            outline_llm: Some(LlmConfig {
                model: OUTLINE_MODEL.to_string(),
                ..config.clone()
            }),
            video_demand: None,
            task_cancel: None,
        };
        // Un modèle de pointe peut réfléchir plusieurs dizaines de secondes par appel.
        let transport = FreshTokenTransport::new(Duration::from_secs(300), config.api_key.clone());
        let journal_on = settings.journal;
        let mut journal = |kind: &str, data: &Value| {
            if journal_on {
                append_journal(&app, "agent.jsonl", kind, data);
            }
        };
        let started = std::time::Instant::now();
        let progress_app = app.clone();
        let mut progress = move |progress: AgentProgress| {
            if let Err(e) = (AgentProgressEvent { progress }).emit(&progress_app) {
                tracing::warn!(error = %e, "étape de l'agent non émise");
            }
        };
        let outcome = agent::run(
            &config,
            &request,
            &host,
            &transport,
            &mut journal,
            &mut progress,
            &|| cancel.load(Ordering::Relaxed),
        );
        match &outcome {
            Ok(o) => tracing::info!(
                ms = started.elapsed().as_millis() as u64,
                input = o.usage.total_input(),
                output = o.usage.output_tokens,
                credits = o.credits.unwrap_or(0),
                proposal = o.proposal.is_some(),
                "demande à l'agent"
            ),
            Err(e) => tracing::warn!(error = %e, "demande à l'agent échouée"),
        }
        outcome.map_err(|e| failure(&e))
    })
    .await
    .map_err(|e| AgentFailure {
        code: AgentErrorCode::Unfinished,
        detail: e.to_string(),
    })?
}

/// Crédits que coûterait cette demande, estimés sans réseau (même barème que le serveur ;
/// `factor_milli` vient de `/v1/me/usage`). `None` sans services de compte. Une estimation
/// fausse n'engage à rien : le coût affiché après la demande est celui du serveur.
#[tauri::command]
#[specta::specta]
pub async fn estimate_agent_credits(
    request: AgentAsk,
    factor_milli: u32,
    app: AppHandle,
    job: State<'_, AgentJob>,
) -> Result<Option<u32>, String> {
    if crate::account::config().is_none() {
        return Ok(None);
    }
    let warm = job.cache_is_warm();
    let settings = load_settings(&app);
    let estimate = tauri::async_runtime::spawn_blocking(move || {
        let request = agent_request(&app, request, &settings);
        let host = AppHost {
            app: app.clone(),
            outline_llm: None,
            video_demand: None,
            task_cancel: None,
        };
        // Ni jeton ni adresse : rien ne part, seuls le modèle et le barème comptent.
        let config = credits_config(
            Session {
                api_url: String::new(),
                token: String::new(),
            },
            None,
        );
        agent::estimate_demand_credits(&config, &request, &host, warm, factor_milli)
    })
    .await
    .ok()
    .flatten();
    Ok(estimate)
}

/// Annule la demande en cours (prise en compte avant le prochain appel au modèle).
#[tauri::command]
#[specta::specta]
pub fn cancel_agent(job: State<'_, AgentJob>) {
    job.cancel.store(true, Ordering::Relaxed);
}

// --- Conversations par projet (V2) ----------------------------------------------------------

/// Empreinte FNV-1a 64 bits : un nom de fichier stable d'une version de Rust à l'autre
/// (le `DefaultHasher` de la bibliothèque standard ne garantit pas cette stabilité).
fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Fichier des conversations d'un projet (`project` : chemin du fichier, ou vide pour un projet
/// jamais enregistré). Casse et séparateurs ignorés, comme les récents.
fn conversations_path(app: &AppHandle, project: &str) -> Result<PathBuf, String> {
    let key = project.trim().to_lowercase().replace('\\', "/");
    let name = if key.is_empty() {
        "untitled".to_string()
    } else {
        format!("{:016x}", fnv1a(&key))
    };
    Ok(crate::paths::data_dir(app)?
        .join("conversations")
        .join(format!("{name}.json")))
}

/// Historique des conversations d'un projet (JSON géré par l'UI), s'il existe.
#[tauri::command]
#[specta::specta]
pub fn load_conversations(project: String, app: AppHandle) -> Option<String> {
    fs::read_to_string(conversations_path(&app, &project).ok()?).ok()
}

#[tauri::command]
#[specta::specta]
pub fn save_conversations(project: String, content: String, app: AppHandle) -> Result<(), String> {
    let path = conversations_path(&app, &project)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // Écrit à côté puis renomme : un arrêt brutal ne laisse pas un fichier à moitié écrit.
    let partial = path.with_extension("json.part");
    fs::write(&partial, content).map_err(|e| e.to_string())?;
    fs::rename(&partial, &path).map_err(|e| e.to_string())
}

// --- Fenêtre détachée (V2) -------------------------------------------------------------------

/// Libellé de la fenêtre de l'agent détachée (webview seule, sans surface wgpu).
pub const AGENT_WINDOW: &str = "agent";

/// L'agent est revenu dans la fenêtre principale (fenêtre détachée fermée).
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct AgentWindowClosed;

/// Ouvre la sidebar de l'agent dans sa propre fenêtre (second écran). Ne contient que de la
/// webview : l'état (conversation, proposition) reste dans la fenêtre principale, qui le lui
/// envoie ; la fermer le rattache sans rien perdre.
#[tauri::command]
#[specta::specta]
pub fn detach_agent(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(AGENT_WINDOW) {
        return window.set_focus().map_err(|e| e.to_string());
    }
    let url = tauri::WebviewUrl::App("index.html?window=agent".into());
    tauri::WebviewWindowBuilder::new(&app, AGENT_WINDOW, url)
        .title("Bobine")
        .inner_size(400.0, 760.0)
        .min_inner_size(320.0, 420.0)
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Ferme la fenêtre détachée (l'agent revient dans la sidebar).
#[tauri::command]
#[specta::specta]
pub fn attach_agent(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(AGENT_WINDOW) {
        window.close().map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn every_sound_of_the_bank_is_read_by_ffmpeg_with_its_duration() {
        let dir = std::env::temp_dir().join(format!("bobine-bank-{}", std::process::id()));
        editor_sounds::extract_all(&dir).unwrap();
        for sound in &editor_sounds::BANK {
            let path = sound.extract(&dir).unwrap();
            let info = editor_media::probe(&path).unwrap();
            assert!(info.video.is_none(), "{}", sound.id);
            let seconds = info.duration.0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64;
            let expected = f64::from(sound.duration_ms) / 1000.0;
            assert!((seconds - expected).abs() < 0.03, "{} {seconds}", sound.id);
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_402_from_the_credits_proxy_means_credits_exhausted_not_a_provider_error() {
        let exhausted = AgentError::Llm(LlmError::Http {
            status: 402,
            message: "credits_exhausted".into(),
        });
        assert_eq!(failure(&exhausted).code, AgentErrorCode::CreditsExhausted);
        let other = AgentError::Llm(LlmError::Http {
            status: 500,
            message: "boom".into(),
        });
        assert_eq!(failure(&other).code, AgentErrorCode::Provider);
    }

    #[test]
    fn a_503_from_the_credits_proxy_says_the_service_is_down_on_our_side() {
        let down = AgentError::Llm(LlmError::Http {
            status: 503,
            message: "the AI is unavailable for now".into(),
        });
        assert_eq!(failure(&down).code, AgentErrorCode::ServiceDown);
    }

    #[test]
    fn the_agent_always_goes_through_the_credits_proxy_with_the_session_token() {
        let config = credits_config(
            Session {
                api_url: "https://api.example.test/".into(),
                token: "session-token".into(),
            },
            Some("demand-1".into()),
        );
        // Le serveur choisit le vrai modèle ; l'app ne connaît que le tier.
        assert_eq!(config.provider, ProviderKind::Anthropic);
        assert_eq!(config.model, "bobine-agent");
        assert_eq!(config.base_url, "https://api.example.test/v1/llm");
        assert_eq!(config.api_key.as_deref(), Some("session-token"));
        assert_eq!(config.demand_id.as_deref(), Some("demand-1"));
    }

    #[test]
    fn the_prompt_cache_is_warm_only_within_five_minutes_of_the_last_demand() {
        let job = AgentJob::default();
        assert!(!job.cache_is_warm());
        job.mark_asked();
        assert!(job.cache_is_warm());
        *job.last_ask.lock().unwrap() = Instant::now().checked_sub(PROMPT_CACHE_TTL);
        assert!(!job.cache_is_warm());
    }

    #[test]
    fn old_settings_with_a_provider_and_a_model_are_still_read() {
        let settings: AiSettings = serde_json::from_str(
            "{\"provider\": \"open_ai\", \"model\": \"x\", \"base_url\": \"\", \"auto_apply\": true}",
        )
        .unwrap();
        assert!(settings.auto_apply);
    }

    #[test]
    fn new_agent_settings_default_to_asking_before_each_transaction() {
        let settings: AiSettings =
            serde_json::from_str("{\"mcp_enabled\": true}").unwrap_or_default();
        assert!(!settings.auto_apply);
        assert!(!settings.voice_auto_send);
        assert!(settings.mcp_enabled);
    }

    #[test]
    fn settings_without_a_skill_choice_give_bob_no_skill() {
        let settings: AiSettings = serde_json::from_str("{\"auto_apply\": true}").unwrap();
        assert!(settings.skills.is_empty());
        let settings: AiSettings =
            serde_json::from_str("{\"skills\": [\"someone.podcast\"]}").unwrap();
        assert_eq!(settings.skills, vec!["someone.podcast".to_string()]);
    }

    #[test]
    fn conversation_files_ignore_case_and_separators() {
        let a = fnv1a(&"C:\\Films\\Demo.bobine".to_lowercase().replace('\\', "/"));
        let b = fnv1a(&"c:/films/demo.bobine".to_lowercase());
        assert_eq!(a, b);
        assert_ne!(a, fnv1a("c:/films/autre.bobine"));
    }
}
