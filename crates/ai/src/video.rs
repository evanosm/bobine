//! Le modèle vidéo de Bob v2 (2026-12-01, architecture « B pilote, A exécute et vérifie ») : une
//! demande à un modèle qui REGARDE et ÉCOUTE (Gemini), sur un média du projet (visionnage, dossier
//! du média) ou sur le brouillon rendu (relecture). La réponse est un JSON au format imposé
//! (`schema`), jamais une coupe : Rust la recale et la vérifie.
//!
//! Ce crate ne lit aucun média et n'appelle aucun réseau : l'hôte fabrique le proxy, l'envoie et
//! appelle le modèle (`AgentHost::ask_video`). Dans l'app, par le Worker de genez.app (accord
//! vidéo du compte requis) ; dans le banc, directement.

use editor_core::Flicks;
use editor_core::model::Project;
use serde_json::Value;

/// Ce qui est montré au modèle vidéo.
#[derive(Debug, Clone)]
pub enum VideoSource {
    /// Un média du projet, plage en temps du MÉDIA.
    Media {
        media: String,
        from: Flicks,
        to: Flicks,
    },
    /// Le projet rendu tel quel (brouillon de Bob), séquence active, plage de la timeline.
    Render {
        project: Box<Project>,
        from: Flicks,
        to: Flicks,
    },
}

/// Une demande au modèle vidéo.
#[derive(Debug, Clone)]
pub struct VideoAsk {
    pub source: VideoSource,
    /// Consigne en anglais.
    pub prompt: String,
    /// Schéma JSON de la réponse (sortie structurée du modèle).
    pub schema: Value,
    /// Images lues par seconde (1 : contenu ; 2 : voir les coupes).
    pub fps: f64,
}

/// La réponse : le JSON au format du schéma, et son coût réel en dollars.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoAnswer {
    pub json: Value,
    pub usd: f64,
}

/// Message rendu quand l'hôte n'a pas de modèle vidéo (ou pas l'accord de l'utilisateur) : Bob
/// travaille alors en mode local seul (index, transcript, images fixes).
pub const UNAVAILABLE: &str = "the video model is not available here: work from the local index";
