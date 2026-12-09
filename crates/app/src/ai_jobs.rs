//! L'IA de la v1 côté app (docs/ia/derush-et-effets-v1.md, section « IPC ») : dérush et effets
//! sur la sélection en tâche de fond, leurs estimations en crédits, le rejeu d'un effet sur le
//! projet actuel, et les bibliothèques de l'utilisateur (E4).
//!
//! Comme Bob (`agent.rs`) : proxy de crédits avec la session du compte (`credits_config`), un
//! `demand_id` par tâche, `quit::Work` tant qu'elle tourne. Rien n'est appliqué ici : la
//! proposition repart vers l'UI, qui l'applique au clic (« Tranché » 8). Une tâche finie émet
//! `AiTaskFinished` (pastille discrète de l'UI), même si l'écran qui l'a lancée est fermé.

use crate::agent::{self, AppHost, FreshTokenTransport};
use crate::browser::rules::{FileKind, canonical, kind_of};
use crate::project;
use editor_ai::agent::ValidProposal;
use editor_ai::derush::{self, DerushRequest};
use editor_ai::effects::{self, EffectRequest, LibraryItem};
use editor_ai::llm::{self, CreditReceipt, HttpRequest, LlmConfig, LlmError, Transport};
use editor_core::Flicks;
use editor_core::ids::MediaId;
use editor_core::model::{MediaKind, Project};
use editor_core::time::FLICKS_PER_SECOND;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// Plafond du modèle vidéo du dérush, en crédits par heure de rush (« Tranché » 6) : 100 crédits
/// = 1 $ de coût réel. L'estimation actuelle (0,01 $ par minute) donne 60 crédits par heure ; une
/// demande estimée au-delà est refusée (`video_over_cap`) plutôt que lancée.
pub const DERUSH_VIDEO_CREDITS_PER_HOUR: u32 = 100;
/// Tier du proxy de l'option « soigné » des effets : Opus, facturé au coût réel (le double de
/// Sonnet). Le serveur l'accepte pour toutes les offres (`routes/llm.ts`, `TIER_MODELS`).
const PREMIUM_MODEL: &str = "bobine-edit";
/// Tier par défaut des effets et du tri du dérush : Sonnet.
const DEFAULT_MODEL: &str = "bobine-agent";
/// Effets proposés gardés pour `rebase_effect` (les plus récents).
const KEPT_EFFECTS: usize = 8;
/// Dossiers de bibliothèque déclarés, au plus.
pub const MAX_LIBRARY_FOLDERS: usize = 20;
/// Éléments de bibliothèque donnés au modèle, au plus (le même plafond que le contexte des effets).
pub const MAX_LIBRARY_ITEMS: usize = effects::context::MAX_LIBRARY;
/// Fichiers lus au plus par dossier de bibliothèque (profondeur et liens : `folder_import`).
const MAX_LIBRARY_SCAN: usize = 200;

// --- Erreurs, événements ----------------------------------------------------------------------

/// Catégorie d'échec d'une tâche de l'IA, traduite par l'UI (`aiTasks.errors.<code>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AiTaskErrorCode {
    /// Build avec comptes, sans session : se connecter.
    SignInRequired,
    /// Build sans services de compte : pas d'IA.
    Unavailable,
    /// Une tâche du même genre tourne déjà.
    Busy,
    Cancelled,
    /// 402 du proxy : plus de crédits.
    CreditsExhausted,
    /// 503 du proxy : panne de notre côté.
    ServiceDown,
    Network,
    Provider,
    /// Analyse vidéo demandée sans l'accord vidéo du compte (donné sur le site).
    VideoNotAllowed,
    /// Analyse vidéo estimée au-delà de `DERUSH_VIDEO_CREDITS_PER_HOUR`.
    VideoOverCap,
    /// Aucun média vidéo ou son à dérusher (ou média inconnu, pas encore sondé).
    NoMedia,
    /// Aucun moment trouvé dans ces médias.
    NoMoment,
    /// Aucun moment gardé dans ces médias : rien à mettre dans la sélection.
    NoKeptMoment,
    /// Aucun clip sélectionné pour l'effet.
    NoSelection,
    /// Effet inconnu ou trop ancien pour être rejoué (`rebase_effect`).
    EffectUnknown,
    /// L'effet ne tient plus sur le montage modifié (clip supprimé ou déplacé, séquence changée) :
    /// `detail` le dit dans la langue de l'interface.
    EffectOutdated,
    /// Autre échec : `detail` porte le message (celui des moteurs d'effet est déjà dans la langue
    /// de l'interface).
    Failed,
}

