//! Médias trouvés en ligne et téléchargés pendant une demande (`use_media`), pas encore dans le
//! projet (2026-12-01) : Bob les voit comme importés, les monte dans SA proposition (`AddClip`,
//! `assemble`…), et leur import (`ImportMedia` + `SetMediaInfo`, construits par Rust) est ajouté
//! en tête de la proposition finale. Avant, `use_media` proposait seul et finissait la demande :
//! impossible de monter ET d'illustrer en une fois.
//!
//! `Staged` enveloppe l'hôte réel : tout passe à travers, sauf `project`, qui rend le projet avec
//! les imports en attente déjà appliqués.

use crate::agent::{AgentHost, UiContext};
use crate::found;
use crate::llm::ToolImage;
use crate::outline::Outline;
use crate::sfx::SoundFile;
use crate::signals::Signals;
use crate::silences::{SilenceParams, SilencePlan};
use crate::transcript::Transcript;
use editor_core::command::Command;
use editor_core::ids::{ClipId, MediaId};
use editor_core::model::Project;
use editor_core::{Flicks, Origin, Transaction, apply_transaction};
use std::cell::RefCell;

pub struct Staged<'a> {
    inner: &'a dyn AgentHost,
    /// Imports en attente, dans l'ordre des téléchargements (`ImportMedia`, `SetMediaInfo`).
    imports: RefCell<Vec<(MediaId, Vec<Command>)>>,
    /// Brouillon par couches (2026-12-01) : les commandes de chaque proposition de la demande,
    /// dans l'ordre. Le projet vu par Bob les a déjà appliquées.
    draft: RefCell<Vec<Command>>,
    /// Libellé de la première couche (celui de la proposition rendue).
    label: RefCell<Option<String>>,
}

