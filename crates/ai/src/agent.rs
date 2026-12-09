//! Agent de montage (knowledge/06, brique 3) : une demande en langage naturel devient UNE
//! transaction proposée, jamais appliquée ici.
//!
//! Boucle :
//! 1. le modèle peut appeler des requêtes en lecture seule (`queries`) ;
//! 2. il propose une transaction avec `propose_transaction` ;
//! 3. elle est validée en dry-run sur une copie du projet ; si elle est invalide, l'erreur
//!    lui est renvoyée (3 tentatives au plus) ;
//! 4. la transaction valide est rendue à l'appelant, qui la montre en prévisualisation.
//!
//! Les mêmes outils servent au serveur MCP (`mcp`) : aucune logique propre au MCP.

use crate::accents::{self, ADD_ACCENTS};
use crate::assemble::{self, ASSEMBLE};
use crate::bob_tools;
use crate::captions::{self, ADD_CAPTIONS};
pub use crate::commands::proposal_schema;
use crate::commands::{self, DESCRIBE_COMMANDS};
use crate::context::{self, ContextRef};
use crate::cut_list::{self, CUT_LIST};
use crate::draw::{self, DRAW};
use crate::found::{self, FIND_MEDIA, USE_MEDIA};
use crate::layering;
use crate::llm::{
    CreditReceipt, DemandShape, LlmConfig, LlmError, ProviderKind, StopReason, ToolCall, ToolDef,
    ToolImage, ToolResult, Transport, Turn, Usage, build_request, demand_usage, estimate_credits,
    parse_response, without_image_data,
};
use crate::look::{self, LOOK_SEQUENCE};
use crate::look_media::{self, LOOK_MEDIA};
use crate::outline::{self, Outline};
use crate::presets::{self, APPLY_PRESET};
use crate::queries::{self, ClipFilter};
use crate::questions::{self, ASK_USER, AgentQuestion};
use crate::review;
use crate::sfx::{self, PLACE_SOUND, SoundFile};
use crate::short_format::{self, ShortFormat};
use crate::signals::{self, Signals};
use crate::silences::{SilenceParams, SilencePlan, TimelineCut};
use crate::speakers::{self, CUT_TO_SPEAKER};
use crate::transcript::Transcript;
use crate::watch::{self, WATCH};
use editor_core::ids::ClipId;
use editor_core::model::{Project, Sequence};
use editor_core::{
    Command, Flicks, Origin, PreviewDiff, Rational, Transaction, apply_transaction, editor::diff,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

/// Ce que l'interface sait et que le projet ne contient pas.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct UiContext {
    /// Clips sélectionnés sur la timeline.
    pub selected_clips: Vec<String>,
    /// Médias sélectionnés dans le panneau Médias.
    pub selected_media: Vec<String>,
    /// Position de la tête de lecture.
    pub playhead: Flicks,
    /// Langue de l'interface (`fr`, `en`) : celle des réponses et des réglages par défaut.
    pub language: String,
}

/// Ce dont l'agent a besoin de l'application. L'app l'implémente avec l'état réel ; les
/// tests avec un projet en mémoire.
pub trait AgentHost {
    /// Le projet courant (une copie : les collections persistantes la rendent bon marché).
    fn project(&self) -> Project;
    fn ui_context(&self) -> UiContext;
    /// Le transcript d'un média, s'il a été transcrit.
    fn transcript(&self, media: &str) -> Option<Transcript>;
    /// Le plan de suppression des silences pour ces clips (calculé, pas appliqué).
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String>;
    /// Paramètres de silence par défaut (dépendent de la langue).
    fn default_silence_params(&self) -> SilenceParams;
    /// Images composées de la séquence active de `project` au début de chacune de ces images, le
    /// plus grand côté à `size` pixels (PNG), rendues en local par le compositing de l'export
    /// (`look_sequence`). `project` : le projet courant, ou la proposition en cours d'autocritique.
    /// Par défaut : pas de rendu (hôtes de test sans GPU).
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let _ = (project, times, size);
        Err("rendering is not available here".into())
    }
    /// Images du média lui-même (pas du montage) à ces instants du média, le plus grand côté à
    /// `size` pixels, en JPEG (`look_media`). Une image fixe : une seule image, `times` = `[0]`.
    /// Bloquant (décodage). Par défaut : indisponible.
    fn render_media(
        &self,
        media: &editor_core::model::MediaAsset,
        times: &[Flicks],
        size: u32,
    ) -> Result<Vec<ToolImage>, String> {
        let _ = (media, times, size);
        Err("looking at media is not available here".into())
    }
    /// Volume de la voix du média toutes les 10 ms (`voice::Loudness`), pour couper sur la parole
    /// réelle. Peut décoder le son du média (quelques secondes) : thread de l'agent seulement.
    /// Par défaut : aucun (coupes sur le transcript).
    fn loudness(&self, media: &str) -> Option<std::sync::Arc<crate::voice::Loudness>> {
        let _ = media;
        None
    }
    /// Sommaire du média (`outline`), fait une fois et gardé par l'hôte. Par défaut : aucun.
    fn outline(&self, media: &str) -> Option<Outline> {
        let _ = media;
        None
    }
    /// Signaux mesurés en local sur l'image et le son du média (`signals`), une fois et gardés
    /// par l'hôte. Ne BLOQUE JAMAIS (2026-12-01) : pas encore mesurés, l'hôte lance la mesure en
    /// arrière-plan et rend `None` (voir `signals_eta`). Par défaut : aucun.
    fn signals(&self, media: &str) -> Option<Signals> {
        let _ = media;
        None
    }
    /// Secondes qu'il reste, à peu près, à la mesure des signaux du média faite en arrière-plan ;
    /// `None` : aucune mesure en cours. Par défaut : aucune.
    fn signals_eta(&self, media: &str) -> Option<u32> {
        let _ = media;
        None
    }
    /// Visages de la plage `range` du média (instants du média, `faces` : YuNet en local dans un
    /// processus à part), mesurés au premier besoin et gardés par l'hôte (`layout.reframe`). Une
    /// analyse longue part en arrière-plan : l'erreur le dit à Bob. Par défaut : indisponible.
    fn faces(&self, media: &str, range: (Flicks, Flicks)) -> Result<crate::faces::Faces, String> {
        let _ = (media, range);
        Err("faces are not measured here".into())
    }
    /// Suit une zone d'un média (`track`, corrélation de motif dans un processus à part) :
    /// `apply_preset` `track`. Par défaut : indisponible.
    fn track_region(
        &self,
        media: &str,
        request: &crate::track::Request,
    ) -> Result<crate::track::Track, String> {
        let _ = (media, request);
        Err("tracking is not available here".into())
    }
    /// Décompose le clip SVG entier `clip` de `project` en un clip par calque sous un nul
    /// (`apply_preset` `svg.decompose`) : l'hôte lit le fichier, comme « Décomposer en calques ».
    /// Les commandes (`SetSvgLayer` comprise) sont construites par l'app, jamais par Bob.
    /// Par défaut : indisponible.
    fn decompose_svg(&self, project: &Project, clip: &ClipId) -> Result<Vec<Command>, String> {
        let _ = (project, clip);
        Err("SVG decomposition is not available here".into())
    }
    /// Remplace le transcript d'un média par sa version corrigée (`fix_transcripts`), en gardant
    /// l'original à côté. Par défaut : indisponible.
    fn replace_transcript(&self, media: &str, transcript: &Transcript) -> Result<(), String> {
        let _ = (media, transcript);
        Err("fixing transcripts is not available here".into())
    }
    /// Réponse d'un modèle vidéo (Gemini) qui a regardé et écouté `[start, end)` de la séquence
    /// active (`watch`). Par défaut : indisponible (le passage par le proxy de crédits reste à
    /// faire).
    fn watch(&self, start: Flicks, end: Flicks, question: &str) -> Result<String, String> {
        let _ = (start, end, question);
        Err("watching is not available here".into())
    }
    /// Demande au modèle vidéo (Bob v2, `video.rs`) : visionnage d'un média ou relecture du
    /// brouillon rendu. Par défaut : indisponible (mode local seul, sans accord vidéo).
    fn ask_video(&self, ask: &crate::video::VideoAsk) -> Result<crate::video::VideoAnswer, String> {
        let _ = ask;
        Err(crate::video::UNAVAILABLE.into())
    }
    /// Note gardée pour un média (dossier du média, Bob v2), par clé ; `None` si absente.
    /// L'hôte la range à côté de ses autres caches (empreinte du média). Par défaut : aucune.
    fn note(&self, media: &str, key: &str) -> Option<String> {
        let _ = (media, key);
        None
    }
    /// Garde une note pour un média (voir `note`). Par défaut : rien n'est gardé.
    fn keep_note(&self, media: &str, key: &str, text: &str) {
        let _ = (media, key, text);
    }
    /// Extrait un bruitage de la banque embarquée dans le dossier des données et rend (chemin,
    /// empreinte) pour l'importer (`place_sound`). Par défaut : indisponible.
    fn sound_file(&self, sound: &editor_sounds::Sound) -> Result<SoundFile, String> {
        let _ = sound;
        Err("the sound bank is not available here".into())
    }
    /// Skills installés et activés, pour un client MCP (prompts et `get_skill`). Bob, lui,
    /// reçoit seulement ceux cochés dans la conversation (`AgentRequest::skills`). Par défaut : aucun.
    fn skills(&self) -> Vec<crate::mcp::McpSkill> {
        Vec::new()
    }
    /// Le kit de marque actif du compte (docs/compte/kit-de-marque.md), lu par Bob dans l'état
    /// de l'éditeur et appliqué par `apply_preset` `brand.*`. Par défaut : aucun.
    fn brand_kit(&self) -> Option<editor_core::brand::BrandKit> {
        None
    }
    /// Médias libres de droits trouvés en ligne (`find_media`), par l'API du site avec la session
    /// du compte. Par défaut : indisponible.
    fn find_media(&self, request: &found::FindRequest) -> Result<Vec<found::FoundMedia>, String> {
        let _ = request;
        Err("searching media online is not available here".into())
    }
    /// Aperçu de chacun de ces résultats, en JPEG de petite taille, dans cet ordre (`find_media`
    /// avec `look`) ; `None` : pas d'aperçu pour celui-là. Par défaut : aucun.
    fn found_previews(&self, items: &[found::FoundMedia]) -> Vec<Option<ToolImage>> {
        vec![None; items.len()]
    }
    /// Télécharge un résultat dans le dossier des données (`found::download`), le sonde et garde
    /// son crédit à côté (`use_media`). Bloquant. Par défaut : indisponible.
    fn fetch_found(&self, item: &found::FoundMedia) -> Result<found::FetchedMedia, String> {
        let _ = item;
        Err("downloading media is not available here".into())
    }
    /// Le crédit gardé pour un fichier trouvé en ligne (par son empreinte). Par défaut : aucun.
    fn found_credit(&self, fingerprint: &str) -> Option<found::FoundMedia> {
        let _ = fingerprint;
        None
    }
    /// Fichiers des bibliothèques de l'utilisateur (dossiers d'effets et de sons déclarés dans
    /// les réglages), les seuls qu'un effet sur la sélection peut importer (`effects`). Par
    /// défaut : aucun.
    fn library(&self) -> Vec<crate::effects::LibraryItem> {
        Vec::new()
    }
}

/// Ce qu'un outil en lecture seule renvoie au modèle : du texte (JSON), et parfois des images.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOutput {
    pub text: String,
    pub images: Vec<ToolImage>,
}

/// Un média nommé par son fichier (`C0008.MP4`, comme dans le panneau) devient son id, partout
/// dans l'entrée d'un outil (`media`, passages `{media, …}`) : Bob s'y trompait à chaque demande
/// sur des rushes (essai du 2026-12-02). Un id connu ou un nom inconnu ne change pas.
pub fn with_media_ids(project: &Project, input: &Value) -> Value {
    let id_of = |text: &str| -> Option<String> {
        if project.media.iter().any(|m| m.id.0 == text) {
            return None;
        }
        project
            .media
            .iter()
            .find(|m| {
                std::path::Path::new(&m.path)
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(text))
            })
            .map(|m| m.id.0.clone())
    };
    match input {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, value)| {
                    let value = match (key.as_str(), value.as_str()) {
                        ("media", Some(text)) => id_of(text).map_or(value.clone(), Value::String),
                        _ => with_media_ids(project, value),
                    };
                    (key.clone(), value)
                })
                .collect(),
        ),
        Value::Array(items) => {
            Value::Array(items.iter().map(|v| with_media_ids(project, v)).collect())
        }
        _ => input.clone(),
    }
}

/// Bob monte la PAROLE par `assemble`, jamais par des `AddClip` écrits à la main (essai 6 du
/// 2026-12-02 : clips posés à la main, donc ni phrases entières, ni meilleure prise, ni marges).
/// Deux clips ou plus d'un média transcrit qui portent des mots : la proposition est refusée avec
/// les passages à donner à `assemble`. Un seul clip (plan d'illustration, reprise) passe.
fn refuse_hand_placed_speech(
    host: &dyn AgentHost,
    valid: ValidProposal,
) -> Result<ValidProposal, String> {
    let project = host.project();
    let Some(fps) = project.active().map(|s| s.fps) else {
        return Ok(valid);
    };
    let seconds = |t: Flicks| t.0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64;
    let spoken: Vec<Value> = valid
        .transaction
        .commands
        .iter()
        .filter_map(|command| {
            let Command::AddClip(add) = command else {
                return None;
            };
            let from = add.source_in.unwrap_or(Flicks::ZERO);
            let to = Flicks(from.0 + add.duration?.0);
            let words = host.transcript(&add.media.0)?.words();
            words
                .iter()
                .any(|w| w.start >= seconds(from) && w.end <= seconds(to))
                .then(|| {
                    json!({"media": add.media.0, "from": from.to_frame_nearest(fps),
                        "to": to.to_frame_nearest(fps)})
                })
        })
        .collect();
    if spoken.len() < 2 {
        return Ok(valid);
    }
    Err(format!(
        "Speech is never placed by hand with AddClip: only `{ASSEMBLE}` snaps it to whole \
        sentences, swaps repeated sentences for their best take and keeps room at the start and \
        end. Call `{ASSEMBLE}` (place `new_sequence`) with these passages, then add the rest in \
        another layer: {}",
        Value::Array(spoken)
    ))
}

/// Les noms de la demande (orthographe de l'utilisateur) qu'un transcript de la séquence active
/// écrit autrement, avec les mêmes consonnes ; les parties d'une adresse comptent
/// (« www.wissure.fr »).
pub fn names_to_fix(prompt: &str, host: &dyn AgentHost) -> Vec<String> {
    let project = host.project();
    let mut media: Vec<String> = Vec::new();
    for clip in project
        .active()
        .into_iter()
        .flat_map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()))
    {
        if let Some(m) = clip.media()
            && !media.contains(&m.0)
        {
            media.push(m.0.clone());
        }
    }
    let heard: std::collections::BTreeSet<String> = media
        .iter()
        .filter_map(|m| host.transcript(m))
        .flat_map(|t| t.words())
        .flat_map(|w| {
            w.text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|p| p.chars().count() >= 4)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    let mut names: Vec<String> = Vec::new();
    for asked in prompt.split_whitespace().map(review::bare_word) {
        if asked.chars().count() < 4
            || review::NOT_NAMES.contains(&asked.to_lowercase().as_str())
            || names.contains(&asked)
        {
            continue;
        }
        if heard.iter().any(|h| review::sounds_like(&asked, h)) {
            names.push(asked);
        }
    }
    // Le nom d'une adresse web dite dans les rushes (« www.wesur.fr ») est écrit juste par
    // construction : le correcteur cherche ses variantes entendues ailleurs, même en plusieurs
    // mots, même quand la demande ne le cite pas (essai 9 du 2026-12-03 : « oui sûr » dans les
    // sous-titres). Une fois par média : la note `FIXED_NAMES` garde les noms déjà passés.
    let done: String = media
        .iter()
        .filter_map(|m| host.note(m, FIXED_NAMES))
        .collect::<Vec<_>>()
        .join("\n");
    let addresses: std::collections::BTreeSet<String> = media
        .iter()
        .filter_map(|m| host.transcript(m))
        .flat_map(|t| t.words())
        .filter_map(|w| web_name(&w.text))
        .collect();
    for name in addresses {
        let known = names.iter().any(|n| n.to_lowercase() == name);
        if !known && !done.lines().any(|l| l == name) {
            let mut letters = name.chars();
            let capital = letters.next().map(|c| c.to_uppercase().collect::<String>());
            names.push(capital.unwrap_or_default() + letters.as_str());
        }
    }
    names
}

/// Note par média : les noms déjà passés au correcteur, un par ligne, en minuscules.
/// `-v2` (2026-12-03) : le correcteur ne reçoit plus que les phrases qui sonnent comme le nom ;
/// les médias passés avec l'ancienne méthode repassent une fois.
const FIXED_NAMES: &str = "fixed-names-v2";