/// Un échec : le code pour l'UI, le détail pour l'infobulle et les journaux.
#[derive(Debug, Clone, Serialize, Type)]
pub struct AiTaskFailure {
    pub code: AiTaskErrorCode,
    pub detail: String,
}

fn fail(code: AiTaskErrorCode, detail: impl Into<String>) -> AiTaskFailure {
    AiTaskFailure {
        code,
        detail: detail.into(),
    }
}

/// Genre de tâche de fond.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AiTaskKind {
    Derush,
    Effect,
}

/// Une tâche de fond est finie (réussie, échouée ou annulée) : la pastille discrète de l'UI.
/// Rien n'est appliqué : le résultat est celui rendu par la commande.
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct AiTaskFinished {
    pub kind: AiTaskKind,
    pub ok: bool,
    /// Code d'échec quand `ok` est faux.
    pub code: Option<AiTaskErrorCode>,
    /// Id de l'effet proposé (`EffectResult.id`), pour `rebase_effect`.
    pub effect: Option<String>,
}

/// Étape du dérush en cours.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DerushStage {
    /// Lecture des mesures locales (transcript, signaux, visages).
    Measure,
    /// Le modèle vidéo regarde un média sans dossier (seulement avec `watch`).
    Watch,
    /// Découpage en moments et variantes.
    Moments,
    /// Tri par le modèle de langage.
    Sort,
}

/// Avancement du dérush, émis au fil de l'eau.
#[derive(Debug, Clone, Serialize, Type, tauri_specta::Event)]
pub struct DerushProgressEvent {
    pub stage: DerushStage,
}

// --- État des tâches --------------------------------------------------------------------------

/// Un effet proposé, gardé pour être rejoué sur le projet modifié entre-temps.
struct ProposedEffect {
    id: String,
    before: Project,
    proposal: ValidProposal,
}

/// Tâches en cours (drapeau d'annulation) et effets proposés.
#[derive(Default)]
pub struct AiJobs {
    derush: Mutex<Option<Arc<AtomicBool>>>,
    effect: Mutex<Option<Arc<AtomicBool>>>,
    effects: Mutex<VecDeque<ProposedEffect>>,
}

impl AiJobs {
    fn slot(&self, kind: AiTaskKind) -> &Mutex<Option<Arc<AtomicBool>>> {
        match kind {
            AiTaskKind::Derush => &self.derush,
            AiTaskKind::Effect => &self.effect,
        }
    }

    /// Réserve la place d'une tâche ; `None` si une tâche du même genre tourne déjà.
    fn start(&self, kind: AiTaskKind) -> Option<Arc<AtomicBool>> {
        let mut slot = self.slot(kind).lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_some() {
            return None;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *slot = Some(cancel.clone());
        Some(cancel)
    }

    fn cancel(&self, kind: AiTaskKind) {
        if let Some(flag) = self
            .slot(kind)
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            flag.store(true, Ordering::Relaxed);
        }
    }

    fn keep_effect(&self, effect: ProposedEffect) {
        let mut list = self.effects.lock().unwrap_or_else(|p| p.into_inner());
        list.push_back(effect);
        while list.len() > KEPT_EFFECTS {
            list.pop_front();
        }
    }
}

/// Libère la place de la tâche à la fin, même sur erreur ou `panic` (RAII).
struct Running {
    app: AppHandle,
    kind: AiTaskKind,
}

impl Drop for Running {
    fn drop(&mut self) {
        *self
            .app
            .state::<AiJobs>()
            .slot(self.kind)
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
    }
}

/// Transport d'une tâche : jeton de session à jour (`FreshTokenTransport`), annulation avant
/// chaque appel, dernier décompte du proxy et dernière erreur réseau gardés (les moteurs rendent
/// leurs erreurs en texte : le code vient d'ici).
struct TaskTransport {
    inner: FreshTokenTransport,
    cancel: Arc<AtomicBool>,
    receipt: Mutex<Option<CreditReceipt>>,
    error: Mutex<Option<LlmError>>,
}

impl Transport for TaskTransport {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(LlmError::Network("cancelled".into()));
        }
        let reply = self.inner.send(request);
        match &reply {
            Ok(body) => {
                if let Some(receipt) = llm::credit_receipt(body) {
                    *self.receipt.lock().unwrap_or_else(|p| p.into_inner()) = Some(receipt);
                }
            }
            Err(e) => {
                *self.error.lock().unwrap_or_else(|p| p.into_inner()) = Some(e.clone());
            }
        }
        reply
    }
}

