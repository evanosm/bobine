//! Le projet ouvert et sa Command API, exposés au frontend.
//!
//! `dispatch` est l'UNIQUE porte d'entrée pour modifier le projet : l'UI, l'agent IA (M6) et
//! plus tard les plugins passent tous par là (knowledge/01, flux de données).
//!
//! Après chaque changement (transaction, annuler, refaire, résultat de probe) :
//! - le lecteur reçoit la nouvelle timeline (ce qu'on voit suit le projet) ;
//! - l'UI reçoit l'événement `ProjectChanged` ;
//! - les tâches de fond demandées (`SideEffect`) sont lancées.
//!
//! M3 : enregistrer et ouvrir un fichier projet (`editor_core::persist`). Le journal sur
//! disque et la récupération après crash restent à brancher (voir docs/milestones/M3.md).

use crate::media_tasks::MediaTasks;
use crate::player::Player;
use crate::timeline::Timeline;
use editor_core::command::SetMediaInfo;
use editor_core::editor::SnapshotId;
use editor_core::ids::ClipId;
use editor_core::ids::{MediaId, ProjectId, SequenceId, new_id};
use editor_core::model::{Project, Vec2};
use editor_core::{
    Command, CommandError, Editor, Flicks, HistoryEntry, Origin, PreviewDiff, Rational, SideEffect,
    Transaction,
};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};
use tauri_specta::Event;

/// L'éditeur, protégé par un verrou : les commandes IPC peuvent arriver de plusieurs threads.
pub struct ProjectState(pub Mutex<Editor>);

impl ProjectState {
    pub fn new_empty() -> ProjectState {
        let project = Project::new(ProjectId::new(new_id()), SequenceId::new(new_id()));
        ProjectState(Mutex::new(Editor::new(project)))
    }
}

fn lock(state: &ProjectState) -> std::sync::MutexGuard<'_, Editor> {
    state
        .0
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Moniteur source (V1, layout Dérush) : le média que montre le viewer à la place de la
/// séquence, `None` = la séquence. De l'état d'AFFICHAGE : jamais dans le projet.
#[derive(Default)]
pub struct SourceMonitor(pub Mutex<Option<MediaId>>);

/// La timeline à donner au lecteur : la séquence active, ou le média du moniteur source.
fn player_timeline(app: &AppHandle, project: &Project) -> Option<Timeline> {
    let tasks = app.state::<MediaTasks>();
    let proxies = tasks.proxies();
    let source = app
        .state::<SourceMonitor>()
        .0
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if let Some(media) = source
        && let Some(timeline) = Timeline::for_source(project, &media, &proxies)
    {
        return Some(timeline);
    }
    Timeline::from_project(project, &proxies)
}

/// Fichier du projet ouvert et état d'enregistrement.
#[derive(Default)]
pub struct ProjectFile(pub Mutex<FileState>);

#[derive(Default)]
pub struct FileState {
    /// `None` tant que le projet n'a jamais été enregistré.
    pub path: Option<PathBuf>,
    /// Snapshot courant au moment du dernier enregistrement (ou de l'ouverture).
    pub saved_snapshot: Option<SnapshotId>,
}

/// Ce que la barre du haut affiche à côté du nom du projet.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ProjectStatus {
    /// Chemin du fichier projet, `None` = jamais enregistré.
    pub file: Option<String>,
    /// Modifications non enregistrées.
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// Émis vers l'UI à chaque changement du projet, quelle qu'en soit l'origine.
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ProjectChanged {
    pub project: Project,
    pub status: ProjectStatus,
}

/// Émis à l'ouverture d'un projet d'un ancien format : ce que la migration a retiré (l'UI le dit).
#[derive(Debug, Clone, Serialize, Deserialize, Type, tauri_specta::Event)]
pub struct ProjectMigrated {
    pub removed: Vec<editor_core::persist::Removed>,
}