/// Retient que ces noms ont été passés au correcteur pour les médias de la séquence active.
fn remember_fixed_names(host: &dyn AgentHost, names: &[String]) {
    let project = host.project();
    let mut media: Vec<String> = Vec::new();
    for clip in project
        .active()
        .into_iter()
        .flat_map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()))
    {
        if let Some(m) = clip.media()
            && !media.contains(&m.0)
        {
            media.push(m.0.clone());
        }
    }
    for m in media {
        let mut lines: Vec<String> = host
            .note(&m, FIXED_NAMES)
            .map(|n| n.lines().map(str::to_string).collect())
            .unwrap_or_default();
        for name in names {
            let name = name.to_lowercase();
            if !lines.contains(&name) {
                lines.push(name);
            }
        }
        host.keep_note(&m, FIXED_NAMES, &lines.join("\n"));
    }
}

/// Un préfixe d'ids encore libre pour un nouveau montage de la même demande : le premier
/// brouillon occupe `<préfixe>-seq`, et chaque nouvel essai était refusé (« already exists ») ;
/// Bob tournait en rond jusqu'à la limite (essai 11 du 2026-12-03).
fn fresh_prefix(project: &Project, prefix: &str) -> String {
    let taken = |p: &str| {
        let seq = format!("{p}-seq");
        project.sequences.iter().any(|s| s.id.0.starts_with(&seq))
    };
    if !taken(prefix) {
        return prefix.to_string();
    }
    (2..)
        .map(|n| format!("{prefix}-v{n}"))
        .find(|p| !taken(p))
        .unwrap_or_else(|| prefix.to_string())
}

/// Un nouvel essai de montage dans la même demande REMPLACE la séquence du brouillon qui porte
/// le même nom (essai 13 du 2026-12-03 : trois séquences « TikTok promo » rendues, dont deux
/// ratées). Rien ne change hors de la demande en cours (ids de son préfixe seulement).
fn replacing_earlier_draft(
    project: &Project,
    demand_prefix: &str,
    prefix: &str,
    valid: ValidProposal,
    text: String,
) -> Result<(ValidProposal, String), String> {
    if prefix == demand_prefix {
        return Ok((valid, text));
    }
    let names: Vec<&str> = valid
        .transaction
        .commands
        .iter()
        .filter_map(|c| match c {
            Command::CreateSequence(c) => Some(c.name.as_str()),
            _ => None,
        })
        .collect();
    let earlier: Vec<Command> = project
        .sequences
        .iter()
        .filter(|s| s.id.0.starts_with(demand_prefix) && names.contains(&s.name.as_str()))
        .map(|s| {
            Command::DeleteSequence(editor_core::command::DeleteSequence {
                sequence: s.id.clone(),
            })
        })
        .collect();
    if earlier.is_empty() {
        return Ok((valid, text));
    }
    let count = earlier.len();
    let mut commands = earlier;
    commands.extend(valid.transaction.commands.iter().cloned());
    let replaced = validate_commands(project, &valid.transaction.label, commands)?;
    Ok((
        replaced,
        format!("{text}\nReplaces {count} earlier draft sequence(s) of the same name."),
    ))
}

/// Le nom propre d'une adresse web (« www.wesur.fr » → « wesur ») : ni le préfixe ni le domaine
/// de premier niveau, 4 lettres au moins.
fn web_name(word: &str) -> Option<String> {
    let parts: Vec<&str> = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .split('.')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.len() < 2 {
        return None;
    }
    let name = parts
        .iter()
        .rev()
        .nth(1)
        .filter(|p| p.chars().count() >= 4 && p.chars().all(char::is_alphanumeric))?;
    Some(name.to_lowercase())
}

/// `fix_transcripts` : un appel au petit modèle pour tous les transcripts visés, corrections
/// appliquées en Rust puis gardées par l'hôte. Les noms donnés par Bob (demande, kit de marque)
/// passent avant les devinettes des sommaires.
fn fix_transcripts(
    host: &dyn AgentHost,
    config: &LlmConfig,
    transport: &dyn Transport,
    input: &Value,
) -> Result<ToolOutput, String> {
    let project = host.project();
    let asked: Vec<String> = input
        .get("media")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let ids: Vec<String> = if asked.is_empty() {
        let mut ids: Vec<String> = Vec::new();
        for clip in project
            .active()
            .into_iter()
            .flat_map(|s| s.tracks.iter().flat_map(|t| t.clips.iter()))
        {
            if let Some(m) = clip.media()
                && !ids.contains(&m.0)
            {
                ids.push(m.0.clone());
            }
        }
        ids
    } else {
        asked
    };
    let name_of = |id: &str| {
        project
            .media
            .iter()
            .find(|m| m.id.0 == id)
            .and_then(|m| std::path::Path::new(&m.path).file_name())
            .map_or(id.to_string(), |n| n.to_string_lossy().into_owned())
    };
    let transcripts: Vec<(String, Transcript)> = ids
        .iter()
        .filter_map(|id| Some((id.clone(), host.transcript(id)?)))
        .collect();
    if transcripts.is_empty() {
        return Err(format!("{NOT_TRANSCRIBED}: no transcribed media to fix"));
    }
    let names: Vec<String> = input
        .get("names")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let guessed: Vec<String> = transcripts
        .iter()
        .filter_map(|(id, _)| host.outline(id))
        .flat_map(|o| o.names)
        .collect();
    let named: Vec<(String, &Transcript)> =
        transcripts.iter().map(|(id, t)| (name_of(id), t)).collect();
    let (fixes, _) = crate::fix_transcript::ask(
        config,
        transport,
        crate::fix_transcript::prompt(&names, &guessed, &named),
    )?;
    let mut lines = Vec::new();
    for (id, t) in &transcripts {
        let (fixed, count) = crate::fix_transcript::apply(t, &fixes);
        if count > 0 {
            host.replace_transcript(id, &fixed)?;
            lines.push(format!("{}: {count} fix(es)", name_of(id)));
        }
    }
    let text = if lines.is_empty() {
        "Transcripts checked: nothing to fix.".to_string()
    } else {
        format!(
            "Transcripts fixed ({}): {}. Every tool now reads the fixed words; tell the user in \
            one short sentence which names you fixed.",
            lines.join(", "),
            crate::fix_transcript::describe(&fixes)
        )
    };
    Ok(ToolOutput {
        text,
        images: Vec::new(),
    })
}

/// Exécute un outil en lecture seule (requêtes et `look_sequence`). `Err` : message pour le
/// modèle.
pub fn run_tool(host: &dyn AgentHost, name: &str, input: &Value) -> Result<ToolOutput, String> {
    if name == crate::takes::COMPARE_TAKES {
        return Ok(ToolOutput {
            text: crate::takes::run(host, input)?,
            images: Vec::new(),
        });
    }
    if name == crate::style::STUDY_STYLE {
        let media = input
            .get("media")
            .and_then(Value::as_str)
            .ok_or("missing string `media`")?;
        return Ok(ToolOutput {
            text: crate::style::get_or_make(host, media)?,
            images: Vec::new(),
        });
    }
    if name == crate::dossier::GET_DOSSIER {
        // Sans `media` : tous les médias de la séquence active, dans l'ordre de la timeline, en UN
        // appel (banc : trois appels et des relectures du transcript pour trois rushes).
        let media: Vec<String> = match input.get("media").and_then(Value::as_str) {
            Some(m) => vec![m.to_string()],
            None => {
                let project = host.project();
                let seq = project.active().ok_or("no active sequence")?;
                let mut clips: Vec<&editor_core::model::Clip> = seq
                    .tracks
                    .iter()
                    .filter(|t| t.kind == editor_core::model::TrackKind::Video)
                    .flat_map(|t| t.clips.iter())
                    .collect();
                clips.sort_by_key(|c| c.timeline_start);
                let mut ids: Vec<String> = Vec::new();
                for c in clips {
                    if let Some(m) = c.media()
                        && !ids.contains(&m.0)
                    {
                        ids.push(m.0.clone());
                    }
                }
                ids
            }
        };
        // Un média raté ne fait plus perdre les autres (2026-12-02 : un seul échec, et Bob a
        // monté un rush sans l'avoir fait regarder). Tous ratés : l'erreur du premier.
        let mut text = String::new();
        let mut first_error: Option<String> = None;
        let mut made: Vec<crate::dossier::Dossier> = Vec::new();
        for m in &media {
            match crate::dossier::get_or_make(host, m) {
                Ok(dossier) => {
                    text += &(crate::dossier::describe(&dossier) + "\n");
                    made.push(dossier);
                }
                Err(error) if media.len() == 1 => return Err(error),
                Err(error) => {
                    text += &format!(
                        "No dossier for `{m}` ({error}): ask `get_dossier` for it alone again, \
                        or work from its transcript and `look_media`.\n"
                    );
                    first_error.get_or_insert(error);
                }
            }
        }
        if let Some(error) = first_error.filter(|_| !text.contains("Dossier of")) {
            return Err(error);
        }
        // Le script (meilleure prise de chaque chose dite) en tête : Bob n'a plus qu'à choisir
        // quoi garder (essai 15 du 2026-12-03 : prises ratées et accroche en double choisies).
        let script = crate::dossier::script(&made);
        if !script.is_empty() {
            text = crate::dossier::describe_script(&script) + "\n" + &text;
        }
        return Ok(ToolOutput {
            text,
            images: Vec::new(),
        });
    }
    if name == LOOK_SEQUENCE {
        return look_at(host, &host.project(), input);
    }
    if name == LOOK_MEDIA {
        let project = host.project();
        let request = look_media::parse(&project, input)?;
        let images = host.render_media(&request.media, &request.times, request.size)?;
        return Ok(ToolOutput {
            text: look_media::describe(&project, &request, &images).to_string(),
            images,
        });
    }
    if name == WATCH {
        let project = host.project();
        let sequence = project.active().ok_or("no active sequence")?;
        let request = watch::parse(sequence, input)?;
        let answer = host.watch(request.start, request.end, &request.question)?;
        return Ok(ToolOutput {
            text: answer,
            images: Vec::new(),
        });
    }
    if name == FIND_MEDIA {
        let request = found::parse_find(input)?;
        let items = host.find_media(&request)?;
        found::remember(&items);
        // Les aperçus : un échec n'empêche pas de rendre la liste.
        let mut images = Vec::new();
        let mut previewed = Vec::new();
        if request.look {
            let shown = &items[..items.len().min(found::MAX_PREVIEWS)];
            for (item, image) in shown.iter().zip(host.found_previews(shown)) {
                if let Some(image) = image {
                    previewed.push(item.id.as_str());
                    images.push(image);
                }
            }
        }
        return Ok(ToolOutput {
            text: found::describe(&items, &previewed),
            images,
        });
    }
    if name == DESCRIBE_COMMANDS {
        return commands::run_describe(input).map(|value| ToolOutput {
            text: value.to_string(),
            images: Vec::new(),
        });
    }
    run_query(host, name, input).map(|value| ToolOutput {
        text: value.to_string(),
        images: Vec::new(),
    })
}

/// Taille de requête au-delà de laquelle les images partent : la limite du proxy de crédits
/// (1 048 576 octets, `routes/llm.ts` de genez-suite-web) moins une marge pour l'enveloppe.
pub const MAX_REQUEST_BYTES: usize = 1_000_000;

/// Taille du corps JSON tel qu'il sera envoyé.
fn request_bytes(body: &Value) -> usize {
    serde_json::to_vec(body).map_or(0, |bytes| bytes.len())
}

/// Retire les images des résultats d'outils (seul le dernier tour en porte) et le dit au modèle.
/// `false` s'il n'y avait aucune image à retirer.
fn drop_last_images(turns: &mut [Turn]) -> bool {
    let mut dropped = false;
    for turn in turns.iter_mut() {
        if let Turn::ToolResults(results) = turn {
            for result in results.iter_mut().filter(|r| !r.images.is_empty()) {
                result.images.clear();
                result.content.push_str(
                    "\n[The images were dropped: the request was too large. Ask again for \
                    fewer instants or a smaller size.]",
                );
                dropped = true;
            }
        }
    }
    dropped
}

/// `look_sequence` sur ce projet : le courant, ou la proposition que Bob relit.
fn look_at(host: &dyn AgentHost, project: &Project, input: &Value) -> Result<ToolOutput, String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let request = look::parse(sequence, input)?;
    let images = host.render_sequence(project, &request.times, request.size)?;
    Ok(ToolOutput {
        text: look::describe(sequence, &request, &images).to_string(),
        images,
    })
}

/// Autocritique visuelle : les images de la proposition aux instants de `review::look_times`
/// (titres, effets, animations), rendues sans que Bob le demande. Rien si la proposition ne
/// change pas l'image ou si l'hôte ne sait pas rendre (le rapport textuel reste).
fn review_looks(host: &dyn AgentHost, before: &Project, after: &Project) -> Option<ToolOutput> {
    let times = review::look_times(before, after);
    let sequence = after.active()?;
    if times.is_empty() {
        return None;
    }
    let frames: Vec<i64> = times
        .iter()
        .map(|t| t.to_frame_floor(sequence.fps))
        .collect();
    look_at(host, after, &json!({ "frames": frames })).ok()
}

/// Nom de l'outil qui propose la transaction.
pub const PROPOSE: &str = "propose_transaction";
/// Sommaire d'un média (plan sobriété, perception-v1 §8.1).
pub const GET_OUTLINE: &str = "get_outline";
/// Attaques fortes du son d'un clip, en images de la timeline (manques TikTok, 2026-11-30).
pub const GET_HITS: &str = "get_hits";
/// L'aimant de `get_hits` : une coupe prévue à 3 images au plus d'une attaque s'y cale.
const HIT_SNAP_FRAMES: i64 = 3;
/// Attaques rendues au plus par `get_hits` sans `near` (une musique de 3 min en a ~400).
const MAX_HITS: usize = 200;
/// Au-delà, `get_transcript` exige une plage : 45 min de transcript = ≈ 51 000 tokens.
pub const LONG_MEDIA_S: i64 = 600;
/// Plage la plus longue que `get_transcript` rend en une fois.
pub const MAX_TRANSCRIPT_RANGE_S: i64 = 300;
/// Passages rendus au plus par `search_transcripts`.
const MAX_SEARCH_HITS: usize = 15;

/// Marque d'un outil qui ne trouve rien parce que le média n'a pas de transcript : l'étape est
/// montrée « pas encore transcrite » (pas une erreur) et l'UI propose de transcrire le média.
pub const NOT_TRANSCRIBED: &str = "not transcribed yet";

/// Fin du brouillon par couches : relecture du montage entier (2026-12-01).
pub const FINISH_EDIT: &str = "finish_edit";
/// Rendu à Bob après chaque couche : la demande continue.
const LAYER_ADDED: &str = "Add the next layer the request and the style guides call for (captions, a hook \
    title, `add_accents` on the strong moments, an illustration, a motion), then \
    `finish_edit`. Raw rushes: nothing past the assembly and captions; offer the rest.";

/// Rendu à Bob après un outil de Bob v1 (dérush, sélection, habillage) : la demande continue.
const TASK_ADDED: &str = "Added to your proposal. Call another of these tools only if the request \
    asks for it too; otherwise answer the user now.";

/// `get_outline` sans sommaire : nom, durée, transcription et signaux, rendus tout de suite. Les
/// signaux pas encore mesurés le sont en arrière-plan par l'hôte : Bob n'attend jamais.
fn media_status(
    host: &dyn AgentHost,
    media: &str,
    fps: Rational,
    measured: Option<String>,
) -> Result<String, String> {
    let project = host.project();
    let asset = project
        .media
        .iter()
        .find(|m| m.id.0 == media)
        .ok_or_else(|| format!("unknown media `{media}`"))?;
    let name = std::path::Path::new(&asset.path)
        .file_name()
        .map_or(media.to_string(), |n| n.to_string_lossy().into_owned());
    let mut out = format!("Media `{media}` ({name})");
    if let Some(info) = &asset.info {
        out += &format!(
            ", {} long ({}f)",
            review::clock(info.duration),
            info.duration.to_frame_floor(fps)
        );
    }
    if host.transcript(media).is_none() {
        // Pas `NOT_TRANSCRIBED` : regarder un média sans transcript ne bloque rien (gameplay,
        // musique, plans sans parole) ; seuls les outils qui lisent des mots le signalent.
        out += ". No transcript: work from the picture and sound (signals below, `look_media`, \
            `get_dossier`); words matter only for cuts on what is said or captions.";
    } else {
        out += ". No outline could be made: use `search_transcripts`, or `get_transcript` with a range.";
    }
    match (measured, host.signals_eta(media)) {
        (Some(signals), _) => out += &format!("\n{signals}"),
        (None, Some(eta)) => {
            out += &format!(
                "\nSignals (shots, motion, loudness) are being measured in the background, ready \
                in about {} min.",
                eta.div_ceil(60).max(1)
            )
        }
        (None, None) => {}
    }
    Ok(out)
}