impl TaskTransport {
    fn receipt(&self) -> Option<CreditReceipt> {
        *self.receipt.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Le code d'un échec du moteur : annulé, erreur du proxy, sinon `otherwise`.
    fn failure(&self, detail: String, otherwise: AiTaskErrorCode) -> AiTaskFailure {
        if self.cancel.load(Ordering::Relaxed) {
            return fail(AiTaskErrorCode::Cancelled, detail);
        }
        let code = match self
            .error
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_ref()
        {
            Some(LlmError::Http { status: 402, .. }) => AiTaskErrorCode::CreditsExhausted,
            Some(LlmError::Http { status: 503, .. }) => AiTaskErrorCode::ServiceDown,
            Some(LlmError::Network(_)) => AiTaskErrorCode::Network,
            Some(_) => AiTaskErrorCode::Provider,
            None => otherwise,
        };
        fail(code, detail)
    }
}

/// Session et configuration du proxy pour une tâche (un `demand_id` neuf), ou l'échec à rendre.
fn task_config(model: &str) -> Result<LlmConfig, AiTaskFailure> {
    match agent::read_session() {
        Some(session) => Ok(LlmConfig {
            model: model.to_string(),
            ..agent::credits_config(session, Some(editor_account::pkce::random_uuid()))
        }),
        None if crate::account::config().is_some() => {
            Err(fail(AiTaskErrorCode::SignInRequired, "no Bobine session"))
        }
        None => Err(fail(
            AiTaskErrorCode::Unavailable,
            "no account services in this build",
        )),
    }
}

fn finished(
    app: &AppHandle,
    kind: AiTaskKind,
    code: Option<AiTaskErrorCode>,
    effect: Option<String>,
) {
    let event = AiTaskFinished {
        kind,
        ok: code.is_none(),
        code,
        effect,
    };
    if let Err(e) = event.emit(app) {
        tracing::warn!(error = %e, "fin de tâche de l'IA non émise");
    }
}

/// Préfixe d'ids d'une tâche (unique, comme celui de Bob).
fn new_prefix() -> String {
    format!("ai-{}", editor_core::ids::new_id().to_lowercase())
}

/// Dollars de coût réel → crédits, au barème du serveur (`factor_milli` de `/v1/me/usage`).
fn credits_of(usd: f64, factor_milli: u32) -> u32 {
    let micros = (usd.max(0.0) * 1_000_000.0).round() as u64;
    llm::credits_for_cost(micros, factor_milli)
}

// --- Dérush -----------------------------------------------------------------------------------

/// Une demande de dérush.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct DerushAsk {
    /// Ids des médias, dans l'ordre voulu.
    pub media: Vec<String>,
    /// Intention facultative (« pub de 30 s »), vide sinon.
    pub intent: String,
    /// Le modèle vidéo regarde les médias sans dossier (payant, accord vidéo du compte requis).
    pub watch: bool,
    /// Langue de l'interface (raisons et bilan).
    pub language: String,
}

/// Le dérush fait. `proposal` pose les plages des médias (gardé, à voir, écarté) : l'UI
/// l'applique au clic, comme une proposition de Bob.
#[derive(Debug, Clone, Serialize, Type)]
pub struct DerushResult {
    pub proposal: ValidProposal,
    /// Bilan en une phrase, dans la langue de l'interface.
    pub summary: String,
    /// Moments trouvés (variantes comprises), puis leur répartition.
    pub moments: u32,
    pub kept: u32,
    pub maybe: u32,
    pub rejected: u32,
    /// Crédits de la tâche et solde après, d'après le proxy.
    pub credits: Option<u32>,
    pub credits_remaining: Option<u32>,
}

fn rush_hours(project: &Project, media: &[String]) -> f64 {
    media
        .iter()
        .filter_map(|id| project.asset(&MediaId(id.clone()))?.info.clone())
        .filter(|info| info.kind == MediaKind::Video)
        .map(|info| info.duration.0 as f64 / FLICKS_PER_SECOND as f64 / 3600.0)
        .sum()
}

/// Crédits du modèle vidéo estimés au-delà du plafond par heure de rush ?
fn video_over_cap(project: &Project, media: &[String], factor_milli: u32) -> bool {
    let video_usd =
        derush::estimate(project, media, true) - derush::estimate(project, media, false);
    let cap = f64::from(DERUSH_VIDEO_CREDITS_PER_HOUR) * rush_hours(project, media);
    f64::from(credits_of(video_usd, factor_milli)) > cap.ceil().max(1.0)
}