/// Prévient l'UI de ce qui a été retiré à l'ouverture ; rien à dire pour un projet à jour.
pub fn report_removed(app: &AppHandle, removed: Vec<editor_core::persist::Removed>) {
    if removed.is_empty() {
        return;
    }
    if let Err(e) = (ProjectMigrated { removed }).emit(app) {
        tracing::warn!(error = %e, "événement ProjectMigrated non émis");
    }
}

pub(crate) fn status(app: &AppHandle) -> ProjectStatus {
    let state = app.state::<ProjectState>();
    let editor = lock(&state);
    let files = app.state::<ProjectFile>();
    let file = files.0.lock().unwrap_or_else(|p| p.into_inner());
    ProjectStatus {
        file: file.path.as_ref().map(|p| p.display().to_string()),
        // Un projet vide jamais enregistré n'a rien à perdre.
        dirty: match file.saved_snapshot {
            Some(saved) => saved != editor.current_snapshot(),
            None => editor.can_undo(),
        },
        can_undo: editor.can_undo(),
        can_redo: editor.can_redo(),
    }
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct DispatchResult {
    /// Nouvel état du projet.
    pub project: Project,
    /// Tâches de fond que la transaction demande (probe d'un média importé…).
    pub effects: Vec<SideEffect>,
}

/// Ordre des publications : la modification de l'éditeur, la copie du projet et sa publication se font
/// d'une traite sous ce verrou. Sans lui, deux threads (l'UI et le serveur MCP) pouvaient publier leurs
/// états dans l'ordre inverse de leurs modifications, et l'UI gardait alors un projet périmé.
static PUBLISH_ORDER: Mutex<()> = Mutex::new(());

/// Applique `change` à l'éditeur puis publie le projet obtenu, sans qu'une autre publication s'intercale.
/// Le verrou de l'éditeur est relâché avant `publish` (qui le reprend pour l'état d'enregistrement).
fn change_and_publish<R, E>(
    order: &Mutex<()>,
    editor: &Mutex<Editor>,
    change: impl FnOnce(&mut Editor) -> Result<R, E>,
    publish: impl FnOnce(&Project),
) -> Result<(Project, R), E> {
    let _order = order.lock().unwrap_or_else(|p| p.into_inner());
    let (project, result) = {
        let mut editor = editor.lock().unwrap_or_else(|p| p.into_inner());
        let result = change(&mut editor)?;
        (editor.project().clone(), result)
    };
    publish(&project);
    Ok((project, result))
}

/// Applique une transaction et propage le changement (lecteur, UI, tâches de fond).
/// Utilisé par l'IPC `dispatch` et par les raccourcis côté Rust (ouverture, bench).
pub fn apply(app: &AppHandle, transaction: &Transaction) -> Result<DispatchResult, CommandError> {
    // Grouper, dégrouper (0.6-G) : les tailles des textes, mesurées ici, entrent dans la
    // transaction (le core ne lit aucune police).
    let filled = crate::graphics_layers::with_text_sizes(app, transaction);
    let transaction = filled.as_ref().unwrap_or(transaction);
    let (project, effects) = change_and_publish(
        &PUBLISH_ORDER,
        &app.state::<ProjectState>().0,
        |editor| editor.dispatch(transaction),
        |project| publish(app, project),
    )?;
    tracing::info!(label = transaction.label, origin = ?transaction.origin, "transaction appliquée");
    run_effects(app, &project, &effects);
    Ok(DispatchResult { project, effects })
}

/// État d'historique courant (l'étape créée par la dernière transaction).
pub fn current_snapshot(app: &AppHandle) -> SnapshotId {
    lock(&app.state::<ProjectState>()).current_snapshot()
}

/// L'historique d'annulation (le plus ancien d'abord, l'état courant marqué).
pub fn history(app: &AppHandle) -> Vec<HistoryEntry> {
    lock(&app.state::<ProjectState>()).history()
}

/// Le projet a changé : le lecteur et l'UI suivent, les tâches de fond des nouveaux médias
/// (proxy, waveform, loudness) sont programmées.
fn publish(app: &AppHandle, project: &Project) {
    app.state::<MediaTasks>().ensure(project);
    // LUT des effets (FX-3) : lues et inscrites avant que le lecteur ne dessine.
    crate::luts::sync(project);
    crate::recovery::request(app);
    if let Some(timeline) = player_timeline(app, project) {
        app.state::<Player>().set_timeline(timeline);
    }
    if let Err(e) = (ProjectChanged {
        project: project.clone(),
        status: status(app),
    })
    .emit(app)
    {
        tracing::warn!(error = %e, "événement ProjectChanged non émis");
    }
}

/// Renvoie au lecteur la timeline courante (un proxy vient d'être prêt, par exemple).
pub fn refresh_player(app: &AppHandle) {
    let project = lock(&app.state::<ProjectState>()).project().clone();
    if let Some(timeline) = player_timeline(app, &project) {
        app.state::<Player>().set_timeline(timeline);
    }
}

/// Bascule le viewer entre la séquence (`None`) et un média (moniteur source, V1). L'UI fait
/// ensuite le seek voulu : la tête de lecture de la séquence est gardée côté UI.
#[tauri::command]
#[specta::specta]
pub fn set_source_monitor(media: Option<MediaId>, app: AppHandle) {
    {
        let state = app.state::<SourceMonitor>();
        let mut source = state.0.lock().unwrap_or_else(|p| p.into_inner());
        *source = media;
    }
    app.state::<Player>().pause();
    refresh_player(&app);
}

/// Nombre de coupes de la séquence active qui bougeront si elle passe à `fps` (dialogue
/// « Réglages de la composition », V1).
#[tauri::command]
#[specta::specta]
pub fn count_moved_cuts(fps: Rational, state: State<'_, ProjectState>) -> u32 {
    let editor = lock(&state);
    match (editor.project().active(), Rational::new(fps.num, fps.den)) {
        (Some(seq), Some(fps)) => editor_core::sequences::moved_cuts(seq, fps),
        _ => 0,
    }
}

/// Format choisi à la création d'un projet. `None` = « Automatique » : la séquence prend la
/// taille et la cadence du premier clip vidéo (knowledge/02).
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct NewProjectSettings {
    pub width: u32,
    pub height: u32,
    pub fps: Rational,
}

/// Nouveau projet (écran d'accueil, V1) : remplace le projet courant par un projet vide,
/// avec un historique neuf, comme `open_project`. `sequence_name` est traduit par l'UI.
#[tauri::command]
#[specta::specta]
pub fn new_project(
    settings: Option<NewProjectSettings>,
    sequence_name: String,
    app: AppHandle,
) -> Result<Project, String> {
    let mut project = Project::new(ProjectId::new(new_id()), SequenceId::new(new_id()));
    if let Some(s) = &settings {
        let fps = Rational::new(s.fps.num, s.fps.den).ok_or("invalid fps")?;
        if s.width == 0 || s.height == 0 {
            return Err("invalid size".into());
        }
        project.settings.width = s.width;
        project.settings.height = s.height;
        project.settings.fps = fps;
    }
    // Construction d'un projet neuf, pas une modification : pas besoin de `dispatch`.
    if let Some(seq) = project.sequences.get_mut(0) {
        if !sequence_name.trim().is_empty() {
            seq.name = sequence_name.trim().to_owned();
        }
        if settings.is_some() {
            seq.width = project.settings.width;
            seq.height = project.settings.height;
            seq.fps = project.settings.fps;
            seq.auto_settings = false;
        }
    }
    replace_project(&app, project.clone(), None);
    tracing::info!(automatic = settings.is_none(), "nouveau projet");
    Ok(project)
}

/// Remplace le projet ouvert (nouveau ou ouvert depuis un fichier) : historique neuf, viewer
/// revenu sur la séquence.
fn replace_project(app: &AppHandle, project: Project, path: Option<PathBuf>) {
    // L'ancien projet est fermé (l'UI a déjà demandé confirmation) : sa copie de secours part.
    crate::recovery::discard_for(app, &current_project(app));
    let snapshot = {
        let state = app.state::<ProjectState>();
        let mut editor = lock(&state);
        *editor = Editor::new(project.clone());
        editor.current_snapshot()
    };
    {
        let state = app.state::<SourceMonitor>();
        let mut source = state.0.lock().unwrap_or_else(|p| p.into_inner());
        *source = None;
    }
    {
        let files = app.state::<ProjectFile>();
        let mut file = files.0.lock().unwrap_or_else(|p| p.into_inner());
        // Un projet neuf n'a pas de fichier : rien à perdre tant qu'on n'a rien fait.
        file.saved_snapshot = path.as_ref().map(|_| snapshot);
        file.path = path;
    }
    let player = app.state::<Player>();
    player.pause();
    player.seek(Flicks::ZERO);
    publish(app, &project);
}

/// Ouvre un projet rendu par une copie de secours : il garde son fichier d'origine (s'il en
/// avait un) mais reste « modifié » jusqu'au prochain enregistrement.
pub fn replace_unsaved(app: &AppHandle, project: Project, origin: Option<PathBuf>) {
    replace_project(app, project.clone(), origin);
    let files = app.state::<ProjectFile>();
    let mut file = files.0.lock().unwrap_or_else(|p| p.into_inner());
    // Sans snapshot enregistré un projet n'est « modifié » que si on peut annuler : ici l'historique est
    // neuf, donc on force. `u64::MAX` n'est jamais un vrai snapshot, l'écart avec le snapshot courant reste.
    file.saved_snapshot = Some(u64::MAX);
    drop(file);
    publish(app, &project);
}

/// « Afficher dans le dossier » (projets récents, V1) : ouvre l'explorateur de fichiers sur
/// le projet. Seulement un fichier projet existant : l'UI ne peut pas lancer autre chose.
#[tauri::command]
#[specta::specta]
pub fn reveal_in_folder(path: String) -> Result<(), String> {
    let file = PathBuf::from(&path);
    let is_project = file
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("bobine") || e.eq_ignore_ascii_case("json"));
    if !is_project || !file.is_file() {
        return Err("not_found".into());
    }
    reveal_file(&file)
}