impl<'a> Staged<'a> {
    pub fn new(inner: &'a dyn AgentHost) -> Staged<'a> {
        Staged {
            inner,
            imports: RefCell::new(Vec::new()),
            draft: RefCell::new(Vec::new()),
            label: RefCell::new(None),
        }
    }

    /// Garde l'import d'un média téléchargé (une fois par média).
    pub fn stage(&self, media: MediaId, commands: Vec<Command>) {
        let mut imports = self.imports.borrow_mut();
        if !imports.iter().any(|(m, _)| *m == media) {
            imports.push((media, commands));
        }
    }

    /// Ajoute une couche au brouillon (les commandes d'une proposition validée sur le projet vu
    /// par Bob, brouillon compris). Une correction est une couche de plus.
    pub fn add_layer(&self, label: &str, commands: Vec<Command>) -> usize {
        self.label
            .borrow_mut()
            .get_or_insert_with(|| label.to_string());
        self.draft.borrow_mut().extend(commands);
        self.draft.borrow().len()
    }

    pub fn has_draft(&self) -> bool {
        !self.draft.borrow().is_empty()
    }

    /// Le projet de l'hôte, sans imports en attente ni brouillon.
    pub fn base(&self) -> Project {
        self.inner.project()
    }

    /// Le brouillon entier en une transaction (imports utilisés en tête), et son libellé.
    pub fn draft(&self) -> (String, Vec<Command>) {
        let draft = self.draft.borrow().clone();
        let mut commands = self.imports_for(&draft);
        commands.extend(draft);
        let label = self.label.borrow().clone().unwrap_or_else(|| "Bob".into());
        (label, commands)
    }

    /// Les imports dont `commands` se sert (un clip, un remplacement de média…), à mettre en
    /// tête de la proposition. Un média téléchargé que Bob n'utilise pas n'entre pas au projet.
    pub fn imports_for(&self, commands: &[Command]) -> Vec<Command> {
        let used = |media: &MediaId| {
            commands.iter().any(|c| {
                serde_json::to_value(c).is_ok_and(|v| {
                    v.get("media").and_then(serde_json::Value::as_str) == Some(media.0.as_str())
                })
            })
        };
        // Déjà importé par ces commandes (brouillon rendu) : pas deux fois.
        let imported = |media: &MediaId| {
            commands.iter().any(
                |c| matches!(c, Command::ImportMedia(i) if i.assets.iter().any(|a| a.id == *media)),
            )
        };
        self.imports
            .borrow()
            .iter()
            .filter(|(m, _)| used(m) && !imported(m))
            .flat_map(|(_, c)| c.clone())
            .collect()
    }
}

impl AgentHost for Staged<'_> {
    fn project(&self) -> Project {
        let project = self.inner.project();
        let commands: Vec<Command> = self
            .imports
            .borrow()
            .iter()
            .filter(|(m, _)| !project.media.iter().any(|a| a.id == *m))
            .flat_map(|(_, c)| c.clone())
            .chain(self.draft.borrow().iter().cloned())
            .collect();
        if commands.is_empty() {
            return project;
        }
        let tx = Transaction {
            label: "staged".into(),
            origin: Origin::Ai,
            commands,
        };
        apply_transaction(&project, &tx).map_or(project, |r| r.project)
    }
    fn ui_context(&self) -> UiContext {
        self.inner.ui_context()
    }
    fn transcript(&self, media: &str) -> Option<Transcript> {
        self.inner.transcript(media)
    }
    fn silences(&self, clips: &[ClipId], params: &SilenceParams) -> Result<SilencePlan, String> {
        self.inner.silences(clips, params)
    }
    fn default_silence_params(&self) -> SilenceParams {
        self.inner.default_silence_params()
    }
    fn render_sequence(
        &self,
        project: &Project,
        times: &[Flicks],
        max_side: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.inner.render_sequence(project, times, max_side)
    }
    fn render_media(
        &self,
        media: &editor_core::model::MediaAsset,
        times: &[Flicks],
        max_side: u32,
    ) -> Result<Vec<ToolImage>, String> {
        self.inner.render_media(media, times, max_side)
    }
    fn outline(&self, media: &str) -> Option<Outline> {
        self.inner.outline(media)
    }
    fn loudness(&self, media: &str) -> Option<std::sync::Arc<crate::voice::Loudness>> {
        self.inner.loudness(media)
    }
    fn signals(&self, media: &str) -> Option<Signals> {
        self.inner.signals(media)
    }
    fn signals_eta(&self, media: &str) -> Option<u32> {
        self.inner.signals_eta(media)
    }
    fn faces(&self, media: &str, range: (Flicks, Flicks)) -> Result<crate::faces::Faces, String> {
        self.inner.faces(media, range)
    }
    fn track_region(
        &self,
        media: &str,
        request: &crate::track::Request,
    ) -> Result<crate::track::Track, String> {
        self.inner.track_region(media, request)
    }
    fn decompose_svg(
        &self,
        project: &editor_core::model::Project,
        clip: &editor_core::ids::ClipId,
    ) -> Result<Vec<editor_core::Command>, String> {
        self.inner.decompose_svg(project, clip)
    }
    fn replace_transcript(
        &self,
        media: &str,
        transcript: &crate::transcript::Transcript,
    ) -> Result<(), String> {
        self.inner.replace_transcript(media, transcript)
    }
    fn watch(&self, start: Flicks, end: Flicks, question: &str) -> Result<String, String> {
        self.inner.watch(start, end, question)
    }
    fn ask_video(&self, ask: &crate::video::VideoAsk) -> Result<crate::video::VideoAnswer, String> {
        self.inner.ask_video(ask)
    }
    fn note(&self, media: &str, key: &str) -> Option<String> {
        self.inner.note(media, key)
    }
    fn keep_note(&self, media: &str, key: &str, text: &str) {
        self.inner.keep_note(media, key, text)
    }
    fn sound_file(&self, sound: &editor_sounds::Sound) -> Result<SoundFile, String> {
        self.inner.sound_file(sound)
    }
    fn skills(&self) -> Vec<crate::mcp::McpSkill> {
        self.inner.skills()
    }
    fn brand_kit(&self) -> Option<editor_core::brand::BrandKit> {
        self.inner.brand_kit()
    }
    fn find_media(&self, request: &found::FindRequest) -> Result<Vec<found::FoundMedia>, String> {
        self.inner.find_media(request)
    }
    fn found_previews(&self, items: &[found::FoundMedia]) -> Vec<Option<ToolImage>> {
        self.inner.found_previews(items)
    }
    fn fetch_found(&self, item: &found::FoundMedia) -> Result<found::FetchedMedia, String> {
        self.inner.fetch_found(item)
    }
    fn found_credit(&self, fingerprint: &str) -> Option<found::FoundMedia> {
        self.inner.found_credit(fingerprint)
    }
    fn library(&self) -> Vec<crate::effects::LibraryItem> {
        self.inner.library()
    }
}