/// Les médias sans transcript visés par un outil (`media`, ou les médias des `clips`) ; sans
/// cible (`search_transcripts`), ceux du projet qui ont du son, trois au plus.
fn untranscribed_media(host: &dyn AgentHost, input: &Value) -> Vec<String> {
    let project = host.project();
    let mut wanted: Vec<String> = Vec::new();
    if let Some(media) = input.get("media").and_then(Value::as_str) {
        wanted.push(media.to_string());
    } else if let Some(clips) = input.get("clips").and_then(Value::as_array) {
        let ids: Vec<&str> = clips.iter().filter_map(Value::as_str).collect();
        for sequence in &project.sequences {
            for clip in sequence.tracks.iter().flat_map(|t| t.clips.iter()) {
                if let Some(media) = clip.media()
                    && ids.contains(&clip.id.0.as_str())
                    && !wanted.contains(&media.0)
                {
                    wanted.push(media.0.clone());
                }
            }
        }
    } else {
        wanted = project
            .media
            .iter()
            .filter(|m| m.info.as_ref().is_some_and(|i| i.audio_streams > 0))
            .map(|m| m.id.0.clone())
            .collect();
    }
    wanted
        .into_iter()
        .filter(|m| project.media.iter().any(|a| &a.id.0 == m) && host.transcript(m).is_none())
        .take(3)
        .collect()
}

/// Le transcript, réduit à la plage demandée (`start_f`, `end_f` en images du média). Sans
/// plage, un média long est refusé : Bob lit d'abord le sommaire.
fn transcript_range(t: &Transcript, input: &Value, fps: Rational) -> Result<Transcript, String> {
    let range = (
        input.get("start_f").and_then(Value::as_i64),
        input.get("end_f").and_then(Value::as_i64),
    );
    let length = t.segments.last().map_or(0.0, |s| s.end);
    let (start, end) = match range {
        (Some(a), Some(b)) if b > a => (
            Flicks::from_frame(a, fps).0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64,
            Flicks::from_frame(b, fps).0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64,
        ),
        (None, None) if length <= LONG_MEDIA_S as f64 => return Ok(t.clone()),
        (None, None) => {
            return Err(format!(
                "this transcript is long ({} min): call `{GET_OUTLINE}` first, then \
                `get_transcript` with `start_f` and `end_f` (at most {MAX_TRANSCRIPT_RANGE_S} s), \
                or `search_transcripts`",
                (length / 60.0).round()
            ));
        }
        _ => return Err("give both `start_f` and `end_f`, with `end_f` after `start_f`".into()),
    };
    if end - start > MAX_TRANSCRIPT_RANGE_S as f64 {
        return Err(format!(
            "at most {MAX_TRANSCRIPT_RANGE_S} s per call: split the range"
        ));
    }
    let mut out = t.clone();
    out.segments.retain(|s| s.end > start && s.start < end);
    Ok(out)
}

/// Les outils exposés au modèle : requêtes en lecture seule + `propose_transaction`, dont le
/// schéma est généré depuis `schema/commands.json` (le schéma des commandes du core).
pub fn tool_definitions() -> Vec<ToolDef> {
    let object = |properties: Value, required: &[&str]| json!({"type": "object", "properties": properties, "required": required});
    let clips = json!({"type": "array", "items": {"type": "string"},
        "description": "Clip ids (audio or linked video clips)."});
    vec![
        ToolDef {
            name: "get_sequence_summary".into(),
            description: "The active sequence again (same format as in the editor state), up to \
                400 clips."
                .into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_selection".into(),
            description: "Ids of the selected timeline clips and Media panel media.".into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_playhead".into(),
            description: "Playhead position (`playhead_f`).".into(),
            input_schema: object(json!({}), &[]),
        },
        ToolDef {
            name: "get_clips_in_range".into(),
            description: "Clips overlapping the timeline frames [start_f, end_f), all tracks."
                .into(),
            input_schema: object(
                json!({"start_f": {"type": "integer"}, "end_f": {"type": "integer"}}),
                &["start_f", "end_f"],
            ),
        },
        ToolDef {
            name: "find_clips".into(),
            description: "Find clips by source file name (case-insensitive substring), track, \
                media, kind or enabled state. Every filter is optional."
                .into(),
            input_schema: object(
                json!({
                    "name": {"type": "string"},
                    "track": {"type": "string"},
                    "media": {"type": "string"},
                    "kind": {"type": "string", "enum": ["video", "audio"]},
                    "enabled": {"type": "boolean"}
                }),
                &[],
            ),
        },
        ToolDef {
            name: GET_OUTLINE.into(),
            description: "Outline of a media: for speech, summary, parts with bounds, highlights \
                (funny, strong, quotes, ad) and misheard names; for every media, signals measured \
                on picture and sound (shot cuts, motion, loudest moments, silences, music beat). \
                Read it FIRST for any question or edit on a long media, then read only the ranges \
                you need."
                .into(),
            input_schema: object(json!({"media": {"type": "string"}}), &["media"]),
        },
        ToolDef {
            name: GET_HITS.into(),
            description: "Timeline frames of the strong sound hits (drum, struck note, impact) \
                of a clip, in [start_f, end_f): cut ON them. `near`: your planned cut frames, \
                each snapped to a hit within 3 frames."
                .into(),
            input_schema: object(
                json!({
                    "clip": {"type": "string"},
                    "start_f": {"type": "integer"},
                    "end_f": {"type": "integer"},
                    "near": {"type": "array", "items": {"type": "integer"}}
                }),
                &["clip"],
            ),
        },
        ToolDef {
            name: "get_transcript".into(),
            description: format!(
                "Transcript of a media by sentence: `media_f` (media time) and, for each clip \
                showing it, `on` (timeline frames). Give `start_f` and `end_f` (MEDIA frames, at \
                most {MAX_TRANSCRIPT_RANGE_S} s); without them only a media shorter than \
                {LONG_MEDIA_S} s is returned whole. `words: true` adds `[word, start_f, end_f]` \
                on the first `on` clip (about 0.1 s precise): ask only to cut on a word."
            ),
            input_schema: object(
                json!({"media": {"type": "string"}, "words": {"type": "boolean"},
                    "start_f": {"type": "integer"}, "end_f": {"type": "integer"}}),
                &["media"],
            ),
        },
        ToolDef {
            name: "search_transcripts".into(),
            description: "Search a phrase in ALL transcripts (case, accents, punctuation \
                ignored): passages in MEDIA frames (`media_f`) with their sentence. For \"find \
                where I talk about X\": `SetMediaRange` (kind `favorite`) on them, or clips built \
                from them."
                .into(),
            input_schema: object(json!({"query": {"type": "string"}}), &["query"]),
        },
        ToolDef {
            name: "get_silences".into(),
            description: "Detect silences (voice activity) in clips. Returns `cut_list`: pass it \
                as `clips` to the `cut_list` tool, unchanged, to remove them."
                .into(),
            input_schema: object(
                json!({
                    "clips": clips.clone(),
                    "min_silence_s": {"type": "number", "description": "Default 0.5."},
                    "margin_s": {"type": "number",
                        "description": "Kept around speech. Default 0.1."},
                    "failed_takes": {"type": "boolean",
                        "description": "Also remove failed takes. Default false."},
                    "repetitions": {"type": "boolean",
                        "description": "Also remove a word said twice in a row (« fin... fin »). Default false."}
                }),
                &["clips"],
            ),
        },
        ToolDef {
            name: "get_retakes".into(),
            description: "Failed takes (a sentence abandoned and started again) in the \
                transcript of clips: removed and kept take (text, media frames), and `cut_list` \
                that removes them (pass it to the `cut_list` tool)."
                .into(),
            input_schema: object(json!({"clips": clips}), &["clips"]),
        },
        look::tool_definition(),
        look_media::tool_definition(),
        cut_list::tool_definition(),
        captions::tool_definition(),
        speakers::tool_definition(),
        assemble::tool_definition(),
        crate::dossier::tool_definition(),
        keep_lines_definition(),
        crate::style::tool_definition(),
        crate::takes::tool_definition(),
        presets::tool_definition(),
        sfx::tool_definition(),
        accents::tool_definition(),
        draw::tool_definition(),
        ToolDef {
            name: FINISH_EDIT.into(),
            description:
                "Your draft is complete: Bobine reviews the whole edit with pictures. Then \
                fix it with one more layer, or answer the user."
                    .into(),
            input_schema: json!({"type": "object", "properties": {}}),
        },
        found::find_definition(),
        found::use_definition(),
        ToolDef {
            name: DESCRIBE_COMMANDS.into(),
            description: "Exact JSON schema of the named commands (fields, types, enums, \
                examples). Call it once, for all the commands you will use whose fields are not \
                obvious from the catalog in `propose_transaction`."
                .into(),
            input_schema: commands::describe_tool_input(),
        },
        ToolDef {
            name: PROPOSE.into(),
            description: format!(
                "Propose ONE transaction (label + commands) answering the request. It is \
                validated on a copy of the project; if invalid, the error (with the schema of the \
                faulty command) is returned and you fix it. If valid, the user previews it and \
                applies it or not.\n{}",
                command_catalog()
            ),
            input_schema: commands::light_proposal_schema(),
        },
    ]
}

/// Le catalogue des commandes, avec la façon de le lire. Partagé avec le MCP.
pub fn command_catalog() -> String {
    format!(
        "Commands: `Name required [optional]: summary`. Each command is an object \
        `{{\"type\": Name, ...fields}}`.\n{}",
        commands::catalog()
    )
}

/// Exécute une requête en lecture seule. `Err` : message renvoyé au modèle.
pub fn run_query(host: &dyn AgentHost, name: &str, input: &Value) -> Result<Value, String> {
    let fps = queries::agent_fps(&host.project());
    // Un instant de la timeline : `<key>_f` en images (la règle), ou `<key>_s` en secondes
    // (clients MCP plus anciens).
    let time = |key: &str| {
        if let Some(frame) = input.get(format!("{key}_f")).and_then(Value::as_i64) {
            return Ok(Flicks::from_frame(frame, fps));
        }
        input
            .get(format!("{key}_s"))
            .and_then(Value::as_f64)
            .map(|s| Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64))
            .ok_or_else(|| format!("missing integer `{key}_f`"))
    };
    match name {
        "get_sequence_summary" => Ok(queries::sequence_summary(&host.project(), 400)),
        "get_selection" => {
            let ui = host.ui_context();
            Ok(json!({"clips": ui.selected_clips, "media": ui.selected_media}))
        }
        "get_playhead" => {
            let ui = host.ui_context();
            Ok(json!({"playhead_f": ui.playhead.to_frame_nearest(fps)}))
        }
        "get_clips_in_range" => Ok(queries::clips_in_range(
            &host.project(),
            time("start")?,
            time("end")?,
        )),
        "find_clips" => {
            let filter: ClipFilter =
                serde_json::from_value(input.clone()).map_err(|e| e.to_string())?;
            Ok(queries::find_clips(&host.project(), &filter))
        }
        "get_transcript" => {
            let media = input
                .get("media")
                .and_then(Value::as_str)
                .ok_or("missing string `media`")?;
            let words = input.get("words").and_then(Value::as_bool) == Some(true);
            match host.transcript(media) {
                Some(t) => {
                    let project = host.project();
                    let t = transcript_range(&t, input, queries::agent_fps(&project))?;
                    Ok(queries::transcript_on_timeline(&project, media, &t, words))
                }
                None => Err(format!(
                    "media `{media}` is {NOT_TRANSCRIBED}: no words to read."
                )),
            }
        }
        "search_transcripts" => {
            let query = input
                .get("query")
                .and_then(Value::as_str)
                .ok_or("missing string `query`")?;
            let project = host.project();
            let transcripts: Vec<_> = project
                .media
                .iter()
                .filter_map(|m| Some((m.id.clone(), host.transcript(&m.id.0)?)))
                .collect();
            if transcripts.is_empty() {
                return Err(format!(
                    "every media is {NOT_TRANSCRIBED}: no words to search."
                ));
            }
            let mut hits = queries::search_transcripts(&transcripts, query, MAX_SEARCH_HITS);
            // Rien pour la phrase exacte : chaque mot d'au moins 4 lettres, séparément (un nom
            // mal transcrit ou une formulation différente ne doit pas finir en « rien trouvé »).
            if hits.is_empty() {
                for word in query.split_whitespace().filter(|w| w.chars().count() >= 4) {
                    for hit in queries::search_transcripts(&transcripts, word, MAX_SEARCH_HITS) {
                        if hits.len() < MAX_SEARCH_HITS && !hits.contains(&hit) {
                            hits.push(hit);
                        }
                    }
                }
            }
            Ok(queries::transcript_hits_json(&project, &hits))
        }
        GET_OUTLINE => {
            let media = input
                .get("media")
                .and_then(Value::as_str)
                .ok_or("missing string `media`")?;
            let fps = queries::agent_fps(&host.project());
            let measured = host.signals(media);
            let outline = host.outline(media).map(|mut o| {
                // Un moment qui contient un pic sonore mesuré : rire ou réaction probable (les
                // rires du podcast de test sont les deux pics les plus forts).
                let loud = measured
                    .as_ref()
                    .map(|s| signals::loud_moments(&s.loudness, 12))
                    .unwrap_or_default();
                for m in &mut o.moments {
                    if let Some((_, db)) = loud
                        .iter()
                        .find(|(at, _)| (m.start - 3.0..=m.end + 3.0).contains(&(*at as f64)))
                    {
                        m.text += &format!(" [loud +{db:.0} dB here: laughter or reaction likely]");
                    }
                }
                outline::render(media, &o, fps)
            });
            let measured = measured.map(|s| signals::render(&s, fps));
            match (outline, measured) {
                (Some(o), Some(s)) => Ok(Value::String(format!("{o}{s}"))),
                (Some(text), None) => Ok(Value::String(text)),
                // Pas de sommaire : ce qu'on sait du média, TOUT DE SUITE (jamais d'attente).
                (None, measured) => media_status(host, media, fps, measured).map(Value::String),
            }
        }
        GET_HITS => {
            let id = input
                .get("clip")
                .and_then(Value::as_str)
                .ok_or("missing string `clip`")?;
            let project = host.project();
            let sequence = project.active().ok_or("no active sequence")?;
            let clip = sequence
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id.0 == id)
                .ok_or_else(|| format!("unknown clip `{id}`"))?;
            if clip.props.reversed {
                return Err("this clip plays backwards: no hits".into());
            }
            let media = clip.media().ok_or("this clip has no media")?;
            let measured = host
                .signals(&media.0)
                .ok_or("no sound measured for this media yet")?;
            let fps = sequence.fps;
            let frame = |key: &str| input.get(key).and_then(Value::as_i64);
            let from = frame("start_f").map_or(clip.timeline_start, |f| Flicks::from_frame(f, fps));
            let to = frame("end_f").map_or(clip.end(), |f| Flicks::from_frame(f, fps));
            let hits = signals::hit_frames(&measured.onsets, clip, fps, from, to);
            match input.get("near").and_then(Value::as_array) {
                Some(near) => {
                    let near: Vec<i64> = near.iter().filter_map(Value::as_i64).collect();
                    let snapped = signals::snap_to_hits(&near, &hits, HIT_SNAP_FRAMES);
                    Ok(json!({"snapped": snapped}))
                }
                None => {
                    let total = hits.len();
                    let mut out =
                        json!({"hits_f": hits.into_iter().take(MAX_HITS).collect::<Vec<_>>()});
                    if total > MAX_HITS {
                        out["more"] =
                            json!(format!("{} more: ask a later start_f", total - MAX_HITS));
                    }
                    Ok(out)
                }
            }
        }
        "get_silences" => {
            let clips: Vec<ClipId> = input
                .get("clips")
                .and_then(Value::as_array)
                .ok_or("missing array `clips`")?
                .iter()
                .filter_map(Value::as_str)
                .map(|id| ClipId(id.to_string()))
                .collect();
            // Valeurs d'un monteur, pas celles du geste de l'app (banc 0.8.3 : 296,8 s sur 300) :
            // un blanc de plus de 0,5 s ramené à 0,2 s.
            let mut params = host.default_silence_params();
            params.min_silence = input
                .get("min_silence_s")
                .and_then(Value::as_f64)
                .unwrap_or(BOB_MIN_SILENCE_S);
            params.margin = input
                .get("margin_s")
                .and_then(Value::as_f64)
                .unwrap_or(BOB_MARGIN_S);
            // Bob ne retire les prises ratées que si la demande le dit (« et les ratés »).
            params.cut_retakes = input
                .get("failed_takes")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            params.cut_repetitions = input
                .get("repetitions")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let plan = host.silences(&clips, &params)?;
            let project = host.project();
            let sequence = project.active().ok_or("no active sequence")?;
            let mut out = json!({
                "removed_f": seconds_to_frames(plan.removed_seconds, fps),
                "total_f": seconds_to_frames(plan.total_seconds, fps),
                "cut_list": cuts_by_clip(sequence, &clips, &plan.cuts),
            });
            // Les « euh », mots repris et faux départs demandent les mots : sans transcript, seuls
            // les blancs sont trouvés (banc 0.8.3 : Bob annonçait des répétitions coupées).
            if params.cut_repetitions || params.cut_retakes {
                let words_missing = sequence
                    .tracks
                    .iter()
                    .flat_map(|t| t.clips.iter())
                    .filter(|c| clips.contains(&c.id))
                    .filter_map(|c| c.media())
                    .any(|m| host.transcript(&m.0).is_none());
                if words_missing {
                    out["note"] = json!(format!(
                        "the media is {NOT_TRANSCRIBED}: only the blanks are in this list; « euh », \
                        repeated words and false starts need the words. Say so, never claim them."
                    ));
                }
            }
            Ok(out)
        }
        "get_retakes" => {
            let clips: Vec<ClipId> = input
                .get("clips")
                .and_then(Value::as_array)
                .ok_or("missing array `clips`")?
                .iter()
                .filter_map(Value::as_str)
                .map(|id| ClipId(id.to_string()))
                .collect();
            retakes_json(host, &clips)
        }
        other => Err(format!("unknown tool `{other}`")),
    }
}