/// « Afficher dans le Finder » d'un média du projet (menu contextuel du panneau Médias). Le
/// chemin vient du projet, jamais de l'UI : on ne peut révéler que le fichier d'un média.
#[tauri::command]
#[specta::specta]
pub fn reveal_media(media: MediaId, app: AppHandle) -> Result<(), String> {
    let project = current_project(&app);
    let asset = project
        .asset(&media)
        .ok_or_else(|| "not_found".to_string())?;
    let file = PathBuf::from(&asset.path);
    if !file.is_file() {
        return Err("not_found".into());
    }
    reveal_file(&file)
}

/// Ouvre le gestionnaire de fichiers du système sur `file` (sélectionné quand c'est possible).
fn reveal_file(file: &std::path::Path) -> Result<(), String> {
    let result = if cfg!(target_os = "windows") {
        // `/select,` : l'explorateur s'ouvre sur le dossier avec le fichier sélectionné.
        std::process::Command::new("explorer")
            .arg(format!("/select,{}", file.display()))
            .spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
            .arg("-R")
            .arg(file)
            .spawn()
    } else {
        let dir = file.parent().map(PathBuf::from).unwrap_or_default();
        std::process::Command::new("xdg-open").arg(dir).spawn()
    };
    result.map(|_| ()).map_err(|e| e.to_string())
}