/// Crédits que coûterait ce dérush (estimation haute, sans réseau). `None` sans services de
/// compte. `watch` ajoute le modèle vidéo pour les médias qui n'ont pas encore de dossier.
#[tauri::command]
#[specta::specta]
pub fn estimate_derush(
    media: Vec<String>,
    watch: bool,
    factor_milli: u32,
    app: AppHandle,
) -> Option<u32> {
    crate::account::config()?;
    let project = project::current_project(&app);
    Some(credits_of(
        derush::estimate(&project, &media, watch),
        factor_milli,
    ))
}

/// Dérushe les médias en tâche de fond : `DerushProgressEvent` à chaque étape, `AiTaskFinished`
/// à la fin. Annulable (`cancel_derush`) avant le prochain appel au modèle de langage.
#[tauri::command]
#[specta::specta]
pub async fn run_derush(
    request: DerushAsk,
    app: AppHandle,
    jobs: State<'_, AiJobs>,
) -> Result<DerushResult, AiTaskFailure> {
    if request.watch && !crate::account::video_allowed() {
        return Err(fail(
            AiTaskErrorCode::VideoNotAllowed,
            "no video consent on this account",
        ));
    }
    let project = project::current_project(&app);
    if request.watch && video_over_cap(&project, &request.media, llm::DEFAULT_FACTOR_MILLI) {
        return Err(fail(
            AiTaskErrorCode::VideoOverCap,
            format!("over {DERUSH_VIDEO_CREDITS_PER_HOUR} credits per hour of rush"),
        ));
    }
    // Le renouvellement de la session passe par le réseau : hors du runtime async.
    let config = tauri::async_runtime::spawn_blocking(|| task_config(DEFAULT_MODEL))
        .await
        .map_err(|e| fail(AiTaskErrorCode::Failed, e.to_string()))??;
    let Some(cancel) = jobs.start(AiTaskKind::Derush) else {
        return Err(fail(AiTaskErrorCode::Busy, "a derush is running"));
    };
    let busy = app.state::<crate::quit::Work>().begin_agent();
    let worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let _running = Running {
            app: worker.clone(),
            kind: AiTaskKind::Derush,
        };
        let host = AppHost {
            app: worker.clone(),
            // Aucun sommaire payé ici (hors de l'estimation) ; le modèle vidéo, s'il est permis,
            // rejoint la demande du tri.
            outline_llm: None,
            video_demand: config.demand_id.clone(),
            task_cancel: Some(cancel.clone()),
        };
        let transport = TaskTransport {
            inner: FreshTokenTransport::new(Duration::from_secs(300), config.api_key.clone()),
            cancel: cancel.clone(),
            receipt: Mutex::new(None),
            error: Mutex::new(None),
        };
        let derush_request = DerushRequest {
            media: request.media,
            intent: request.intent,
            language: request.language,
            id_prefix: new_prefix(),
            watch: request.watch,
        };
        let progress_app = worker.clone();
        let mut progress = move |stage: &str| {
            let stage = match stage {
                "measure" => DerushStage::Measure,
                "watch" => DerushStage::Watch,
                "moments" => DerushStage::Moments,
                _ => DerushStage::Sort,
            };
            if let Err(e) = (DerushProgressEvent { stage }).emit(&progress_app) {
                tracing::warn!(error = %e, "étape du dérush non émise");
            }
        };
        let started = std::time::Instant::now();
        // Plans, pics et mouvement mesurés AVANT le découpage : `derush::run` ne les attend pas.
        progress("measure");
        for id in &derush_request.media {
            crate::ai_tasks::signals_waiting(&worker, &MediaId(id.clone()), &cancel);
        }
        let result = derush::run(&config, &derush_request, &host, &transport, &mut progress);
        let result = match result {
            // Annulé pendant le travail : le résultat est jeté.
            Ok(_) if cancel.load(Ordering::Relaxed) => {
                Err(fail(AiTaskErrorCode::Cancelled, "cancelled"))
            }
            Ok(out) => {
                let receipt = transport.receipt();
                tracing::info!(
                    ms = started.elapsed().as_millis() as u64,
                    moments = out.moments,
                    credits = receipt.map_or(0, |r| r.demand_credits),
                    "dérush"
                );
                Ok(DerushResult {
                    proposal: out.proposal,
                    summary: out.summary,
                    moments: count(out.moments),
                    kept: count(out.kept),
                    maybe: count(out.maybe),
                    rejected: count(out.rejected),
                    credits: receipt.map(|r| r.demand_credits),
                    credits_remaining: receipt.map(|r| r.credits_remaining),
                })
            }
            Err(e) => {
                tracing::warn!(error = %e, "dérush échoué");
                let otherwise = derush_error_code(&e);
                Err(transport.failure(e, otherwise))
            }
        };
        finished(
            &worker,
            AiTaskKind::Derush,
            result.as_ref().err().map(|f| f.code),
            None,
        );
        result
    })
    .await
    .map_err(|e| fail(AiTaskErrorCode::Failed, e.to_string()))?
}

fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

/// Le code d'une erreur du moteur du dérush (textes de `derush::run` et `derush::selection`).
fn derush_error_code(error: &str) -> AiTaskErrorCode {
    if error.starts_with("unknown media")
        || error.contains("is not probed yet")
        || error.starts_with("no video or audio media")
    {
        AiTaskErrorCode::NoMedia
    } else if error.starts_with("no moment found") {
        AiTaskErrorCode::NoMoment
    } else if error.starts_with("no kept moment") {
        AiTaskErrorCode::NoKeptMoment
    } else {
        AiTaskErrorCode::Failed
    }
}

/// Annule le dérush en cours (pris en compte avant le prochain appel au modèle ; le résultat
/// d'un dérush annulé est jeté).
#[tauri::command]
#[specta::specta]
pub fn cancel_derush(jobs: State<'_, AiJobs>) {
    jobs.cancel(AiTaskKind::Derush);
}

/// La séquence « Sélection » des moments gardés de ces médias, avec un marqueur de plage par
/// moment, construite sur le projet actuel (aucun modèle). `name` : nom de la séquence, traduit
/// par l'UI.
#[tauri::command]
#[specta::specta]
pub fn derush_selection(
    media: Vec<String>,
    name: String,
    app: AppHandle,
) -> Result<ValidProposal, AiTaskFailure> {
    let project = project::current_project(&app);
    derush::selection(&project, &media, &new_prefix(), name.trim())
        .map_err(|e| fail(derush_error_code(&e), e))
}

// --- Effets sur la sélection ------------------------------------------------------------------

/// Une demande d'effet sur la sélection.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct EffectAsk {
    /// Le style décrit par l'utilisateur.
    pub prompt: String,
    /// Les clips sélectionnés (ids).
    pub clips: Vec<String>,
    /// 0 = première proposition ; 1, 2… = « Autre version ».
    pub variant: u32,
    /// Option « soigné » : Opus au lieu de Sonnet, facturé au coût réel (plus cher).
    pub premium: bool,
    /// Langue de l'interface (message, textes par défaut, noms des calques).
    pub language: String,
    /// Skills cochés (ids) ; Rust ne garde que ceux installés, activés et compatibles.
    pub skills: Vec<String>,
}

/// L'effet proposé. `proposal` est faite sur le projet du moment de la demande : avant de
/// l'appliquer, `rebase_effect(id)` la rejoue sur le projet actuel.
#[derive(Debug, Clone, Serialize, Type)]
pub struct EffectResult {
    pub id: String,
    pub proposal: ValidProposal,
    /// Une phrase du modèle, dans la langue de l'interface.
    pub message: String,
    /// Id du gabarit construit (`presets/effects/<id>.json`).
    pub template: String,
    pub credits: Option<u32>,
    pub credits_remaining: Option<u32>,
}

fn effect_request(app: &AppHandle, ask: &EffectAsk, id_prefix: String) -> EffectRequest {
    EffectRequest {
        prompt: ask.prompt.clone(),
        clips: ask.clips.clone(),
        language: ask.language.clone(),
        id_prefix,
        variant: ask.variant,
        skills: crate::extensions::active_skills(app, &ask.language, &ask.skills),
    }
}

fn effect_model(premium: bool) -> &'static str {
    if premium {
        PREMIUM_MODEL
    } else {
        DEFAULT_MODEL
    }
}

/// Crédits que coûterait cet effet (un appel au modèle, estimé sans réseau). `None` sans
/// services de compte.
#[tauri::command]
#[specta::specta]
pub fn estimate_effect(request: EffectAsk, factor_milli: u32, app: AppHandle) -> Option<u32> {
    crate::account::config()?;
    let effect = effect_request(&app, &request, String::new());
    Some(credits_of(
        effects::estimate_with(&effect, effect_model(request.premium)),
        factor_milli,
    ))
}