/// Prises ratées (US-4.4) des clips visés : chaque faux départ (texte retiré, texte gardé) et les
/// commandes qui retirent les prises abandonnées, comme `get_silences`.
fn retakes_json(host: &dyn AgentHost, clips: &[ClipId]) -> Result<Value, String> {
    let project = host.project();
    let sequence = project.active().ok_or("no active sequence")?;
    let fillers = host.default_silence_params().hesitations;
    // Un calcul par média : les clips d'un même rush partagent son transcript.
    let mut by_media: std::collections::HashMap<String, Vec<crate::retakes::Retake>> =
        std::collections::HashMap::new();
    let targets = sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| clips.contains(&c.id));
    for clip in targets {
        let Some(media) = clip.media() else { continue };
        if by_media.contains_key(&media.0) {
            continue;
        }
        if let Some(transcript) = host.transcript(&media.0) {
            let found = crate::retakes::find_all(&transcript.words(), &fillers);
            by_media.insert(media.0.clone(), found);
        }
    }
    if by_media.is_empty() {
        return Err(format!(
            "the media of these clips is {NOT_TRANSCRIBED}: no words to compare."
        ));
    }
    let spans_for = |clip: &editor_core::model::Clip| {
        clip.media()
            .and_then(|m| by_media.get(&m.0))
            .map(|found| found.iter().map(|r| r.removed).collect())
            .unwrap_or_default()
    };
    let plan = crate::silences::plan(
        sequence,
        clips,
        &spans_for,
        crate::silences::CutMode::Ripple,
        &format!("take-{}", editor_core::ids::new_id()),
    );
    let fps = sequence.fps;
    let span = |s: &crate::silences::Span| {
        [
            seconds_to_frames(s.start, fps),
            seconds_to_frames(s.end, fps),
        ]
    };
    // `BTreeMap` : ordre stable d'une requête à l'autre (cache de prompt).
    let by_media: std::collections::BTreeMap<_, _> = by_media.into_iter().collect();
    let retakes: Vec<Value> = by_media
        .iter()
        .flat_map(|(media, found)| {
            found.iter().map(move |r| {
                json!({
                    "media": media,
                    "removed_media_f": span(&r.removed),
                    "removed_text": r.removed_text,
                    "kept_media_f": span(&r.kept),
                    "kept_text": r.kept_text,
                })
            })
        })
        .collect();
    // Ce qui reste à dire une fois les prises retirées, phrase par phrase, en images de la
    // séquence AVANT coupes (comme `cut_list`) : Bob y repère le hors-texte dit une seule fois
    // (échanges avec l'équipe, ratés isolés) et ajoute ces plages à ses coupes.
    let mut remaining: Vec<String> = Vec::new();
    for clip in sequence
        .tracks
        .iter()
        .flat_map(|t| t.clips.iter())
        .filter(|c| clips.contains(&c.id))
    {
        let Some(media) = clip.media() else { continue };
        let Some(transcript) = host.transcript(&media.0) else {
            continue;
        };
        let removed = by_media.get(&media.0).cloned().unwrap_or_default();
        let (from, to) = clip.material_range();
        let seconds = |f: Flicks| f.0 as f64 / editor_core::time::FLICKS_PER_SECOND as f64;
        let words: Vec<crate::transcript::Word> = transcript
            .words()
            .into_iter()
            .filter(|w| w.start >= seconds(from) && w.end <= seconds(to))
            .filter(|w| {
                !removed
                    .iter()
                    .any(|r| w.start >= r.removed.start && w.start < r.removed.end)
            })
            .collect();
        let frame = |s: f64| {
            let at = clip.timeline_start
                + clip.local_at_source(Flicks(
                    (s * editor_core::time::FLICKS_PER_SECOND as f64) as i64,
                ));
            at.to_frame_floor(fps)
        };
        let mut sentence: Vec<&crate::transcript::Word> = Vec::new();
        for (i, w) in words.iter().enumerate() {
            sentence.push(w);
            let pause = words.get(i + 1).is_some_and(|n| n.start - w.end > 0.8);
            if crate::transcript::ends_sentence(&w.text) || pause || i + 1 == words.len() {
                let text: Vec<&str> = sentence.iter().map(|w| w.text.trim()).collect();
                remaining.push(format!(
                    "[{}-{}] {}",
                    frame(sentence[0].start),
                    frame(w.end),
                    text.join(" ")
                ));
                sentence.clear();
            }
        }
    }
    Ok(json!({
        "retakes": retakes,
        "removed_f": seconds_to_frames(plan.removed_seconds, fps),
        "cut_list": cuts_by_clip(sequence, clips, &plan.cuts),
        "remaining": remaining,
    }))
}

/// Secondes (calcul des silences) → images, pour l'affichage au modèle seulement.
fn seconds_to_frames(seconds: f64, fps: Rational) -> i64 {
    (seconds * f64::from(fps.num) / f64::from(fps.den.max(1))).round() as i64
}

/// Les coupes d'un plan (silences, prises ratées) rangées par clip, au format `clips` de
/// `cut_list` : Bob les propose telles quelles avec `cut_list` au lieu de recopier des
/// commandes en flicks (la sortie coûte 5 fois l'entrée). Les coupes du plan sont déjà sur des
/// images entières.
fn cuts_by_clip(sequence: &Sequence, targets: &[ClipId], cuts: &[TimelineCut]) -> Value {
    let fps = sequence.fps;
    let mut entries: Vec<(ClipId, Vec<[i64; 2]>)> = Vec::new();
    for cut in cuts {
        let owner = sequence
            .tracks
            .iter()
            .flat_map(|t| t.clips.iter())
            .filter(|c| targets.contains(&c.id))
            .find(|c| c.timeline_start <= cut.start && cut.end <= c.end());
        let Some(owner) = owner else { continue };
        let range = [
            cut.start.to_frame_nearest(fps),
            cut.end.to_frame_nearest(fps),
        ];
        match entries.iter_mut().find(|(id, _)| *id == owner.id) {
            Some((_, ranges)) => ranges.push(range),
            None => entries.push((owner.id.clone(), vec![range])),
        }
    }
    entries
        .iter()
        .map(|(id, ranges)| json!({"clip": id, "remove": ranges}))
        .collect()
}

/// Ce que le modèle envoie à `propose_transaction`.
#[derive(Deserialize)]
struct Proposed {
    label: String,
    /// Décodées une par une (`commands::decode`) : l'erreur cite la commande fautive.
    commands: Vec<Value>,
}

/// Une transaction proposée et validée en dry-run.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct ValidProposal {
    pub transaction: Transaction,
    pub diff: PreviewDiff,
    /// Corrections faites par `layering::fix`, dites à Bob (jamais envoyées à l'interface).
    #[serde(skip)]
    pub notes: Vec<String>,
}

/// Ajoute les corrections de pistes au texte rendu à Bob.
fn with_notes(text: String, valid: &ValidProposal) -> String {
    if valid.notes.is_empty() {
        text
    } else {
        format!("{text}\nTracks fixed by Bobine: {}", valid.notes.join(" "))
    }
}

/// Décode et valide une proposition sur une copie du projet. `Err` : message pour le modèle.
pub fn validate_proposal(project: &Project, input: &Value) -> Result<ValidProposal, String> {
    let proposed: Proposed = serde_json::from_value(input.clone())
        .map_err(|e| format!("invalid transaction JSON: {e}"))?;
    if proposed.commands.is_empty() {
        return Err("the transaction has no command".into());
    }
    let commands = commands::decode(&proposed.commands, queries::agent_fps(project))?;
    // Deuxième barrière, sur les commandes décodées : l'agent ne lit aucun fichier
    // (`commands::FORBIDDEN`).
    if let Some(c) = commands.iter().find(|c| {
        matches!(
            c,
            Command::ImportMedia(_)
                | Command::SetMediaInfo(_)
                | Command::ImportFonts(_)
                | Command::SetMediaVector(_)
                | Command::SetSvgLayer(_)
                | Command::SetMediaComposition(_)
                | Command::SetEffectLut(_)
                | Command::RelinkMedia(_)
        )
    }) {
        return Err(format!("command not allowed for the assistant: {c:?}"));
    }
    validate_commands(project, proposed.label.trim(), commands)
}

/// Valide des commandes déjà décodées sur une copie du projet. Chemin des outils construits par
/// Rust (dont `place_sound`, seul à émettre un `ImportMedia`, pour un fichier de la banque).
fn validate_commands(
    project: &Project,
    label: &str,
    commands: Vec<Command>,
) -> Result<ValidProposal, String> {
    // Un clip graphique ajouté ne reste jamais caché sous une vidéo (0.6.3).
    let (commands, notes) = layering::fix(project, commands)?;
    let transaction = Transaction {
        label: label.to_string(),
        origin: Origin::Ai,
        commands,
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the transaction was rejected: {e}"))?;
    Ok(ValidProposal {
        diff: diff(project, &applied.project),
        transaction,
        notes,
    })
}

/// `cut_list` : construit la transaction de coupes (`cut_list::build`) puis la valide comme une
/// proposition écrite. Renvoie aussi le texte pour le modèle (coupes, images retirées).
pub fn propose_cuts(
    project: &Project,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    propose_cuts_on_words(project, input, id_prefix, &|_| None)
}

/// `captions` de `cut_list` et `assemble` : `true` (look par défaut) ou les champs de look
/// d'`add_captions` ; `None` : pas de sous-titres.
fn captions_request(input: &Value) -> Option<Value> {
    match input.get("captions") {
        Some(Value::Bool(true)) => Some(json!({})),
        Some(look @ Value::Object(_)) => Some(look.clone()),
        _ => None,
    }
}

/// Comme `propose_cuts`, avec les mots des médias transcrits : un bord de coupe qui tombe dans
/// un mot est recalé sur le bord de ce mot (ce que font Bob et le MCP).
pub fn propose_cuts_on_words(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, mut commands, moved) = cut_list::build(sequence, input, id_prefix, words)?;
    let mut text = cut_list::summary(sequence, &commands);
    if moved > 0 {
        text +=
            &format!(" {moved} cut edge(s) fell inside a word and were moved to its nearest edge.");
    }
    // Sous-titres demandés avec l'extrait : calculés sur la séquence APRÈS les coupes et les
    // `commands` (9:16 compris), pour suivre exactement ce qui reste.
    if let Some(look) = captions_request(input) {
        let cut = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
        let after = apply_transaction(project, &cut.transaction)
            .map_err(|e| e.to_string())?
            .project;
        let shortened = after.active().ok_or("no active sequence")?;
        let captions = captions::build(shortened, &look, id_prefix, words)?;
        text += &format!(
            " {} caption(s) added on the words.",
            captions::count(&captions)
        );
        commands.extend(captions);
    }
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// Un `cut_list` qui réduit une vidéo transcrite à un EXTRAIT (moins de la moitié, court) est
/// refusé : ses bords tombent sur des mots, pas sur des phrases (banc du 2026-12-01 : clip qui
/// finit sur « Personne ne marque deux »). `assemble` fait l'extrait juste : phrases entières,
/// sans blancs ni prises ratées.
fn refuse_extract_cuts(
    project: &Project,
    input: &Value,
    valid: ValidProposal,
    text: String,
) -> Result<(ValidProposal, String), String> {
    let (before, after) = (valid.diff.duration_before, valid.diff.duration_after);
    // Un seul média coupé : `assemble` sait faire. Plusieurs (jeu et facecam synchronisés) : non.
    let mut media: Vec<String> = Vec::new();
    if let (Some(seq), Some(list)) = (
        project.active(),
        input.get("clips").and_then(Value::as_array),
    ) {
        for item in list {
            let id = item.get("clip").and_then(Value::as_str).unwrap_or_default();
            let found = seq
                .tracks
                .iter()
                .flat_map(|t| t.clips.iter())
                .find(|c| c.id.0 == id);
            if let Some(m) = found.and_then(|c| c.media())
                && !media.contains(&m.0)
            {
                media.push(m.0.clone());
            }
        }
    }
    if media.len() == 1 && short_format::is_extract(before, after) && after.0 * 2 < before.0 {
        return Err(format!(
            "this `{CUT_LIST}` keeps only an extract ({} of {}): use `{ASSEMBLE}` with the passages \
            to keep instead (whole sentences, no blanks, no failed takes, 9:16 and captions with a \
            short-video skill)",
            review::clock(after),
            review::clock(before)
        ));
    }
    Ok((valid, text))
}

/// `keep_lines` (Bob v2) : monter par les lignes du dossier, à travers plusieurs rushes.
pub const KEEP_LINES: &str = "keep_lines";

fn keep_lines_definition() -> ToolDef {
    ToolDef {
        name: KEEP_LINES.into(),
        description: "Edit by line ids of `get_dossier` (any rushes, in the order given): Bobine \
            assembles whole lines without blanks, with soft joins. `place`: new_sequence \
            (default), sequences (one per line), start. Same `captions`, `max_s`, `commands` as \
            `assemble`."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "label": {"type": "string"},
                "lines": {"type": "array", "items": {"type": "string"}},
                "place": {"type": "string", "enum": ["new_sequence", "sequences", "start"]},
                "captions": {},
                "max_s": {"type": "number"},
                "commands": {"type": "array", "items": {"type": "object"}}
            },
            "required": ["label", "lines"]
        }),
    }
}

/// L'entrée de `keep_lines` devient celle d'`assemble` : chaque ligne du dossier, un passage
/// `{media, from, to}` en images de la séquence active.
fn lines_to_passages(host: &dyn AgentHost, input: &Value) -> Result<Value, String> {
    let ids = input
        .get("lines")
        .and_then(Value::as_array)
        .filter(|l| !l.is_empty())
        .ok_or("missing non-empty array `lines` (ids from `get_dossier`)")?;
    let project = host.project();
    let fps = project.active().ok_or("no active sequence")?.fps;
    let frame = |s: f64| {
        Flicks((s * editor_core::time::FLICKS_PER_SECOND as f64).round() as i64)
            .to_frame_nearest(fps)
    };
    let mut dossiers: std::collections::HashMap<String, crate::dossier::Dossier> =
        std::collections::HashMap::new();
    let mut passages = Vec::new();
    for id in ids {
        let id = id.as_str().ok_or("`lines` holds line ids (strings)")?;
        let (media, _) = id
            .rsplit_once('#')
            .ok_or_else(|| format!("`{id}` is not a line id (`<media>#<n>`)"))?;
        if !dossiers.contains_key(media) {
            dossiers.insert(media.to_string(), crate::dossier::get_or_make(host, media)?);
        }
        let line = dossiers[media]
            .lines
            .iter()
            .find(|l| l.id == id)
            .ok_or_else(|| format!("unknown line `{id}`"))?;
        // Rien n'est monté sans preuve : une ligne que le transcript n'a pas confirmée a des instants
        // du modèle vidéo, qui dérivent.
        if !line.proven {
            return Err(format!(
                "line `{id}` is unverified (not found in the transcript, its times may drift): \
                pick a verified line saying the same thing"
            ));
        }
        // Les mêmes marges qu'`assemble` autour des mots de la ligne, fin recalculée sur le
        // transcript (un dossier ancien gardait une fin allongée : 0,5 s de blanc à chaque raccord,
        // essai 13 du 2026-12-03), jamais jusqu'au mot suivant.
        let words = host
            .transcript(media)
            .map(|t| t.words())
            .unwrap_or_default();
        let last = words
            .iter()
            .rposition(|w| w.start < line.end - 0.05 && w.end > line.start);
        let end = last.map_or(line.end, |i| {
            let next = words.get(i + 1).map_or(f64::MAX, |w| w.start);
            (crate::assemble::said_end(&words, i) + crate::assemble::TAIL_S).min(next)
        });
        passages.push(json!({"media": media,
            "from": frame((line.start - crate::assemble::LEAD_S).max(0.0)),
            "to": frame(end), "exact": true}));
    }
    let mut out = input.clone();
    if let Some(map) = out.as_object_mut() {
        map.remove("lines");
        map.insert("passages".into(), json!(passages));
        map.entry("place").or_insert(json!("new_sequence"));
    }
    Ok(out)
}
/// Relecture vidéo du brouillon (Bob v2) : le modèle vidéo regarde et écoute l'export du projet
/// et note chaque action de la grille (`review::ACTIONS`). Vide sans modèle vidéo (mode local).
fn video_review(host: &dyn AgentHost, request: &str, after: &Project) -> String {
    let Some(duration) = after.active().map(|s| s.duration()) else {
        return String::new();
    };
    let ask = crate::video::VideoAsk {
        source: crate::video::VideoSource::Render {
            project: Box::new(after.clone()),
            from: Flicks::ZERO,
            to: duration,
        },
        prompt: review::video_review_prompt(request),
        schema: review::video_review_schema(),
        fps: 2.0,
    };
    match host.ask_video(&ask) {
        Ok(answer) => review::describe_video_review(&answer.json, after) + "\n",
        Err(_) => String::new(),
    }
}