/// Le projet courant (pour les commandes qui en ont besoin sans le modifier).
pub fn current_project(app: &AppHandle) -> Project {
    lock(&app.state::<ProjectState>()).project().clone()
}

/// Lance les tâches de fond. Le probe tourne dans un thread, puis son résultat revient par
/// une transaction `SetMediaInfo` (qui ne crée pas d'étape d'annulation).
fn run_effects(app: &AppHandle, project: &Project, effects: &[SideEffect]) {
    for effect in effects {
        match effect {
            SideEffect::ProbeMedia { media, path } => {
                // Déjà analysé (l'appelant a fourni l'info dans la même transaction) : rien à faire.
                if project.asset(media).is_some_and(|a| a.info.is_some()) {
                    continue;
                }
                let (app, media, path) = (app.clone(), media.clone(), path.clone());
                std::thread::spawn(move || {
                    // SVG (0.6-D) : son descriptif part avec son sondage.
                    let path = std::path::Path::new(&path);
                    let probed = if editor_media::is_svg(path) {
                        editor_media::probe_svg(path).map(|(info, vector)| (info, Some(vector)))
                    } else {
                        editor_media::probe(path).map(|info| (info, None))
                    };
                    match probed {
                        Ok((info, vector)) => {
                            let mut commands = vec![Command::SetMediaInfo(SetMediaInfo {
                                media: media.clone(),
                                info: info.to_media_info(),
                            })];
                            if let Some(vector) = vector {
                                commands.push(Command::SetMediaVector(
                                    editor_core::svg::SetMediaVector { media, vector },
                                ));
                            }
                            let tx = Transaction {
                                label: "history.analyzeMedia".into(),
                                origin: Origin::User,
                                commands,
                            };
                            if let Err(e) = apply(&app, &tx) {
                                tracing::warn!(error = %e, "résultat du probe refusé");
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, path = %path.display(), "probe impossible")
                        }
                    }
                });
            }
        }
    }
}