/// Propose l'effet décrit sur les clips sélectionnés, en tâche de fond (`AiTaskFinished` à la
/// fin). Annulable (`cancel_effect`).
#[tauri::command]
#[specta::specta]
pub async fn propose_effect(
    request: EffectAsk,
    app: AppHandle,
    jobs: State<'_, AiJobs>,
) -> Result<EffectResult, AiTaskFailure> {
    if request.clips.is_empty() {
        return Err(fail(AiTaskErrorCode::NoSelection, "no clip selected"));
    }
    let model = effect_model(request.premium);
    let config = tauri::async_runtime::spawn_blocking(move || task_config(model))
        .await
        .map_err(|e| fail(AiTaskErrorCode::Failed, e.to_string()))??;
    let Some(cancel) = jobs.start(AiTaskKind::Effect) else {
        return Err(fail(AiTaskErrorCode::Busy, "an effect is being made"));
    };
    let busy = app.state::<crate::quit::Work>().begin_agent();
    let worker = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = busy;
        let _running = Running {
            app: worker.clone(),
            kind: AiTaskKind::Effect,
        };
        let host = AppHost {
            app: worker.clone(),
            outline_llm: None,
            video_demand: None,
            task_cancel: Some(cancel.clone()),
        };
        let transport = TaskTransport {
            inner: FreshTokenTransport::new(Duration::from_secs(300), config.api_key.clone()),
            cancel: cancel.clone(),
            receipt: Mutex::new(None),
            error: Mutex::new(None),
        };
        let id = new_prefix();
        let effect = effect_request(&worker, &request, id.clone());
        // Le projet sur lequel l'effet est construit : `rebase_effect` part de lui.
        let before = project::current_project(&worker);
        let result = match effects::propose(&config, &effect, &host, &transport) {
            Ok(_) if cancel.load(Ordering::Relaxed) => {
                Err(fail(AiTaskErrorCode::Cancelled, "cancelled"))
            }
            Ok(out) => {
                let receipt = transport.receipt();
                worker.state::<AiJobs>().keep_effect(ProposedEffect {
                    id: id.clone(),
                    before,
                    proposal: out.proposal.clone(),
                });
                Ok(EffectResult {
                    id: id.clone(),
                    proposal: out.proposal,
                    message: out.message,
                    template: out.template,
                    credits: receipt.map(|r| r.demand_credits),
                    credits_remaining: receipt.map(|r| r.credits_remaining),
                })
            }
            Err(e) => {
                tracing::warn!(error = %e, "effet sur la sélection échoué");
                Err(transport.failure(e, AiTaskErrorCode::Failed))
            }
        };
        finished(
            &worker,
            AiTaskKind::Effect,
            result.as_ref().err().map(|f| f.code),
            result.as_ref().ok().map(|r| r.id.clone()),
        );
        result
    })
    .await
    .map_err(|e| fail(AiTaskErrorCode::Failed, e.to_string()))?
}

/// Annule l'effet en cours de préparation.
#[tauri::command]
#[specta::specta]
pub fn cancel_effect(jobs: State<'_, AiJobs>) {
    jobs.cancel(AiTaskKind::Effect);
}

/// Rejoue l'effet proposé `id` sur le projet ACTUEL (l'utilisateur a pu monter entre-temps) et
/// rend la proposition à appliquer. `effect_outdated` si un clip visé a disparu ou bougé, ou si
/// la séquence a changé.
#[tauri::command]
#[specta::specta]
pub fn rebase_effect(
    id: String,
    app: AppHandle,
    jobs: State<'_, AiJobs>,
) -> Result<ValidProposal, AiTaskFailure> {
    let now = project::current_project(&app);
    let effects = jobs.effects.lock().unwrap_or_else(|p| p.into_inner());
    let Some(effect) = effects.iter().find(|e| e.id == id) else {
        return Err(fail(AiTaskErrorCode::EffectUnknown, id));
    };
    effects::rebase(&effect.before, &now, &effect.proposal)
        .map_err(|e| fail(AiTaskErrorCode::EffectOutdated, e))
}

// --- Bibliothèques de l'utilisateur (E4) ------------------------------------------------------

/// Un fichier d'une bibliothèque, tel que l'UI le montre.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct LibraryEntry {
    pub path: String,
    pub name: String,
    /// `video`, `audio` ou `image`.
    pub kind: String,
    pub duration_s: Option<f64>,
}

/// Dossiers de bibliothèque déclarés.
#[tauri::command]
#[specta::specta]
pub fn get_library_folders(app: AppHandle) -> Vec<String> {
    agent::load_settings(&app).library_folders
}

/// Remplace les dossiers de bibliothèque : chacun canonisé, local, dossier existant ; les autres
/// sont écartés. Rend la liste gardée.
#[tauri::command]
#[specta::specta]
pub fn set_library_folders(folders: Vec<String>, app: AppHandle) -> Result<Vec<String>, String> {
    let kept = clean_folders(&folders);
    let mut settings = agent::load_settings(&app);
    settings.library_folders = kept.clone();
    agent::write_settings(&app, &settings)?;
    Ok(kept)
}

