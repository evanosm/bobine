//! Cœur du projet : modèle, temps, Command API, undo. Voir `README.md` et knowledge/02.
//!
//! Règle d'or : rien ici ne touche au disque, au GPU, à l'horloge ou à l'aléatoire
//! pendant l'application d'une commande. C'est ce qui rend l'undo, la preview et
//! le rejeu du journal fiables. (Seul `persist` lit et écrit des fichiers, à la demande.)

pub mod animation;
pub mod apply;
pub mod autolayout;
pub mod behaviors;
pub mod brand;
pub mod camera;
pub(crate) mod caption_commands;
pub mod captions;
mod clip_commands;
pub mod clip_effects;
pub mod command;
pub mod composition;
pub mod crop;
pub mod ducking;
pub mod editor;
mod effect_commands;
pub mod error;
pub mod fades;
pub mod graphics;
pub mod groups;
pub mod ids;
mod invariants;
pub mod keyframes;
pub mod layer_effects;
pub mod lut;
mod markers;
pub mod masks;
pub mod model;
pub mod parenting;
mod paste_attributes;
pub mod path;
pub mod persist;
pub mod playback;
pub mod sequences;
pub mod shapes;
pub mod spatial;
pub mod speed;
pub mod subtitles;
pub mod svg;
pub mod text_animators;
pub mod time;
pub mod transitions;

pub use apply::{Applied, apply_transaction};
pub use command::{Command, Origin, SideEffect, Transaction};
pub use editor::{Editor, HistoryEntry, PreviewDiff};
pub use error::CommandError;
pub use time::{Flicks, Rational};

/// Schéma JSON de `Transaction` et de toutes les commandes. Il sert de définition d'outils
/// pour l'agent IA (knowledge/06) et de contrat public pour les futurs plugins.
/// Écrit dans `schema/commands.json` par `just schema`.
pub fn command_schema_json() -> String {
    let schema = schemars::schema_for!(Transaction);
    // La sérialisation d'un schéma ne peut pas échouer (que des chaînes et des nombres).
    serde_json::to_string_pretty(&schema).unwrap_or_default() + "\n"
}