#[tauri::command]
#[specta::specta]
pub fn get_project(state: State<'_, ProjectState>) -> Project {
    lock(&state).project().clone()
}

/// Applique une transaction (une seule étape d'annulation). L'UI reçoit le nouveau projet par
/// `ProjectChanged` seulement : le renvoyer ici aussi le sérialisait deux fois par geste (T2).
#[tauri::command]
#[specta::specta]
pub fn dispatch(transaction: Transaction, app: AppHandle) -> Result<(), CommandError> {
    apply(&app, &transaction).map(|_| ())
}

/// Montre dans le viewer le résultat d'une transaction SANS l'appliquer (glisser une poignée
/// du viewer, V3) : l'image suit le geste, une seule transaction sera envoyée au relâchement.
/// `None` : le viewer revient au projet courant. Rien n'entre dans l'historique.
#[tauri::command]
#[specta::specta]
pub fn show_in_viewer(
    transaction: Option<Transaction>,
    app: AppHandle,
) -> Result<(), CommandError> {
    let current = current_project(&app);
    let shown = match transaction {
        Some(tx) => editor_core::apply_transaction(&current, &tx)?.project,
        None => current,
    };
    if let Some(timeline) = player_timeline(&app, &shown) {
        app.state::<Player>().set_timeline(timeline);
    }
    Ok(())
}

/// Dry-run : ce que la transaction changerait, sans l'appliquer.
#[tauri::command]
#[specta::specta]
pub fn preview(
    transaction: Transaction,
    state: State<'_, ProjectState>,
) -> Result<PreviewDiff, CommandError> {
    lock(&state).preview(&transaction)
}