/// Les fichiers que l'habillage de la sélection peut utiliser (ceux que reçoit le modèle).
#[tauri::command]
#[specta::specta]
pub async fn list_library(app: AppHandle) -> Vec<LibraryEntry> {
    tauri::async_runtime::spawn_blocking(move || library_items(&app))
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|item| LibraryEntry {
            path: item.path,
            name: item.name,
            kind: item.kind,
            duration_s: item.duration_s,
        })
        .collect()
}

/// Dossiers gardés : canonisés (ni partage réseau, ni lien), existants, sans doublon.
fn clean_folders(folders: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    for folder in folders {
        let Ok(path) = canonical(Path::new(folder.trim())) else {
            continue;
        };
        if !path.is_dir() {
            continue;
        }
        let text = path.to_string_lossy().into_owned();
        if !kept.contains(&text) && kept.len() < MAX_LIBRARY_FOLDERS {
            kept.push(text);
        }
    }
    kept
}

/// Genre d'un fichier de bibliothèque, ou `None` s'il n'en est pas un (SVG compris : importé
/// par la bibliothèque, il passerait par FFmpeg).
fn library_kind(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "svg" || ext == "svgz" {
        return None;
    }
    match kind_of(path) {
        FileKind::Video => Some("video"),
        FileKind::Audio => Some("audio"),
        FileKind::Image => Some("image"),
        FileKind::Other => None,
    }
}

/// Durée sondée d'un fichier, gardée en mémoire tant qu'il ne change pas (taille, date).
fn duration_of(path: &Path, meta: &std::fs::Metadata) -> Option<f64> {
    type Key = (PathBuf, u64, Option<SystemTime>);
    static CACHE: OnceLock<Mutex<HashMap<Key, Option<f64>>>> = OnceLock::new();
    let key: Key = (path.to_path_buf(), meta.len(), meta.modified().ok());
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(known) = cache.lock().unwrap_or_else(|p| p.into_inner()).get(&key) {
        return *known;
    }
    // `probe` ouvre le fichier par `input::open_input` (fichier local régulier seulement).
    let seconds = editor_media::probe(path)
        .ok()
        .map(|info| info.duration)
        .filter(|d| *d > Flicks::ZERO)
        .map(|d| d.0 as f64 / FLICKS_PER_SECOND as f64);
    cache
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(key, seconds);
    seconds
}

/// Les fichiers des dossiers déclarés, offerts à l'habillage de la sélection : fichiers
/// RÉGULIERS seulement, chacun canonisé et vérifié DANS un dossier déclaré (aucun lien qui
/// en sort), vidéo, son ou image connus, `MAX_LIBRARY_ITEMS` au plus. Vidéo et son sans durée
/// lisible sont écartés. Le modèle ne cite qu'un numéro de cette liste, jamais un chemin.
pub fn library_items(app: &AppHandle) -> Vec<LibraryItem> {
    let roots: Vec<PathBuf> = agent::load_settings(app)
        .library_folders
        .iter()
        .filter_map(|f| canonical(Path::new(f)).ok())
        .filter(|p| p.is_dir())
        .collect();
    let mut items = Vec::new();
    for root in &roots {
        // Profondeur, fichiers cachés, paquets et liens : les règles de l'import d'un dossier.
        let scan = crate::folder_import::expand(&[root.to_string_lossy().into_owned()]);
        for file in scan.files.iter().take(MAX_LIBRARY_SCAN) {
            if items.len() >= MAX_LIBRARY_ITEMS {
                return items;
            }
            if let Some(item) = library_item(Path::new(file), &roots) {
                items.push(item);
            }
        }
    }
    items
}