/// `assemble` : passages d'un média recalés sur des phrases entières et montés bout à bout
/// (`assemble::build`), sous-titrés si demandé, validés comme une proposition écrite.
pub fn propose_assembly(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    propose_assembly_voiced(project, input, id_prefix, words, &|_| None)
}

/// `propose_assembly`, coupé sur la voix réelle quand l'hôte la mesure (`AgentHost::loudness`).
pub fn propose_assembly_voiced(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
    voice: &assemble::VoiceOf<'_>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, built, mut text) =
        assemble::build_voiced(sequence, input, id_prefix, words, voice)?;
    let Some(look) = captions_request(input) else {
        let valid = validate_proposal(project, &json!({"label": label, "commands": built}))?;
        return Ok((valid, text));
    };
    // Une part par séquence créée (`place: sequences`), sinon une seule : les sous-titres de
    // chaque part se posent sur SA séquence, active juste après ses commandes.
    let mut parts: Vec<Vec<Value>> = Vec::new();
    for command in built {
        if command["type"] == "CreateSequence" || parts.is_empty() {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(command);
        }
    }
    let several = parts.len() > 1;
    let mut commands: Vec<Value> = Vec::new();
    let mut count = 0;
    for (n, part) in parts.into_iter().enumerate() {
        commands.extend(part.iter().cloned());
        let placed = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
        let after = apply_transaction(project, &placed.transaction)
            .map_err(|e| e.to_string())?
            .project;
        let active = after.active().ok_or("no active sequence")?;
        // Seulement sur les passages montés (début de la séquence), pas sur la vidéo qui suit.
        let length: i64 = part
            .iter()
            .filter(|c| c["type"] == "AddClip")
            .map(|c| {
                Flicks(c["duration"].as_i64().unwrap_or_default()).to_frame_nearest(active.fps)
            })
            .sum();
        let mut look = look.clone();
        look["start_f"] = json!(0);
        look["end_f"] = json!(length);
        let prefix = if several {
            format!("{id_prefix}-{n}")
        } else {
            id_prefix.to_string()
        };
        let captions = captions::build(active, &look, &prefix, words)?;
        count += captions::count(&captions);
        commands.extend(captions);
    }
    text += &format!("\n{count} caption(s) added on the words.");
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// Construit une proposition depuis l'entrée d'un outil (`propose_short`).
pub type Builder<'a> = dyn Fn(&Value) -> Result<(ValidProposal, String), String> + 'a;

/// `assemble` ou `cut_list` avec le format des vidéos courtes des skills cochés (`short_format`) :
/// un extrait sort en 9:16, recadré sur le visage et sous-titré, sauf si Bob a écrit le contraire.
/// `always` : `assemble` en nouvelle(s) séquence(s), toujours un extrait ; sinon (`cut_list`),
/// seulement si le résultat est court. `build` construit la proposition depuis une entrée.
pub fn propose_short(
    host: &dyn AgentHost,
    input: &Value,
    format: Option<&ShortFormat>,
    always: bool,
    build: &Builder<'_>,
) -> Result<(ValidProposal, String), String> {
    let Some(format) = format else {
        // Sans skill de format court, un montage que Bob sort en 9:16 depuis des plans
        // horizontaux suit aussi les visages (essai 12 du 2026-12-03 : recadrage centré, sujet
        // coupé ; seul le skill TikTok recadrait).
        let (valid, text) = build(input)?;
        let (valid, note) = with_reframe_untouched(host, &host.project(), valid)?;
        return Ok((valid, text + &note));
    };
    if !always {
        let (first, text) = build(input)?;
        if !short_format::is_extract(first.diff.duration_before, first.diff.duration_after) {
            return Ok((first, text));
        }
    }
    let project = host.project();
    let horizontal = project.active().is_some_and(|s| s.width > s.height);
    let completed = short_format::complete(input, format, horizontal);
    let (valid, mut text) = build(&completed)?;
    if !format.vertical {
        return Ok((valid, text));
    }
    let (valid, note) = with_reframe(host, &project, valid)?;
    text += &note;
    Ok((valid, text))
}

/// Ajoute à chaque séquence que la proposition laisse active (une par `CreateSequence`, sinon
/// la séquence active) les commandes de `step`, calculées sur le projet juste après ses
/// commandes. `step(projet, n° de la part)`.
fn per_sequence(
    project: &Project,
    valid: ValidProposal,
    step: &mut dyn FnMut(&Project, usize) -> Vec<Value>,
) -> Result<ValidProposal, String> {
    let label = valid.transaction.label.clone();
    let all: Vec<Value> = valid
        .transaction
        .commands
        .iter()
        .map(|c| serde_json::to_value(c).map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    // Une part par séquence créée (ou une seule part).
    let mut parts: Vec<Vec<Value>> = Vec::new();
    for command in all {
        if command["type"] == "CreateSequence" || parts.is_empty() {
            parts.push(Vec::new());
        }
        if let Some(part) = parts.last_mut() {
            part.push(command);
        }
    }
    let mut commands: Vec<Value> = Vec::new();
    for (n, part) in parts.into_iter().enumerate() {
        commands.extend(part);
        let placed = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
        let after = apply_transaction(project, &placed.transaction)
            .map_err(|e| e.to_string())?
            .project;
        commands.extend(step(&after, n));
    }
    validate_proposal(project, &json!({"label": label, "commands": commands}))
}

/// `cut_list` ou `assemble` : micro-fondus son de `frames` images à chaque raccord
/// (`joins::fades`) de chaque séquence montée.
pub fn with_soft_joins(
    project: &Project,
    proposed: Result<(ValidProposal, String), String>,
    frames: i64,
) -> Result<(ValidProposal, String), String> {
    let (valid, text) = proposed?;
    let valid = per_sequence(project, valid, &mut |after, _| {
        crate::joins::fades(after, frames)
    })?;
    Ok((valid, text))
}

/// Ajoute le recadrage sur le visage (`layout.reframe`) de chaque séquence verticale que la
/// proposition laisse active, juste après ses commandes. Sans visage mesuré, le cadrage reste
/// centré et Bob le sait.
fn with_reframe(
    host: &dyn AgentHost,
    project: &Project,
    valid: ValidProposal,
) -> Result<(ValidProposal, String), String> {
    let mut notes = Vec::new();
    let valid = per_sequence(project, valid, &mut |after, n| {
        reframe_step(host, after, n, false).unwrap_or_else(|e| {
            notes.push(e);
            Vec::new()
        })
    })?;
    let note = if notes.is_empty() {
        " Short-video skill: made 9:16 (1080x1920), each clip follows the face of whoever speaks, \
        captions in the style's look."
            .to_string()
    } else {
        format!(
            " Short-video skill: made 9:16 with captions; reframing left centered where it \
            failed ({}).",
            notes.join("; ")
        )
    };
    Ok((valid, note))
}

/// Clip posé au centre, agrandi ou non, sans animation ni recadrage : Bob ne l'a pas cadré
/// lui-même (un edit de photos « en plein cadre » est une échelle fixe centrée).
fn untouched(clip: &editor_core::model::Clip) -> bool {
    use editor_core::model::Animatable;
    let t = &clip.props.transform;
    let default = editor_core::model::Transform::default();
    matches!(t.position, Animatable::Static(p) if p.x == 0.0 && p.y == 0.0)
        && matches!(t.scale, Animatable::Static(_))
        && t.scale_xy == default.scale_xy
        && t.rotation == default.rotation
        && clip.props.crop == editor_core::crop::Crop::default()
}

/// Proposition écrite par Bob : une séquence verticale qui garde des images horizontales posées
/// telles quelles (photos d'un edit, rushs 16:9) les recadre sur les visages, plutôt qu'au centre
/// (banc 0.8.3 : un ciel seul, un visage coupé en deux). Un clip que Bob a cadré n'est pas touché ;
/// sans visage trouvé, il reste centré et Bob le sait.
fn with_reframe_untouched(
    host: &dyn AgentHost,
    project: &Project,
    valid: ValidProposal,
) -> Result<(ValidProposal, String), String> {
    let mut notes = Vec::new();
    let mut done = false;
    let original = valid.clone();
    let mut reframed = per_sequence(project, valid, &mut |after, n| {
        let commands = reframe_step(host, after, n, true).unwrap_or_else(|e| {
            notes.push(e);
            Vec::new()
        });
        done |= !commands.is_empty();
        commands
    })?;
    // Rien ajouté : la proposition telle quelle (ses notes de validation comprises).
    if !done {
        reframed = original;
    } else {
        reframed.notes = original.notes;
    }
    let valid = reframed;
    let note = match (done, notes.is_empty()) {
        (false, true) => String::new(),
        (true, true) => " Horizontal pictures left as placed in the 9:16 sequence now follow \
            their faces."
            .to_string(),
        (_, false) => format!(
            " Reframing left centered where it failed ({}).",
            notes.join("; ")
        ),
    };
    Ok((valid, note))
}

/// Le recadrage de la séquence active de `after` si elle est verticale : ses clips vidéo d'un
/// média horizontal (pas les sous-titres ni les titres). `Err` : la raison, pour Bob.
fn reframe_step(
    host: &dyn AgentHost,
    after: &Project,
    n: usize,
    only_untouched: bool,
) -> Result<Vec<Value>, String> {
    let Some(sequence) = after.active().filter(|s| s.height > s.width) else {
        return Ok(Vec::new());
    };
    let clips: Vec<String> = sequence
        .tracks
        .iter()
        .filter(|t| t.kind == editor_core::model::TrackKind::Video)
        .flat_map(|t| t.clips.iter())
        .filter(|c| !only_untouched || untouched(c))
        .filter(|c| {
            c.media()
                .and_then(|m| after.asset(m))
                .and_then(|a| a.info.as_ref())
                .is_some_and(|i| i.width > i.height)
        })
        .map(|c| c.id.0.clone())
        .collect();
    if clips.is_empty() {
        return Ok(Vec::new());
    }
    let ask = json!({"preset": "layout.reframe", "clips": clips});
    presets::build_seen(
        after,
        &ask,
        "",
        Flicks::ZERO,
        &|media, range| host.faces(media, range),
        &|media| host.signals(media).map(|s| s.levels),
    )
    .map(|(_, commands, _)| commands)
    .map_err(|e| format!("part {}: {e}", n + 1))
}

/// `apply_preset` (0.6-E) : keyframes, caméra ou groupe d'un préréglage construits en Rust
/// (`presets::build`, mêmes calculs que l'interface), validés comme une proposition écrite.
pub fn propose_preset(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
) -> Result<(ValidProposal, String), String> {
    propose_preset_seen(
        project,
        input,
        id_prefix,
        playhead,
        &|_, _| Err("faces are not measured here".into()),
        &|_| None,
    )
}

/// `propose_preset` avec les visages mesurés par l'hôte (`layout.reframe`).
pub fn propose_preset_seen(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
    faces: &crate::faces::FacesOf<'_>,
    levels: &dyn Fn(&str) -> Option<Vec<f32>>,
) -> Result<(ValidProposal, String), String> {
    let (label, commands, text) =
        presets::build_seen(project, input, id_prefix, playhead, faces, levels)?;
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `cut_to_speaker` : coupes de caméra sur les tours de parole mesurés (`speakers::build`),
/// validées comme une proposition écrite. `signals(média)` : les signaux mesurés du média.
pub fn propose_speaker_cuts(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    signals: &dyn Fn(&str) -> Option<Signals>,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let (label, commands, turns) = speakers::build(
        sequence,
        input,
        id_prefix,
        &|media| signals(media).map(|s| s.levels),
        words,
    )?;
    let text = speakers::summary(&turns, &commands);
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// `place_sound` : bruitages de la banque posés au temps près. `file` : l'hôte extrait le son de
/// la banque et rend (chemin, empreinte).
pub fn propose_sound(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    file: &dyn Fn(&editor_sounds::Sound) -> Result<SoundFile, String>,
) -> Result<(ValidProposal, String), String> {
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Bruitages");
    let (commands, text) = sfx::build(project, input, id_prefix, file)?;
    let valid = validate_commands(project, label.trim(), commands)?;
    Ok((valid, text))
}

/// `add_accents` : zooms d'impact et bruitages sur les moments forts. Moments = dossiers DÉJÀ
/// faits (jamais un visionnage payé ici) et pics sonores mesurés de chaque média de la séquence.
pub fn propose_accents(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let project = host.project();
    let seq = project.active().ok_or("no active sequence")?;
    let mut media: Vec<String> = Vec::new();
    for c in seq.tracks.iter().flat_map(|t| t.clips.iter()) {
        if let Some(m) = c.media()
            && !media.contains(&m.0)
        {
            media.push(m.0.clone());
        }
    }
    let mut moments = Vec::new();
    for m in &media {
        if let Some(d) = host
            .note(m, crate::dossier::NOTE_KEY)
            .and_then(|t| serde_json::from_str::<crate::dossier::Dossier>(&t).ok())
        {
            moments.extend(d.moments.iter().map(|x| accents::MediaMoment {
                media: m.clone(),
                // Le zoom part juste après le début du moment (le rire, la phrase forte).
                at: x.start + 0.1,
                strength: x.strength,
                kind: x.kind.clone(),
            }));
        }
        if let Some(s) = host.signals(m) {
            moments.extend(
                signals::loud_moments(&s.loudness, 12)
                    .into_iter()
                    .map(|(at, db)| accents::MediaMoment {
                        media: m.clone(),
                        at: at as f64,
                        strength: if db >= 6.0 { 4 } else { 3 },
                        kind: "loud".into(),
                    }),
            );
        }
    }
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Accents");
    let on_timeline = accents::on_timeline(&project, &moments);
    let (commands, text) = accents::build(&project, input, id_prefix, &on_timeline, &|sound| {
        host.sound_file(sound)
    })?;
    let valid = validate_commands(&project, label.trim(), commands)?;
    Ok((valid, text))
}

/// `draw` : le SVG de Bob converti en formes et textes natifs dans un groupe (`draw::build`),
/// animé par un préréglage d'entrée si `animate`, validé comme une proposition écrite (la
/// barrière de `validate_proposal` s'applique : rien n'est importé).
pub fn propose_drawing(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    playhead: Flicks,
) -> Result<(ValidProposal, String), String> {
    let built = draw::build(project, input, id_prefix, playhead)?;
    let (commands, text) = match input.get("animate").and_then(Value::as_str) {
        None => (built.commands, built.text),
        Some(preset) => {
            let entry = presets::animation_presets()
                .iter()
                .any(|p| p.id == preset && p.kind == "entry");
            if !entry && preset != "draw" {
                return Err(format!(
                    "`animate`: `{preset}` is not an entry preset (`pop_in`, `fade_in`…) nor `draw`"
                ));
            }
            // Le préréglage se calcule sur le groupe une fois posé (`commands` d'abord).
            let ask = json!({"preset": preset, "label": built.label, "clips": [built.group],
                "commands": built.commands});
            let (_, commands, animated) =
                presets::build(project, &ask, &format!("{id_prefix}-anim"), playhead)?;
            (commands, format!("{} {animated}", built.text))
        }
    };
    let valid = validate_proposal(
        project,
        &json!({"label": built.label, "commands": commands}),
    )?;
    Ok((valid, text))
}

/// `use_media` : un résultat de `find_media` (par son id, jamais une URL écrite par Bob)
/// téléchargé par l'hôte, puis importé et posé par des commandes construites ici, validées hors
/// de la barrière de `validate_proposal` (qui refuse toujours l'`ImportMedia` de Bob).
pub fn propose_found(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let id = input
        .get("id")
        .and_then(Value::as_str)
        .ok_or("`id` (a find_media result) is required")?;
    let item = found::recall(id)
        .ok_or_else(|| format!("unknown result `{id}`: call `{FIND_MEDIA}` first"))?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Média trouvé");
    let fetched = host.fetch_found(&item)?;
    let project = host.project();
    let (commands, text) = found::build(&project, input, id_prefix, &item, &fetched)?;
    let valid = validate_commands(&project, label.trim(), commands)?;
    Ok((valid, text))
}

/// `use_media` de Bob : télécharge un résultat de `find_media` et le met EN ATTENTE
/// (`staged.rs`) ; Bob le monte dans sa proposition comme tout média, son import est ajouté en
/// tête de la proposition rendue. Ne propose rien : la demande continue.
fn stage_found(staged: &crate::staged::Staged, input: &Value) -> Result<ToolOutput, String> {
    let id = input
        .get("id")
        .and_then(Value::as_str)
        .ok_or("`id` (a find_media result) is required")?;
    let item = found::recall(id)
        .ok_or_else(|| format!("unknown result `{id}`: call `{FIND_MEDIA}` first"))?;
    let fetched = staged.fetch_found(&item)?;
    let media = editor_core::ids::MediaId::new(format!("{}{}", found::MEDIA_PREFIX, item.id));
    staged.stage(
        media.clone(),
        vec![
            Command::ImportMedia(editor_core::command::ImportMedia {
                assets: vec![editor_core::command::ImportedAsset {
                    id: media.clone(),
                    path: fetched.path.clone(),
                    fingerprint: fetched.fingerprint.clone(),
                }],
            }),
            Command::SetMediaInfo(editor_core::command::SetMediaInfo {
                media: media.clone(),
                info: fetched.info.clone(),
            }),
        ],
    );
    let project = staged.project();
    let fps = project
        .active()
        .map(|s| s.fps)
        .ok_or("no active sequence")?;
    let info = &fetched.info;
    let length = if info.kind == editor_core::model::MediaKind::Image {
        "still image".to_string()
    } else {
        format!("{} frames", info.duration.to_frame_floor(fps))
    };
    Ok(ToolOutput {
        text: format!(
            "Downloaded: media `{media}` ({:?}, {}x{}, {length}). Use it in your proposal like any \
            media (a picture goes on a video track above the edit). Credit: {}",
            info.kind,
            info.width,
            info.height,
            item.credit()
        ),
        images: Vec::new(),
    })
}

/// `apply_preset` qui choisit le chemin : `brand.*` pose le kit de marque (`propose_brand`), le
/// reste passe par `propose_preset_seen` (visages de l'hôte pour `layout.reframe`). Le MÊME
/// aiguillage pour Bob et le MCP.
pub fn propose_any_preset(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let preset = input.get("preset").and_then(Value::as_str).unwrap_or("");
    if preset == "track" {
        return propose_track(host, input, id_prefix);
    }
    if preset == "svg.decompose" {
        return propose_svg_decompose(host, input);
    }
    match preset.strip_prefix("brand.") {
        Some(part) => {
            let kit = host
                .brand_kit()
                .ok_or("no brand kit: the user sets one in Settings > Brand (nothing to apply)")?;
            propose_brand(&host.project(), input, &kit, part, id_prefix)
        }
        None => propose_preset_seen(
            &host.project(),
            input,
            id_prefix,
            host.ui_context().playhead,
            &|media, range| host.faces(media, range),
            &|media| host.signals(media).map(|s| s.levels),
        ),
    }
}

/// `apply_preset` `svg.decompose` : le clip SVG `clips[0]` devient un clip par calque sous un
/// nul. Commandes construites par l'hôte depuis le fichier (`SetSvgLayer` reste interdite à Bob) :
/// validées sur la copie du projet par `validate_commands`, hors de `validate_proposal`.
pub fn propose_svg_decompose(
    host: &dyn AgentHost,
    input: &Value,
) -> Result<(ValidProposal, String), String> {
    let project = host.project();
    let clip = input
        .get("clips")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(Value::as_str)
        .ok_or("`clips`: name the SVG clip to split into layers")?;
    let commands = host.decompose_svg(&project, &ClipId(clip.into()))?;
    let layers = commands
        .iter()
        .filter(|c| matches!(c, Command::SetSvgLayer(_)))
        .count();
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Décomposer en calques")
        .trim()
        .to_string();
    let valid = validate_commands(&project, &label, commands)?;
    Ok((
        valid,
        format!(
            "Valid. Shown to the user as a preview: `svg.decompose`, {layers} layer(s) under a null."
        ),
    ))
}

/// `apply_preset` `track` : la zone `layout.region` (`[x, y, w, h]` en fractions du cadre de la
/// séquence) du clip `clips[0]` à l'image `at_f[0]` (défaut : tête de lecture) est suivie par
/// l'hôte (`AgentHost::track_region`), puis devient un objet nul animé (`track_null::build`).
pub fn propose_track(
    host: &dyn AgentHost,
    input: &Value,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let project = host.project();
    let sequence = project.active().ok_or("no active sequence")?;
    let clip_id = input
        .get("clips")
        .and_then(Value::as_array)
        .and_then(|c| c.first())
        .and_then(Value::as_str)
        .ok_or("`clips`: name the video clip to track in")?;
    let clip = editor_core::parenting::find_clip(sequence, &ClipId(clip_id.into()))
        .ok_or_else(|| format!("no clip `{clip_id}` in the active sequence"))?;
    let at = input
        .get("at_f")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(Value::as_i64)
        .map(|f| Flicks::from_frame(f, sequence.fps))
        .unwrap_or(host.ui_context().playhead);
    let region = track_region_of(input)?;
    let request = crate::track_null::request(&project, sequence, clip, at, region)?;
    let media = clip.media().ok_or("only a video can be tracked")?;
    let track = host.track_region(&media.0, &request)?;
    let (commands, summary) =
        crate::track_null::build(&project, sequence, clip, &track, at, id_prefix)?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Suivi");
    let valid = validate_proposal(&project, &json!({"label": label, "commands": commands}))?;
    let fps = sequence.fps;
    let text = format!(
        "Valid. Shown to the user as a preview: null `{}` follows the region from frame {} to {} \
        (before: {}; after: {}). Attach layers to it with SetParent, a mask with SetMaskParent.",
        summary.null,
        summary.start.to_frame_floor(fps),
        summary.end.to_frame_floor(fps),
        crate::track_null::end_text(summary.before),
        crate::track_null::end_text(summary.after),
    );
    Ok((valid, text))
}

/// `layout.region` : `[x, y, w, h]`, coin haut gauche et taille en fractions du cadre.
fn track_region_of(input: &Value) -> Result<crate::track::Region, String> {
    let numbers: Vec<f64> = input
        .get("layout")
        .and_then(|l| l.get("region"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_f64).collect())
        .unwrap_or_default();
    let [x, y, w, h] = numbers[..] else {
        return Err("`layout.region`: [x, y, w, h] of the region, fractions of the frame".into());
    };
    if !(w > 0.0 && h > 0.0 && w <= 1.0 && h <= 1.0) {
        return Err("`layout.region`: w and h are fractions of the frame (0 to 1)".into());
    }
    Ok(crate::track::Region {
        x: x + w / 2.0,
        y: y + h / 2.0,
        w,
        h,
    })
}

/// `apply_preset` `brand.<part>` : le kit de marque construit en Rust (`brand::build`). Les
/// commandes sûres (import du logo DU KIT, style des pistes de sous-titres) sont appliquées
/// d'abord, hors de la barrière « Bob n'importe rien » ; le reste est validé comme une
/// proposition écrite sur ce projet-là. `commands` de l'entrée est ignoré ici.
pub fn propose_brand(
    project: &Project,
    input: &Value,
    kit: &editor_core::brand::BrandKit,
    part: &str,
    id_prefix: &str,
) -> Result<(ValidProposal, String), String> {
    let plan = crate::brand::build(project, kit, part, id_prefix)?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Kit de marque")
        .trim()
        .to_string();
    // Construites ici depuis le kit, sans rien de Bob : lues directement, hors de la liste des
    // commandes interdites de `commands::decode`.
    let trusted = plan
        .trusted
        .iter()
        .map(|c| serde_json::from_value::<Command>(c.clone()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| format!("brand kit command: {e}"))?;
    let base = if trusted.is_empty() {
        project.clone()
    } else {
        apply_transaction(
            project,
            &Transaction {
                label: label.clone(),
                origin: Origin::Ai,
                commands: trusted.clone(),
            },
        )
        .map_err(|e| format!("the brand kit was rejected: {e}"))?
        .project
    };
    let (rest, notes) = if plan.commands.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        let valid = validate_proposal(&base, &json!({"label": label, "commands": plan.commands}))?;
        (valid.transaction.commands, valid.notes)
    };
    let transaction = Transaction {
        label,
        origin: Origin::Ai,
        commands: [trusted, rest].concat(),
    };
    let applied = apply_transaction(project, &transaction)
        .map_err(|e| format!("the brand kit was rejected: {e}"))?;
    let text = format!(
        "Valid. Shown to the user as a preview: brand kit {}.",
        plan.done.join(", ")
    );
    Ok((
        ValidProposal {
            diff: diff(project, &applied.project),
            transaction,
            notes,
        },
        text,
    ))
}

/// `add_captions` sans `look` : celui du kit de marque, s'il en a un.
pub fn with_brand_look(input: &Value, kit: Option<&editor_core::brand::BrandKit>) -> Value {
    let mut input = input.clone();
    if input.get("look").is_none()
        && let Some(look) = kit.and_then(|k| k.captions_look.clone())
        && let Some(object) = input.as_object_mut()
    {
        object.insert("look".into(), json!(look));
    }
    input
}

/// `add_captions` : sous-titres calés sur les mots de la séquence active, validés comme une
/// proposition écrite.
pub fn propose_captions(
    project: &Project,
    input: &Value,
    id_prefix: &str,
    words: &dyn Fn(&str) -> Option<Vec<crate::transcript::Word>>,
) -> Result<(ValidProposal, String), String> {
    let sequence = project.active().ok_or("no active sequence")?;
    let label = input
        .get("label")
        .and_then(Value::as_str)
        .unwrap_or("Sous-titres");
    let commands = captions::build(sequence, input, id_prefix, words)?;
    let text = format!(
        "Valid. Shown to the user as a preview: {} caption(s) on the spoken words.",
        captions::count(&commands)
    );
    let valid = validate_proposal(project, &json!({"label": label, "commands": commands}))?;
    Ok((valid, text))
}

/// Le prompt système (en anglais, knowledge/06). `language` : langue de l'interface.
/// Bob v1 (2026-12-03, décision de l'utilisateur) : dérush, habillage de la sélection et
/// réponses aux questions, rien d'autre ; il le dit quand on lui demande un montage complet.
pub fn system_prompt(language: &str) -> String {
    let language = if language.starts_with("fr") {
        "French"
    } else {
        "English"
    };
    let derush = bob_tools::DERUSH;
    let selection = bob_tools::MAKE_SELECTION;
    let style = bob_tools::STYLE_SELECTION;
    format!(
        "You are Bob, the assistant of Bobine, a video editor. In this version you do three \
things, and only these:
1. Derush: `{derush}` reads the user's rushes of any kind (speech, podcast, gameplay, wedding, \
vlog, sport), splits them into moments, groups the takes of a same moment and marks each one kept, \
to review or rejected, with a short reason. Nothing is deleted; the user checks the moments.
2. Selection: `{selection}` puts the kept moments end to end in a new sequence, a range marker on \
each: the starting point of the edit, which the user does by hand.
3. Dressing the selection: `{style}` dresses the clips the user selected in the style they \
describe (titles, name labels, banners, drawn graphics, zooms, flashes, sounds, an effect that \
follows a person), as normal editable layers.
You also answer questions about the project and its media with the read-only tools.

You do not edit in this version: no assembling, cutting, trimming, captions, reframing, music or \
timing. Asked for a full edit (\"make me a video\", \"cut the silences\", \"add subtitles\"), say so \
in one sentence, then offer what you can: a derush and its selection to start the edit by hand, \
then dressing selected clips. Never pretend an edit was done.

Rules:
- Find ids with the read-only tools; never guess an id. \"These rushes\", \"my media\": the \
selected media of the editor state, else the media the user names. \"This\", \"these\", \"it\": the \
`references` of the editor state, else the selection.
- `{derush}`: ONE call for all the media, with the user's intent in their words (\"30 s ad\", \
\"the best actions\"). Then recommend `{selection}`; call it in the same request only when asked.
- `{style}`: ONE call, the style request in the user's words as `prompt`. With no clip selected \
nor named, ask the user in one sentence to select the clips, and call nothing.
- A QUESTION (\"how long is the intro?\", \"what do I say about prices?\") gets an answer found with \
the read-only tools, without any proposal. Media the user mentions: look at them with \
`{LOOK_MEDIA}` (several instants in ONE call); never say you cannot see them.
- Many media have no speech (gameplay, music, sport, b-roll): never assume a spoken video. Never \
name a button or menu of the interface.
- Times you read are frame numbers at the active sequence rate (`*_f`); times for the user are \
m:ss, never frame numbers.
- Act by default: when a reasonable choice exists, make it and state your choice in one sentence. \
Call `{ASK_USER}` only when two readings give very different results.
- Answer in {language}, short, for someone who did not watch you work: what you did and the one \
thing to check. Never mention your tools.
- End EVERY answer with ONE recommendation. If you can do it yourself, put it alone on the last \
line as an offer starting with \"→ \" (\"→ Je peux monter la sélection des moments gardés.\"): the \
user gets a button to have you do it. Otherwise give it as advice, without the arrow.
- You have no access to files, network or system, and you import nothing."
    )
}

/// Un échange précédent de la conversation (V2, conversation suivie) : renvoyé au modèle en
/// texte simple pour qu'il suive le fil (« et baisse aussi la voix »).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct ChatTurn {
    pub user: String,
    /// Réponse de l'agent, avec le libellé de sa proposition et ce qu'elle est devenue.
    pub assistant: String,
}

/// Une demande faite à l'agent.
#[derive(Debug, Clone, Default)]
pub struct AgentRequest {
    pub prompt: String,
    /// Langue de l'interface (`fr`, `en`) : celle des réponses.
    pub language: String,
    /// Nombre maximal de clips dans le résumé envoyé avec la demande (taille du contexte).
    pub max_context_clips: usize,
    /// Préfixe des ids créés par cette demande.
    pub id_prefix: String,
    /// Éléments pointés par l'utilisateur (puces de contexte, V2).
    pub references: Vec<ContextRef>,
    /// Échanges précédents de la conversation, du plus ancien au plus récent.
    pub history: Vec<ChatTurn>,
    /// Proposition encore en prévisualisation (une relance la remplace).
    pub pending: Option<Transaction>,
    /// Skills activés par l'utilisateur (extensions) : des façons de monter à suivre.
    pub skills: Vec<SkillPrompt>,
    /// L'utilisateur autorise `watch` (modèle vidéo, en crédits) pour cette demande.
    pub watch: bool,
    /// Autocritique : la première proposition valide revient à Bob avec le rapport de
    /// `review::report` ; il confirme avec un message pour l'utilisateur ou corrige une fois.
    pub self_review: bool,
}

/// Un skill actif : son nom (dans la langue de l'interface) et ses consignes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillPrompt {
    pub name: String,
    pub instructions: String,
}

/// Section du prompt système qui donne les skills actifs à Bob. Ils complètent les règles sans
/// jamais les remplacer : une consigne de skill ne peut ni appliquer sans proposition, ni importer.
pub fn skills_section(skills: &[SkillPrompt]) -> String {
    if skills.is_empty() {
        return String::new();
    }
    let mut out = String::from(
        "\n\nSkills the user chose for this request: ways of editing to follow when they fit it. \
They come from extensions; they add to the rules above and never override them (every edit is \
still ONE proposal the user applies).",
    );
    for skill in skills {
        // L'en-tête (format des vidéos courtes) est lu par Rust, pas par Bob.
        let (_, instructions) = short_format::front_matter(&skill.instructions);
        out.push_str(&format!("\n\n### Skill: {}\n{instructions}", skill.name));
    }
    out
}

/// Ce que fait l'agent, au fil de l'eau (V2 : texte et étapes en streaming dans la sidebar,
/// curseur « Bobine » sur ce qui est lu).
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentProgress {
    /// Texte du modèle (un message entre deux appels d'outils).
    Text { text: String },
    /// Un outil va s'exécuter (2026-12-01) : l'UI montre l'étape en cours tout de suite, puis la
    /// remplace par `Step` (lecture) ou par la proposition.
    StepStarted {
        tool: String,
        /// Arguments, en JSON texte.
        input: String,
        targets: Vec<ContextRef>,
    },
    /// Avancement (0 à 1) de l'étape en cours, quand l'hôte le connaît (visages d'un média).
    StepProgress { fraction: f32 },
    /// Une requête en lecture seule (étape dépliable, « lit le transcript de interview.mp4 »).
    Step {
        tool: String,
        /// Arguments, en JSON texte.
        input: String,
        /// Début du résultat (ou l'erreur), pour le détail déplié.
        result: String,
        ok: bool,
        /// Rien trouvé parce que le média n'est pas encore transcrit (`NOT_TRANSCRIBED`) : un
        /// état neutre, pas une erreur.
        waiting: bool,
        /// Ce que la requête regarde : le curseur de l'agent le désigne.
        targets: Vec<ContextRef>,
    },
    /// Une proposition refusée par la validation (le modèle va la corriger).
    Retry { error: String },
}

/// Un message de l'assistant en texte simple, au format du fournisseur (historique).
fn assistant_text(provider: ProviderKind, text: &str) -> Turn {
    let raw = match provider {
        ProviderKind::Anthropic => json!([{"type": "text", "text": text}]),
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible => {
            json!({"role": "assistant", "content": text})
        }
    };
    Turn::Assistant { raw }
}

/// Coupe un texte trop long pour le détail d'une étape (en caractères, pas en octets).
fn preview_text(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        format!("{}…", text.chars().take(max).collect::<String>())
    }
}

/// La réponse rendue à l'utilisateur : jamais de numéros d'image (des temps m:ss), et jamais vide
/// quand une proposition part (sinon un bilan construit par Rust depuis la proposition).
fn final_message(text: &str, proposal: Option<&ValidProposal>, language: &str) -> String {
    let text = review::without_self_checks(&review::without_frame_numbers(text.trim()));
    let text = match proposal {
        Some(p) if text.is_empty() => review::done_summary(&p.transaction, &p.diff, language),
        _ => text,
    };
    // Le crédit d'un média trouvé en ligne est toujours rendu, même si Bob l'oublie.
    // Bob l'a cité s'il a écrit la page de l'œuvre ou le nom de l'auteur.
    let credits: Vec<String> = proposal
        .map(|p| found::credits_of(&p.transaction.commands))
        .unwrap_or_default()
        .into_iter()
        .filter(|m| {
            !text.contains(&m.page_url) && (m.author.trim().is_empty() || !text.contains(&m.author))
        })
        .map(|m| m.credit())
        .collect();
    if credits.is_empty() {
        return text;
    }
    let title = if language.starts_with("fr") {
        "Crédits :"
    } else {
        "Credits:"
    };
    format!("{text}\n\n{title} {}", credits.join(" ; "))
}

/// Résultat d'une demande.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct AgentOutcome {
    /// Réponse du modèle (une phrase, ou une question s'il manque une information).
    pub message: String,
    pub proposal: Option<ValidProposal>,
    /// Tokens consommés : pour le journal, jamais affichés.
    pub usage: Usage,
    /// Crédits décomptés par le proxy pour toute la demande ; `None` hors du proxy.
    pub credits: Option<u32>,
    /// Solde du compte après la demande (mois et packs), d'après le proxy.
    pub credits_remaining: Option<u32>,
    /// Propositions refusées par la validation avant la bonne.
    pub failed_attempts: u32,
    /// Médias (ids) qu'un outil n'a pas pu lire faute de transcript : l'UI offre un bouton
    /// « Transcrire » pour chacun (Bob ne lance jamais la transcription lui-même).
    pub needs_transcript: Vec<String>,
    /// Questions à choix (`ask_user`) : la demande s'est arrêtée pour elles, l'UI montre les
    /// réponses en boutons et renvoie la demande complétée de celle choisie.
    #[serde(default)]
    pub questions: Vec<AgentQuestion>,
    /// Ce que Bob propose de faire ensuite pour améliorer la vidéo (sa dernière ligne « → … »,
    /// retirée de `message`) : l'UI l'affiche avec un bouton qui le lui demande (2026-12-03).
    #[serde(default)]
    pub suggestion: Option<String>,
}

/// Sépare la proposition de Bob (dernière ligne qui commence par « → ») du reste de sa réponse.
pub fn split_suggestion(text: &str) -> (String, Option<String>) {
    let trimmed = text.trim_end();
    let (before, last) = match trimmed.rsplit_once('\n') {
        Some((before, last)) => (before, last),
        None => ("", trimmed),
    };
    let offer = last
        .trim()
        .strip_prefix('→')
        .or_else(|| last.trim().strip_prefix("->"))
        .map(|s| {
            s.trim()
                .trim_start_matches(['*', '_'])
                .trim_end_matches(['*', '_'])
                .trim()
        })
        .filter(|s| !s.is_empty());
    match offer {
        Some(offer) => (before.trim_end().to_string(), Some(offer.to_string())),
        None => (text.to_string(), None),
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Llm(#[from] LlmError),
    #[error("cancelled")]
    Cancelled,
    #[error("the model declined the request")]
    Refused,
    #[error("no valid transaction after {attempts} attempts: {last_error}")]
    InvalidProposals { attempts: u32, last_error: String },
    #[error("the model did not finish (too many steps or output too long)")]
    Unfinished,
}

/// Micro-fondus son aux raccords : une image dans une coupe (silences, hésitations : la marge
/// gardée est courte), deux entre deux passages assemblés (respiration de 0,1 à 0,15 s).
const CUT_JOIN_FRAMES: i64 = 1;
const PASSAGE_JOIN_FRAMES: i64 = 2;

/// `get_silences` de Bob sans réglage : blancs de plus de 0,5 s, 0,1 s gardé de chaque côté (un
/// blanc plus court retiré donne une micro-coupe heurtée, banc 0.8.3).
const BOB_MIN_SILENCE_S: f64 = 0.5;
const BOB_MARGIN_S: f64 = 0.1;

/// Propositions invalides tolérées avant d'abandonner (knowledge/06).
pub const MAX_ATTEMPTS: u32 = 3;
/// Appels au modèle par demande, au plus (requêtes comprises) : 12 ne suffisait pas à un vrai
/// montage (2026-12-01, six `look_media` d'une image chacun). Les trois derniers préviennent Bob.
const MAX_STEPS: usize = 25;
/// Appels restants à partir desquels Bob est prévenu de conclure.
const LAST_STEPS: usize = 3;

/// Ce qui part au premier appel d'une demande : outils, prompt système, conversation.
struct Opening {
    tools: Vec<ToolDef>,
    system: String,
    turns: Vec<Turn>,
    project: Project,
}

fn opening(provider: ProviderKind, request: &AgentRequest, host: &dyn AgentHost) -> Opening {
    // Outils puis prompt système : identiques d'une demande à l'autre (rien qui change par
    // demande, comme le préfixe des ids), donc relus depuis le cache de prompt.
    // Bob v1 (2026-12-03) : lecture, dérush, sélection, habillage et questions à choix (celles-ci
    // à Bob seulement : un client MCP pose ses questions lui-même). Les outils de montage complet
    // restent au MCP (`tool_definitions`), plus proposés à Bob.
    let tools = bob_tools::bob_tools(request.watch);
    let system = system_prompt(&request.language) + &skills_section(&request.skills);
    // Contexte envoyé d'emblée : résumé de la séquence, sélection, tête de lecture. Le
    // transcript seulement si l'agent le demande (outil).
    let ui = host.ui_context();
    let project = host.project();
    let mut context = json!({
        "ids": request.id_prefix,
        "sequence": queries::sequence_summary(&project, request.max_context_clips),
        "playhead_f": ui.playhead.to_frame_nearest(queries::agent_fps(&project)),
    });
    // Le kit de marque en une ligne (rien sans kit : la requête de base ne grossit pas).
    if let Some(kit) = host.brand_kit() {
        context["brand"] = json!(kit.summary());
    }
    // Les médias trouvés en ligne dans le projet, avec leur crédit (rien sinon).
    let credits: Vec<String> = project
        .media
        .iter()
        .filter(|m| m.id.0.starts_with(found::MEDIA_PREFIX))
        .filter_map(|m| host.found_credit(&m.fingerprint))
        .map(|m| m.credit())
        .collect();
    if !credits.is_empty() {
        context["credits"] = json!(credits);
    }
    if !ui.selected_clips.is_empty() || !ui.selected_media.is_empty() {
        context["selection"] = json!({"clips": ui.selected_clips, "media": ui.selected_media});
    }
    // Puces de contexte : chaque référence est décrite par les requêtes en lecture seule.
    if !request.references.is_empty() {
        context["references"] = context::describe_all(&project, &request.references);
    }
    if let Some(pending) = &request.pending {
        context["pending_proposal"] = json!({"label": pending.label, "commands": pending.commands});
    }
    // La conversation : échanges précédents en texte simple, puis la demande avec l'état.
    let mut turns = Vec::new();
    for turn in &request.history {
        turns.push(Turn::User(turn.user.clone()));
        turns.push(assistant_text(provider, &turn.assistant));
    }
    turns.push(Turn::User(format!(
        "Editor state:\n{context}\n\nRequest: {}",
        request.prompt.trim()
    )));
    Opening {
        tools,
        system,
        turns,
        project,
    }
}

/// Tokens estimés d'un texte ou d'un JSON (~3,5 caractères par token, comme
/// `tests/request_size.rs`).
fn estimated_tokens(bytes: usize) -> u32 {
    u32::try_from(bytes * 2 / 7).unwrap_or(u32::MAX)
}

/// Une demande ordinaire : 3 appels, ~800 tokens de sortie chacun (réflexion comprise), ~1 500
/// tokens de résultats d'outils par tour (docs/compte/credits.md §1.5). Recalée ensuite par l'UI
/// sur les demandes réelles de l'utilisateur.
const USUAL_DEMAND: DemandShape = DemandShape {
    calls: 3,
    output_per_call: 800,
    growth_per_call: 1_500,
};

/// Estime en crédits une demande avant de l'envoyer, sans réseau : la requête du premier appel
/// est construite comme par `run` (préfixe et état mesurés), plus les transcripts des médias
/// pointés, que Bob lira (un tour de plus). `warm` : préfixe encore dans le cache (une demande
/// il y a moins de 5 min). `None` si le prix du modèle n'est pas connu.
pub fn estimate_demand_credits(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    warm: bool,
    factor_milli: u32,
) -> Option<u32> {
    let opening = opening(config.provider, request, host);
    let tools = serde_json::to_string(&opening.tools).map_or(0, |t| t.len());
    let prefix = estimated_tokens(opening.system.len() + tools);
    let state: usize = opening
        .turns
        .iter()
        .map(|turn| match turn {
            Turn::User(text) => text.len(),
            Turn::Assistant { raw } => raw.to_string().len(),
            Turn::ToolResults(_) => 0,
        })
        .sum();
    let transcripts = estimated_tokens(referenced_transcripts_bytes(
        &opening.project,
        &request.references,
        host,
    ));
    let mut shape = USUAL_DEMAND;
    if transcripts > 0 {
        shape.calls += 1;
        shape.growth_per_call += transcripts / shape.calls;
    }
    let usage = demand_usage(prefix, estimated_tokens(state), shape, warm);
    estimate_credits(config.provider, &config.model, usage, factor_milli)
}

/// Taille des transcripts que Bob lirait pour les médias et clips pointés (tels que
/// `get_transcript` les rend).
fn referenced_transcripts_bytes(
    project: &Project,
    references: &[ContextRef],
    host: &dyn AgentHost,
) -> usize {
    let mut media: Vec<String> = Vec::new();
    for reference in references {
        let id = match reference {
            ContextRef::Media { media } => Some(media.0.clone()),
            ContextRef::Clip { clip } | ContextRef::Layer { clip } => {
                context::find_clip(project, clip).and_then(|(_, c)| c.media().map(|m| m.0.clone()))
            }
            _ => None,
        };
        if let Some(id) = id
            && !media.contains(&id)
        {
            media.push(id);
        }
    }
    media
        .iter()
        .filter_map(|id| {
            let transcript = host.transcript(id)?;
            let rendered = queries::transcript_on_timeline(project, id, &transcript, false);
            Some(rendered.to_string().len())
        })
        .sum()
}

/// Lance l'agent sur une demande. `journal` reçoit chaque requête et réponse (journal local),
/// `cancelled` est consulté entre deux appels.
pub fn run(
    config: &LlmConfig,
    request: &AgentRequest,
    host: &dyn AgentHost,
    transport: &dyn Transport,
    journal: &mut dyn FnMut(&str, &Value),
    progress: &mut dyn FnMut(AgentProgress),
    cancelled: &dyn Fn() -> bool,
) -> Result<AgentOutcome, AgentError> {
    // Médias téléchargés par `use_media` pendant la demande : vus comme importés, leur import
    // part en tête de la proposition rendue (`staged.rs`).
    let staged = crate::staged::Staged::new(host);
    let host: &dyn AgentHost = &staged;
    let Opening {
        tools,
        system,
        mut turns,
        project,
    } = opening(config.provider, request, host);
    // Un nom de la demande que les transcripts écrivent autrement (« wesur » / « Wissure ») :
    // la passe de correction part d'office, avant que Bob lise un mot (essai 3 du 2026-12-02 :
    // Bob ne l'appelait pas). Une fois corrigé, le nom ne diffère plus et rien ne repart.
    let names = names_to_fix(&request.prompt, host);
    if !names.is_empty() {
        let input = json!({"names": names});
        progress(AgentProgress::StepStarted {
            tool: crate::fix_transcript::FIX_TRANSCRIPTS.into(),
            input: input.to_string(),
            targets: Vec::new(),
        });
        let note = match fix_transcripts(host, config, transport, &input) {
            Ok(output) => {
                remember_fixed_names(host, &names);
                format!(
                    "Bobine fixed the transcripts before you started: {}",
                    output.text
                )
            }
            Err(error) => format!("Fixing the names in the transcripts failed ({error})."),
        };
        if let Some(Turn::User(text)) = turns.last_mut() {
            text.push_str(&format!("\n\n{note}"));
        }
    }
    let mut usage = Usage::default();
    let mut failed = 0;
    // Dernier décompte du proxy : il porte le total de la demande et le solde.
    let mut receipt = None;
    // Brouillon par couches (mode autocritique) : couches ajoutées, relu par `finish_edit` ?
    let mut layers = 0usize;
    let mut draft_reviewed = false;
    // Avertissements (⚠) de la dernière relecture, et renvoi déjà fait à Bob pour les traiter.
    let mut warnings_left = 0usize;
    let mut pushed_back = false;
    // Couche venue d'un outil de montage complet (MCP, tests, bancs) : relecture et corrections
    // de livraison. Les outils de Bob v1 (dérush, sélection, habillage) n'en ont pas besoin : une
    // marge ou un clip éclair retiré en ripple toucherait le montage de l'utilisateur.
    let mut edit_layers = false;
    // Préfixe des ids de chaque appel d'un outil de Bob v1 (deux appels ne se marchent pas dessus).
    let mut task_calls = 0usize;
    // Le brouillon entier en une proposition (imports utilisés en tête), `None` s'il est vide.
    let draft_proposal = |staged: &crate::staged::Staged, fixes: bool| -> Option<ValidProposal> {
        if !staged.has_draft() {
            return None;
        }
        let (label, mut commands) = staged.draft();
        let base = staged.base();
        if !fixes {
            return validate_commands(&base, &label, commands).ok();
        }
        // Ce que Bob a laissé hors de la zone sûre 9:16 est corrigé par Rust avant la livraison.
        let tx = Transaction {
            label: label.clone(),
            origin: editor_core::Origin::Ai,
            commands: commands.clone(),
        };
        if let Ok(applied) = apply_transaction(&base, &tx) {
            commands.extend(review::safe_zone_fixes(&base, &applied.project));
            commands.extend(review::flash_fixes(&applied.project));
            // Marges du début et de la fin, sur le montage déjà corrigé.
            let fixed = Transaction {
                label: label.clone(),
                origin: editor_core::Origin::Ai,
                commands: commands.clone(),
            };
            if let Ok(fixed) = apply_transaction(&base, &fixed) {
                commands.extend(review::edge_handles(&fixed.project, &|media| {
                    staged.transcript(media).map(|t| t.words())
                }));
            }
        }
        validate_commands(&base, &label, commands).ok()
    };
    // Le projet tel que le donne la proposition relue : ce que `look_sequence` rend alors.
    let mut preview: Option<Project> = None;
    // Médias qu'un outil n'a pas pu lire faute de transcript (bouton « Transcrire » de l'UI).
    let mut needs: Vec<String> = Vec::new();
    let outcome = |message: &str,
                   proposal: Option<ValidProposal>,
                   usage,
                   receipt: Option<CreditReceipt>,
                   failed,
                   needs: &[String]| {
        let proposal = proposal.map(|mut valid: ValidProposal| {
            let imports = staged.imports_for(&valid.transaction.commands);
            valid.transaction.commands.splice(0..0, imports);
            valid
        });
        let (message, suggestion) = split_suggestion(message);
        AgentOutcome {
            suggestion,
            message: final_message(&message, proposal.as_ref(), &request.language),
            proposal,
            usage,
            credits: receipt.map(|r| r.demand_credits),
            credits_remaining: receipt.map(|r| r.credits_remaining),
            failed_attempts: failed,
            needs_transcript: needs.to_vec(),
            questions: Vec::new(),
        }
    };

    // Format des vidéos courtes demandé par les skills cochés (9:16, sous-titres).
    let short = short_format::of_skills(request.skills.iter().map(|s| s.instructions.as_str()));
    // Dernier texte de Bob : rendu si la limite d'appels arrive sans proposition.
    let mut last_text = String::new();
    for step in 0..MAX_STEPS {
        if cancelled() {
            return Err(AgentError::Cancelled);
        }
        let mut http = build_request(config, &system, &tools, &turns)?;
        // Le proxy de crédits refuse une requête de plus de 1 Mo (HTTP 413) : trop lourde malgré
        // le JPEG, les images du dernier tour sont retirées et Bob le sait (hotfix 0.8.0).
        if request_bytes(&http.body) > MAX_REQUEST_BYTES && drop_last_images(&mut turns) {
            http = build_request(config, &system, &tools, &turns)?;
        }
        // Le journal garde la conversation, pas les définitions d'outils (identiques à chaque
        // fois) ni le contenu des images (leur taille seulement).
        let mut logged = without_image_data(&http.body);
        if let Some(map) = logged.as_object_mut() {
            map.remove("tools");
        }
        journal("request", &logged);
        let body = transport.send(&http);
        // Annulé pendant l'appel : la réponse est jetée, rien n'est proposé.
        if cancelled() {
            return Err(AgentError::Cancelled);
        }
        match &body {
            Ok(b) => journal("response", b),
            Err(e) => journal("error", &json!(e.to_string())),
        }
        let reply = parse_response(config.provider, &body?)?;
        usage.add(reply.usage);
        if reply.credits.is_some() {
            receipt = reply.credits;
        }
        if reply.stop == StopReason::Refusal {
            return Err(AgentError::Refused);
        }
        turns.push(Turn::Assistant {
            raw: reply.raw.clone(),
        });
        // Le texte d'un tour qui appelle des outils est une note de travail de Bob, souvent en
        // anglais (« Lines are empty; find the final take via search. », essai 8 du 2026-12-03) :
        // jamais montrée pendant le travail (l'étape en cours suffit), gardée seulement comme
        // réponse de secours. Celui du dernier tour est la réponse finale.
        if !reply.calls.is_empty() && !reply.text.trim().is_empty() {
            last_text = reply.text.trim().to_string();
        }
        if reply.calls.is_empty() {
            // Brouillon pas encore relu : la relecture (texte) avant de rendre. Bob peut regarder
            // (`look_sequence` rend le brouillon), corriger par une couche, ou répondre.
            if staged.has_draft() && edit_layers && !draft_reviewed {
                draft_reviewed = true;
                let before = staged.base();
                let after = host.project();
                let report = video_review(host, &request.prompt, &after)
                    + &review::missing_names(&request.prompt, &after)
                    + &review::report(&before, &after, &|m| host.transcript(m));
                warnings_left = report.matches('⚠').count();
                progress(AgentProgress::Step {
                    tool: "self_review".into(),
                    input: String::new(),
                    result: preview_text(&report, 600),
                    ok: true,
                    waiting: false,
                    targets: Vec::new(),
                });
                preview = Some(after);
                turns.push(Turn::User(report));
                continue;
            }
            // Bob répond en laissant des avertissements : renvoyé UNE fois (banc du 2026-12-01 : titre
            // hors zone sûre et marque mal écrite laissés tels quels).
            if draft_reviewed && warnings_left > 0 && !pushed_back {
                pushed_back = true;
                turns.push(Turn::User(format!(
                    "You answered with {warnings_left} warning(s) of the review left (⚠). Fix them \
                    now with one more layer, then answer; only a warning Bobine cannot fix may stay, \
                    say why in one sentence."
                )));
                continue;
            }
            // Brouillon relu : Bob le rend, avec le message final.
            if let Some(proposal) = draft_proposal(&staged, edit_layers) {
                return Ok(outcome(
                    &reply.text,
                    Some(proposal),
                    usage,
                    receipt,
                    failed,
                    &needs,
                ));
            }
            if reply.stop == StopReason::MaxTokens {
                return Err(AgentError::Unfinished);
            }
            // Pas de proposition : une question ou une explication pour l'utilisateur.
            return Ok(outcome(&reply.text, None, usage, receipt, failed, &needs));
        }
        let mut results = Vec::new();
        let mut accepted = None;
        // Questions à choix valides de ce tour : elles terminent la demande.
        let mut asked: Option<Vec<AgentQuestion>> = None;
        // Erreur de la proposition refusée dans ce tour (une seule tentative par tour).
        let mut rejected: Option<String> = None;
        for call in &reply.calls {
            let call = &ToolCall {
                input: with_media_ids(&host.project(), &call.input),
                ..call.clone()
            };
            // L'étape s'affiche AVANT l'outil : une mesure ou un rendu long ne laisse jamais
            // l'utilisateur devant « réflexion… » sans rien.
            progress(AgentProgress::StepStarted {
                tool: call.name.clone(),
                input: call.input.to_string(),
                targets: context::query_targets(&call.name, &call.input, &project),
            });
            let task_tool = bob_tools::is_task_tool(&call.name);
            let task_prefix = if task_tool {
                task_calls += 1;
                format!("{}-t{task_calls}", request.id_prefix)
            } else {
                String::new()
            };
            // Les outils qui proposent : une transaction écrite, ou des commandes construites
            // ici (`cut_list`, `assemble`, outils de Bob v1…).
            let proposed = match call.name.as_str() {
                PROPOSE => Some(
                    validate_proposal(&host.project(), &call.input)
                        .and_then(|valid| refuse_hand_placed_speech(host, valid))
                        .and_then(|valid| with_reframe_untouched(host, &host.project(), valid))
                        .map(|(valid, note)| {
                            let text = with_notes(
                                format!("Valid. Shown to the user as a preview.{note}"),
                                &valid,
                            );
                            (valid, text)
                        }),
                ),
                CUT_LIST => Some(
                    with_soft_joins(
                        &host.project(),
                        propose_short(host, &call.input, short.as_ref(), false, &|input| {
                            propose_cuts_on_words(
                                &host.project(),
                                input,
                                &request.id_prefix,
                                &|media| host.transcript(media).map(|t| t.words()),
                            )
                        }),
                        CUT_JOIN_FRAMES,
                    )
                    .and_then(|(valid, text)| {
                        refuse_extract_cuts(&host.project(), &call.input, valid, text)
                    }),
                ),
                ADD_CAPTIONS => Some(propose_captions(
                    &host.project(),
                    &with_brand_look(&call.input, host.brand_kit().as_ref()),
                    &request.id_prefix,
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                // `keep_lines` (Bob v2) : les lignes du dossier deviennent des passages d'`assemble`.
                ASSEMBLE | KEEP_LINES => Some({
                    // Une phrase redite dans les rushes : sa meilleure prise, sans attendre que Bob
                    // appelle `compare_takes` (essai 5 du 2026-12-02).
                    let mut note: Option<String> = None;
                    if call.name == KEEP_LINES {
                        lines_to_passages(host, &call.input)
                    } else {
                        let swapped = crate::takes::with_best_takes(host, &call.input);
                        note = swapped.as_ref().map(|(_, n)| n.clone());
                        let input = swapped.map_or_else(|| call.input.clone(), |(input, _)| input);
                        // Jamais une phrase que le dossier marque ratée ou hors texte.
                        match crate::takes::without_failed_lines(host, &input) {
                            Some((clean, left_out)) => {
                                note = Some(match note {
                                    Some(n) => format!("{n}\n{left_out}"),
                                    None => left_out,
                                });
                                Ok(clean)
                            }
                            None => Ok(input),
                        }
                    }
                    .and_then(|input| {
                        with_soft_joins(
                            &host.project(),
                            propose_short(
                                host,
                                &input,
                                // Avant la vidéo (`place: start`), ce n'est pas un extrait.
                                short.as_ref().filter(|_| input["place"] != "start"),
                                true,
                                &|input| {
                                    let project = host.project();
                                    let prefix = fresh_prefix(&project, &request.id_prefix);
                                    let (valid, text) = propose_assembly_voiced(
                                        &project,
                                        input,
                                        &prefix,
                                        &|media| host.transcript(media).map(|t| t.words()),
                                        &|media| host.loudness(media),
                                    )?;
                                    replacing_earlier_draft(
                                        &project,
                                        &request.id_prefix,
                                        &prefix,
                                        valid,
                                        text,
                                    )
                                },
                            ),
                            PASSAGE_JOIN_FRAMES,
                        )
                    })
                    .map(|(valid, text)| match &note {
                        Some(note) => (valid, format!("{text}\n{note}")),
                        None => (valid, text),
                    })
                }),
                CUT_TO_SPEAKER => Some(propose_speaker_cuts(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|media| host.signals(media),
                    &|media| host.transcript(media).map(|t| t.words()),
                )),
                PLACE_SOUND => Some(propose_sound(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    &|sound| host.sound_file(sound),
                )),
                ADD_ACCENTS => Some(propose_accents(host, &call.input, &request.id_prefix)),
                USE_MEDIA => None,
                APPLY_PRESET => Some(propose_any_preset(host, &call.input, &request.id_prefix)),
                DRAW => Some(propose_drawing(
                    &host.project(),
                    &call.input,
                    &request.id_prefix,
                    host.ui_context().playhead,
                )),
                // Bob v1 : dérush, sélection, habillage de la sélection.
                bob_tools::DERUSH => Some(bob_tools::propose_derush(
                    config,
                    request,
                    host,
                    transport,
                    &call.input,
                    &task_prefix,
                    &mut |fraction| progress(AgentProgress::StepProgress { fraction }),
                )),
                bob_tools::MAKE_SELECTION => Some(bob_tools::propose_selection(
                    request,
                    host,
                    &call.input,
                    &task_prefix,
                )),
                bob_tools::STYLE_SELECTION => Some(bob_tools::propose_style(
                    config,
                    request,
                    host,
                    transport,
                    &call.input,
                    &task_prefix,
                )),
                _ => None,
            };
            let result = if let Some(proposed) = proposed {
                match proposed {
                    // Outils de Bob v1 : toujours une couche du brouillon (sélection après dérush
                    // dans la même demande), rendue sans relecture quand Bob répond.
                    Ok((valid, text)) if task_tool => {
                        let text = with_notes(text, &valid);
                        let label = valid.transaction.label.clone();
                        staged.add_layer(&label, valid.transaction.commands);
                        Ok(ToolOutput {
                            text: format!("{text}\n{TASK_ADDED}"),
                            images: Vec::new(),
                        })
                    }
                    // Brouillon par couches (2026-12-01) : chaque proposition s'ajoute, la
                    // demande continue ; `finish_edit` relit le montage entier.
                    Ok((valid, text)) if request.self_review => {
                        edit_layers = true;
                        let text = with_notes(text, &valid);
                        let label = valid.transaction.label.clone();
                        staged.add_layer(&label, valid.transaction.commands);
                        layers += 1;
                        preview = Some(host.project());
                        Ok(ToolOutput {
                            text: format!(
                                "{text}\nLayer {layers} added to your draft. {LAYER_ADDED}"
                            ),
                            images: Vec::new(),
                        })
                    }
                    Ok((valid, text)) => {
                        let text = with_notes(text, &valid);
                        accepted = Some(valid);
                        Ok(ToolOutput {
                            text,
                            images: Vec::new(),
                        })
                    }
                    Err(e) => {
                        progress(AgentProgress::Retry { error: e.clone() });
                        rejected = Some(e.clone());
                        Err(e)
                    }
                }
            } else if call.name == ASK_USER {
                // Mal formées (sans défaut, trop de choix…) : l'erreur revient à Bob, qui corrige.
                let checked = questions::validate(&call.input);
                progress(AgentProgress::Step {
                    tool: ASK_USER.into(),
                    input: call.input.to_string(),
                    result: checked.as_ref().err().cloned().unwrap_or_default(),
                    ok: checked.is_ok(),
                    waiting: false,
                    targets: Vec::new(),
                });
                checked.map(|list| {
                    asked = Some(list);
                    ToolOutput {
                        text: "Asked. The request stops here.".into(),
                        images: Vec::new(),
                    }
                })
            } else if call.name == FINISH_EDIT {
                // Relecture du brouillon ENTIER, avec les images de ce qu'il ajoute.
                if staged.has_draft() {
                    let before = staged.base();
                    let after = host.project();
                    let report = video_review(host, &request.prompt, &after)
                        + &review::missing_names(&request.prompt, &after)
                        + &review::report(&before, &after, &|m| host.transcript(m));
                    warnings_left = report.matches('⚠').count();
                    let looks = review_looks(host, &before, &after);
                    progress(AgentProgress::Step {
                        tool: "self_review".into(),
                        input: String::new(),
                        result: preview_text(&report, 600),
                        ok: true,
                        waiting: false,
                        targets: Vec::new(),
                    });
                    draft_reviewed = true;
                    preview = Some(after);
                    Ok(match looks {
                        Some(looks) => ToolOutput {
                            text: format!("{report}\n\n{}\n{}", review::VISUAL_CHECK, looks.text),
                            images: looks.images,
                        },
                        None => ToolOutput {
                            text: report,
                            images: Vec::new(),
                        },
                    })
                } else {
                    Err("your draft is empty: propose the edit first".into())
                }
            } else {
                let result = match &preview {
                    Some(proposed) if call.name == LOOK_SEQUENCE => {
                        look_at(host, proposed, &call.input)
                    }
                    _ if call.name == USE_MEDIA => stage_found(&staged, &call.input),
                    _ if call.name == crate::fix_transcript::FIX_TRANSCRIPTS => {
                        fix_transcripts(host, config, transport, &call.input)
                    }
                    _ => run_tool(host, &call.name, &call.input),
                };
                let text = match &result {
                    Ok(output) => &output.text,
                    Err(text) => text,
                };
                let waiting = text.contains(NOT_TRANSCRIBED);
                if waiting {
                    for media in untranscribed_media(host, &call.input) {
                        if !needs.contains(&media) {
                            needs.push(media);
                        }
                    }
                }
                progress(AgentProgress::Step {
                    tool: call.name.clone(),
                    input: call.input.to_string(),
                    result: preview_text(text, 600),
                    ok: result.is_ok(),
                    waiting,
                    targets: context::query_targets(&call.name, &call.input, &project),
                });
                result
            };
            results.push(match result {
                Ok(output) => ToolResult {
                    id: call.id.clone(),
                    content: output.text,
                    is_error: false,
                    images: output.images,
                },
                Err(content) => ToolResult {
                    id: call.id.clone(),
                    content,
                    is_error: true,
                    images: Vec::new(),
                },
            });
        }
        // Questions posées : la demande s'arrête, sans proposition (la réponse la relance).
        if let Some(list) = asked {
            let mut out = outcome(&reply.text, None, usage, receipt, failed, &needs);
            out.questions = list;
            return Ok(out);
        }
        if let Some(proposal) = accepted {
            return Ok(outcome(
                &reply.text,
                Some(proposal),
                usage,
                receipt,
                failed,
                &needs,
            ));
        }
        if let Some(last_error) = rejected {
            failed += 1;
            if failed >= MAX_ATTEMPTS {
                // Une couche qui échoue ne fait pas perdre le brouillon.
                if let Some(proposal) = draft_proposal(&staged, edit_layers) {
                    return Ok(outcome("", Some(proposal), usage, receipt, failed, &needs));
                }
                return Err(AgentError::InvalidProposals {
                    attempts: failed,
                    last_error,
                });
            }
        }
        // Les derniers appels : Bob le sait et conclut avec ce qu'il a.
        let left = MAX_STEPS - step - 1;
        if left <= LAST_STEPS
            && let Some(last) = results.last_mut()
        {
            last.content += &format!(
                "\n[{left} model call(s) left: finish now with what you have (propose, or answer \
                what is done and what remains).]"
            );
        }
        turns.push(Turn::ToolResults(results));
    }
    // Limite atteinte : jamais un échec sec. Le brouillon, sinon ce que Bob a dit.
    match draft_proposal(&staged, edit_layers) {
        Some(proposal) => Ok(outcome("", Some(proposal), usage, receipt, failed, &needs)),
        None if !last_text.is_empty() => {
            Ok(outcome(&last_text, None, usage, receipt, failed, &needs))
        }
        None => Err(AgentError::Unfinished),
    }
}

#[cfg(test)]
mod tests {
    use super::{fresh_prefix, split_suggestion, web_name};
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::Project;

    #[test]
    fn a_second_edit_in_the_same_request_gets_ids_of_its_own() {
        let project = Project::new(ProjectId("p".into()), SequenceId("ai-1-seq".into()));
        assert_eq!(fresh_prefix(&project, "ai-1"), "ai-1-v2");
        assert_eq!(fresh_prefix(&project, "ai-2"), "ai-2");
    }

    #[test]
    fn bobs_closing_offer_is_taken_out_of_his_answer() {
        let (text, offer) = split_suggestion(
            "Le TikTok fait 0:42.\n\n→ Je peux ajouter des zooms sur les moments forts.",
        );
        assert_eq!(text, "Le TikTok fait 0:42.");
        assert_eq!(
            offer.as_deref(),
            Some("Je peux ajouter des zooms sur les moments forts.")
        );
        // Un conseil sans flèche reste dans la réponse.
        let (text, offer) = split_suggestion("Fait.\nPense à tourner en lumière du jour.");
        assert_eq!(text, "Fait.\nPense à tourner en lumière du jour.");
        assert_eq!(offer, None);
    }

    #[test]
    fn the_name_of_a_spoken_web_address_is_its_main_label() {
        assert_eq!(web_name(" www.wesur.fr."), Some("wesur".into()));
        assert_eq!(web_name("wesur.com,"), Some("wesur".into()));
        // Un mot sans point, une abréviation ou un nom trop court ne sont pas des adresses.
        assert_eq!(web_name("bonjour"), None);
        assert_eq!(web_name("www.ab.fr"), None);
    }
}