#[tauri::command]
#[specta::specta]
pub fn undo(app: AppHandle) -> Result<(), CommandError> {
    change_and_publish(
        &PUBLISH_ORDER,
        &app.state::<ProjectState>().0,
        |editor| editor.undo(),
        |project| publish(&app, project),
    )
    .map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub fn redo(app: AppHandle) -> Result<(), CommandError> {
    change_and_publish(
        &PUBLISH_ORDER,
        &app.state::<ProjectState>().0,
        |editor| editor.redo(),
        |project| publish(&app, project),
    )
    .map(|_| ())
}

#[tauri::command]
#[specta::specta]
pub fn get_history(state: State<'_, ProjectState>) -> Vec<HistoryEntry> {
    lock(&state).history()
}

/// État d'enregistrement et d'annulation (barre du haut, menus).
#[tauri::command]
#[specta::specta]
pub fn get_project_status(app: AppHandle) -> ProjectStatus {
    status(&app)
}

/// Clic sur une entrée du panneau Historique : revient à cet état.
#[tauri::command]
#[specta::specta]
pub fn go_to_history(snapshot: SnapshotId, app: AppHandle) -> Result<(), CommandError> {
    change_and_publish(
        &PUBLISH_ORDER,
        &app.state::<ProjectState>().0,
        |editor| editor.go_to(snapshot),
        |project| publish(&app, project),
    )
    .map(|_| ())
}

/// Valeurs des propriétés d'un clip à l'instant `time` (temps de la séquence), keyframes
/// interpolés : ce que l'Inspector affiche à la tête de lecture. Le calcul reste dans `core`,
/// l'UI ne réimplémente pas l'interpolation.
#[derive(Debug, Clone, Serialize, Type)]
pub struct ClipValues {
    pub volume_db: f32,
    pub opacity: f32,
    pub position: Vec2,
    pub scale: f32,
    /// Width and height factors (V7), multiplied with `scale`.
    pub scale_xy: Vec2,
    pub rotation: f32,
    pub anchor: Vec2,
    /// Clips texte (V3) : révélation, de 0 à 1 (1 pour les autres clips).
    pub text_reveal: f32,
    /// Animateurs de texte (0.3) : chaque paramètre par id d'animateur (`position.x`, `position.y`
    /// pour le décalage).
    pub text_animators: std::collections::BTreeMap<String, std::collections::BTreeMap<String, f32>>,
    /// Texte sur un tracé (0.3) : décalage le long du tracé (0 sans tracé).
    pub text_path_offset: f32,
    /// Effets de la pile (0.5) : chaque paramètre par id d'effet (défaut compris).
    pub effects: std::collections::BTreeMap<String, std::collections::BTreeMap<String, f32>>,
}

#[tauri::command]
#[specta::specta]
pub fn get_clip_values(
    clip: ClipId,
    time: Flicks,
    state: State<'_, ProjectState>,
) -> Option<ClipValues> {
    let editor = lock(&state);
    let found = editor
        .project()
        .active()?
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .find(|c| c.id == clip)?
        .clone();
    // Temps relatif au clip, borné au clip (tête de lecture hors du clip = bord le plus proche).
    let local = (time - found.timeline_start).clamp(Flicks::ZERO, found.duration);
    let p = &found.props;
    Some(ClipValues {
        volume_db: p.volume_db.value_at(local),
        opacity: p.opacity.value_at(local),
        position: p.transform.position.value_at(local),
        scale: p.transform.scale.value_at(local),
        scale_xy: p.transform.scale_xy.value_at(local),
        rotation: p.transform.rotation.value_at(local),
        anchor: p.transform.anchor,
        text_reveal: match &found.source {
            editor_core::model::ClipSource::Text(text) => text.reveal.value_at(local),
            _ => 1.0,
        },
        text_animators: match &found.source {
            editor_core::model::ClipSource::Text(text) => text
                .animators
                .iter()
                .map(|a| {
                    let mut values: std::collections::BTreeMap<String, f32> =
                        editor_core::text_animators::NUMBER_PARAMS
                            .iter()
                            .zip(a.number_anims())
                            .map(|(key, anim)| ((*key).to_owned(), anim.value_at(local)))
                            .collect();
                    let position = a.position.value_at(local);
                    values.insert("position.x".into(), position.x);
                    values.insert("position.y".into(), position.y);
                    (a.id.clone(), values)
                })
                .collect(),
            _ => std::collections::BTreeMap::new(),
        },
        text_path_offset: match &found.source {
            editor_core::model::ClipSource::Text(text) => {
                text.path.as_ref().map_or(0.0, |p| p.offset.value_at(local))
            }
            _ => 0.0,
        },
        effects: p
            .effects
            .iter()
            .map(|e| {
                let values = e
                    .kind
                    .param_keys()
                    .map(|key| {
                        let value = editor_core::clip_effects::param_at(e, key, local);
                        (key.to_owned(), value)
                    })
                    .collect();
                (e.id.0.clone(), values)
            })
            .collect(),
    })
}

/// Catalogue des effets (0.5) : paramètres, bornes, préréglages. Le panneau Effets et
/// l'Inspector le lisent, rien n'est recopié côté UI.
#[tauri::command]
#[specta::specta]
pub fn get_effect_catalog() -> Vec<editor_core::clip_effects::EffectInfo> {
    editor_core::clip_effects::catalog()
}

/// Enregistre le projet. `path` = `None` : le fichier courant (erreur s'il n'y en a pas,
/// l'UI demande alors un emplacement).
#[tauri::command]
#[specta::specta]
pub fn save_project(path: Option<String>, app: AppHandle) -> Result<ProjectStatus, String> {
    let (project, snapshot) = {
        let state = app.state::<ProjectState>();
        let editor = lock(&state);
        (editor.project().clone(), editor.current_snapshot())
    };
    {
        let files = app.state::<ProjectFile>();
        let mut file = files.0.lock().unwrap_or_else(|p| p.into_inner());
        let target = match (path, &file.path) {
            (Some(p), _) => PathBuf::from(p),
            (None, Some(current)) => current.clone(),
            (None, None) => return Err("no_path".into()),
        };
        editor_core::persist::save_project(&target, &project).map_err(|e| e.to_string())?;
        tracing::info!(path = %target.display(), "projet enregistré");
        file.path = Some(target);
        file.saved_snapshot = Some(snapshot);
    }
    // Enregistré : la copie de secours n'a plus de raison d'être.
    crate::recovery::discard_for(&app, &project);
    publish(&app, &project);
    Ok(status(&app))
}

/// Ouvre un fichier projet : il remplace le projet courant (nouvel historique).
#[tauri::command]
#[specta::specta]
pub fn open_project(path: String, app: AppHandle) -> Result<Project, String> {
    let file_path = PathBuf::from(&path);
    let (project, removed) =
        editor_core::persist::load_project_reporting(&file_path).map_err(|e| e.to_string())?;
    replace_project(&app, project.clone(), Some(file_path));
    report_removed(&app, removed);
    tracing::info!(path, "projet ouvert");
    Ok(project)
}

// --- Redémarrage pour une mise à jour (M7) -----------------------------------------------

/// Note écrite avant un redémarrage : le projet à rouvrir au lancement suivant.
#[derive(Debug, Serialize, Deserialize)]
struct ReopenMarker {
    path: PathBuf,
    /// Projet jamais enregistré : sauvé dans un fichier de récupération, rouvert « sans titre ».
    recovered: bool,
}

fn reopen_marker_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(crate::paths::data_dir(app)?.join("reopen.json"))
}