fn library_item(file: &Path, roots: &[PathBuf]) -> Option<LibraryItem> {
    let path = canonical(file).ok()?;
    if !roots.iter().any(|root| path.starts_with(root)) {
        return None;
    }
    // `metadata` après canonisation : la cible réelle, qui doit être un fichier ordinaire.
    let meta = std::fs::metadata(&path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let kind = library_kind(&path)?;
    let duration_s = match kind {
        "image" => None,
        _ => Some(duration_of(&path, &meta)?),
    };
    Some(LibraryItem {
        name: path.file_name()?.to_string_lossy().into_owned(),
        path: path.to_string_lossy().into_owned(),
        kind: kind.to_string(),
        duration_s,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("bobine-lib-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn library_folders_are_kept_canonical_existing_and_once() {
        let dir = temp("folders");
        let text = dir.to_string_lossy().into_owned();
        let kept = clean_folders(&[
            text.clone(),
            format!("{text}/"),
            dir.join("missing").to_string_lossy().into_owned(),
            dir.join("file.txt").to_string_lossy().into_owned(),
        ]);
        assert_eq!(kept.len(), 1);
        assert_eq!(
            PathBuf::from(&kept[0]),
            canonical(&dir).unwrap(),
            "canonical path"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_regular_media_files_inside_a_declared_folder_enter_the_library() {
        let dir = temp("items");
        let outside = temp("outside");
        fs::write(dir.join("logo.png"), b"not really a png").unwrap();
        fs::write(dir.join("notes.txt"), b"text").unwrap();
        fs::write(dir.join("shape.svg"), b"<svg/>").unwrap();
        fs::write(outside.join("far.png"), b"x").unwrap();
        let roots = vec![canonical(&dir).unwrap()];
        let png = library_item(&dir.join("logo.png"), &roots).unwrap();
        assert_eq!((png.kind.as_str(), png.duration_s), ("image", None));
        assert_eq!(png.name, "logo.png");
        assert!(library_item(&dir.join("notes.txt"), &roots).is_none());
        assert!(
            library_item(&dir.join("shape.svg"), &roots).is_none(),
            "SVG"
        );
        assert!(
            library_item(&outside.join("far.png"), &roots).is_none(),
            "outside every declared folder"
        );
        // Une vidéo illisible (pas de durée) n'est pas proposée au modèle.
        fs::write(dir.join("broken.mp4"), b"garbage").unwrap();
        assert!(library_item(&dir.join("broken.mp4"), &roots).is_none());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.join("far.png"), dir.join("link.png")).unwrap();
            assert!(
                library_item(&dir.join("link.png"), &roots).is_none(),
                "a link that leaves the folder"
            );
        }
        fs::remove_dir_all(dir).unwrap();
        fs::remove_dir_all(outside).unwrap();
    }

    #[test]
    fn a_derush_engine_error_gets_a_code_the_interface_translates() {
        assert_eq!(
            derush_error_code("unknown media `x`"),
            AiTaskErrorCode::NoMedia
        );
        assert_eq!(
            derush_error_code("no video or audio media to log"),
            AiTaskErrorCode::NoMedia
        );
        assert_eq!(
            derush_error_code("no moment found in these media"),
            AiTaskErrorCode::NoMoment
        );
        assert_eq!(
            derush_error_code("no kept moment in these media"),
            AiTaskErrorCode::NoKeptMoment
        );
        assert_eq!(derush_error_code("boom"), AiTaskErrorCode::Failed);
    }

    #[test]
    fn a_proxy_402_during_a_task_means_credits_exhausted() {
        let transport = TaskTransport {
            inner: FreshTokenTransport::new(Duration::from_secs(1), None),
            cancel: Arc::new(AtomicBool::new(false)),
            receipt: Mutex::new(None),
            error: Mutex::new(Some(LlmError::Http {
                status: 402,
                message: "credits_exhausted".into(),
            })),
        };
        let failure = transport.failure("x".into(), AiTaskErrorCode::Failed);
        assert_eq!(failure.code, AiTaskErrorCode::CreditsExhausted);
        transport.cancel.store(true, Ordering::Relaxed);
        assert_eq!(
            transport.failure("x".into(), AiTaskErrorCode::Failed).code,
            AiTaskErrorCode::Cancelled
        );
    }

    #[test]
    fn a_cancelled_task_sends_nothing_more_to_the_model() {
        let transport = TaskTransport {
            inner: FreshTokenTransport::new(Duration::from_secs(1), None),
            cancel: Arc::new(AtomicBool::new(true)),
            receipt: Mutex::new(None),
            error: Mutex::new(None),
        };
        let request = HttpRequest {
            url: "http://127.0.0.1:9/never".into(),
            headers: Vec::new(),
            body: Value::Null,
        };
        assert!(transport.send(&request).is_err());
        assert!(
            transport.error.lock().unwrap().is_none(),
            "nothing was sent"
        );
    }

    #[test]
    fn premium_effects_use_the_opus_tier_and_cost_more() {
        assert_eq!(effect_model(true), "bobine-edit");
        assert_eq!(effect_model(false), "bobine-agent");
        let request = EffectRequest {
            prompt: "zoom impact".into(),
            clips: vec!["c1".into()],
            ..EffectRequest::default()
        };
        let sonnet = credits_of(
            effects::estimate_with(&request, effect_model(false)),
            llm::DEFAULT_FACTOR_MILLI,
        );
        let opus = credits_of(
            effects::estimate_with(&request, effect_model(true)),
            llm::DEFAULT_FACTOR_MILLI,
        );
        assert!(opus > sonnet, "{opus} vs {sonnet}");
    }
}