/// Avant d'installer une mise à jour : enregistre le projet (dans son fichier, ou dans un
/// fichier de récupération s'il n'a jamais été enregistré) et note de le rouvrir. Jamais de
/// perte de travail (knowledge/07).
pub fn save_for_restart(app: &AppHandle) -> Result<RestartSave, String> {
    let (current, saved_snapshot) = {
        let files = app.state::<ProjectFile>();
        let file = files.0.lock().unwrap_or_else(|p| p.into_inner());
        (file.path.clone(), file.saved_snapshot)
    };
    let before = RestartSave {
        path: current.clone(),
        saved_snapshot,
    };
    let data = crate::paths::data_dir(app)?;
    let (path, recovered) = match current {
        Some(path) => (path, false),
        None => (data.join("recovery").join("recovered.bobine"), true),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    save_project(Some(path.to_string_lossy().into_owned()), app.clone())?;
    let marker = ReopenMarker { path, recovered };
    let text = serde_json::to_string(&marker).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
    std::fs::write(reopen_marker_path(app)?, text).map_err(|e| e.to_string())?;
    Ok(before)
}

/// État du fichier projet avant `save_for_restart`, pour revenir en arrière si la mise à
/// jour ne s'installe pas.
pub struct RestartSave {
    path: Option<PathBuf>,
    saved_snapshot: Option<SnapshotId>,
}

/// L'installation a échoué : pas de redémarrage. Le projet garde son fichier d'origine (un
/// projet sans titre ne doit pas s'enregistrer en silence dans le fichier de récupération)
/// et ne sera pas rouvert au prochain lancement normal.
pub fn cancel_restart(app: &AppHandle, before: RestartSave) {
    if let Ok(marker) = reopen_marker_path(app) {
        let _ = std::fs::remove_file(marker);
    }
    {
        let files = app.state::<ProjectFile>();
        let mut file = files.0.lock().unwrap_or_else(|p| p.into_inner());
        file.path = before.path;
        file.saved_snapshot = before.saved_snapshot;
    }
    let project = current_project(app);
    publish(app, &project);
}

/// Au lancement : rouvre le projet enregistré avant une mise à jour, s'il y en a un.
pub fn reopen_after_restart(app: &AppHandle) {
    let Ok(marker_path) = reopen_marker_path(app) else {
        return;
    };
    let Some(marker) = std::fs::read_to_string(&marker_path)
        .ok()
        .and_then(|text| serde_json::from_str::<ReopenMarker>(&text).ok())
    else {
        return;
    };
    // Une seule fois, même si l'ouverture échoue (pas de boucle au lancement).
    let _ = std::fs::remove_file(&marker_path);
    match open_project(marker.path.to_string_lossy().into_owned(), app.clone()) {
        Ok(project) => {
            if marker.recovered {
                // Rouvert comme avant : sans titre et non enregistré.
                let files = app.state::<ProjectFile>();
                let mut file = files.0.lock().unwrap_or_else(|p| p.into_inner());
                file.path = None;
                file.saved_snapshot = None;
                drop(file);
                publish(app, &project);
            }
            tracing::info!(path = %marker.path.display(), "projet rouvert après mise à jour");
        }
        Err(e) => tracing::warn!(error = %e, "projet non rouvert après mise à jour"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::command::{AddMarker, Command};
    use editor_core::model::{Marker, MarkerColor};
    use std::sync::Arc;

    fn add_marker(index: usize) -> Transaction {
        Transaction {
            label: "marqueur".into(),
            origin: Origin::User,
            commands: vec![Command::AddMarker(AddMarker {
                marker: Marker {
                    id: editor_core::ids::MarkerId::new(format!("m{index}")),
                    time: Flicks::ZERO,
                    duration: Flicks::ZERO,
                    label: String::new(),
                    color: MarkerColor::Blue,
                    author: None,
                    resolved: false,
                    anchor: Default::default(),
                },
            })],
        }
    }

    /// L'UI et le serveur MCP dispatchent depuis deux threads : chaque publication porte un projet plus
    /// récent que la précédente, la dernière est donc l'état final.
    #[test]
    fn deux_threads_qui_modifient_publient_leurs_etats_dans_l_ordre() {
        let order = Arc::new(Mutex::new(()));
        let editor = Arc::new(Mutex::new(Editor::new(Project::new(
            ProjectId::new("P"),
            SequenceId::new("S"),
        ))));
        let published = Arc::new(Mutex::new(Vec::<usize>::new()));
        let handles: Vec<_> = (0..2)
            .map(|thread| {
                let (order, editor, published) = (order.clone(), editor.clone(), published.clone());
                std::thread::spawn(move || {
                    for i in 0..100 {
                        let tx = add_marker(thread * 1000 + i);
                        let done = change_and_publish(
                            &order,
                            &editor,
                            |e| e.dispatch(&tx),
                            |project| {
                                let count = project.active().map_or(0, |s| s.markers.len());
                                published.lock().unwrap().push(count);
                            },
                        );
                        assert!(done.is_ok());
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let published = published.lock().unwrap();
        let expected: Vec<usize> = (1..=200).collect();
        assert_eq!(*published, expected);
    }
}
