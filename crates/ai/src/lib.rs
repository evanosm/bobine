//! IA du POC (knowledge/06). Voir `README.md`.
//!
//! - `transcript` : transcription locale (whisper.cpp), horodatage au mot ;
//! - `vad` : détection de la parole (Silero, exécuté par whisper.cpp) ;
//! - `silences` : passages à couper et transaction de suppression (fonctions pures) ;
//! - `speakers` : qui parle quand chaque personne a son micro, coupes de caméra (sans modèle) ;
//! - `retakes` : prises ratées (faux départs) repérées dans le transcript (fonctions pures) ;
//! - `faces` : visages détectés en local (YuNet par `tract`), qui suivre ; `reframe` : recadrage
//!   vertical qui les suit (keyframes de position) ;
//! - `track` : suivi d'une zone choisie (corrélation de motif, sans modèle), rendu en objet nul animé ;
//! - `models` : téléchargement des modèles au premier usage ;
//! - `llm` : appels aux LLM en BYOK (Anthropic, OpenAI, API compatibles OpenAI) ;
//! - `queries` : requêtes en lecture seule sur le projet, pour l'agent ;
//! - `look` : `look_sequence`, images composées de la séquence à quelques instants (rendues par l'app) ;
//! - `look_media` : images d'un média du projet, sur la timeline ou non (décodées par l'app) ;
//! - `commands` : catalogue des commandes, schéma exact à la demande (`describe_commands`), décodage ;
//! - `cut_list` : transaction de coupes construite à partir de plages en images (PE-1) ;
//! - `layering` : ordre des pistes des clips graphiques que Bob ajoute (jamais cachés sous une vidéo) ;
//! - `agent` : la boucle demande → réponse ou transaction proposée, validée en dry-run ;
//! - `bob_tools` : outils de Bob v1 (dérush, sélection, habillage de la sélection) et sa liste
//!   d'outils (les outils de montage complet restent au MCP) ;
//! - `derush` : dérush par l'IA (moments, variantes, notes mesurées, tri en un appel) ;
//! - `effects` : effets sur la sélection, un gabarit choisi et réglé en UN appel, construit en Rust ;
//! - `dictation` : dictée à l'agent (transcription d'une phrase au relâchement, V2) ;
//! - `context` : références typées des éléments pointés dans l'interface (puces, V2) ;
//! - `mcp` : les mêmes outils exposés en JSON-RPC à un client MCP externe.

pub mod accents;
pub mod agent;
pub mod assemble;
pub mod bob_tools;
pub mod brand;
pub mod caption_looks;
pub mod captions;
pub mod commands;
pub mod context;
pub mod cut_list;
pub mod derush;
pub mod dictation;
pub mod dossier;
pub mod draw;
pub mod effects;
pub mod faces;
pub mod fix_transcript;
pub mod found;
pub mod joins;
pub mod layering;
pub mod layouts;
pub mod llm;
pub mod look;
pub mod look_media;
pub mod mcp;
pub mod models;
pub mod outline;
pub mod presets;
pub mod queries;
pub mod questions;
pub mod reframe;
pub mod retakes;
pub mod review;
pub mod sfx;
pub mod short_format;
pub mod signals;
pub mod silences;
pub mod speakers;
pub mod staged;
pub mod style;
pub mod takes;
pub mod titles;
pub mod track;
pub mod track_null;
pub mod transcript;
pub mod vad;
pub mod video;
pub mod voice;
pub mod watch;

/// Envoie les messages de whisper.cpp dans les logs de l'app (`tracing`) au lieu de la
/// console. À appeler une fois au démarrage.
pub fn init_logging() {
    whisper_rs::install_logging_hooks();
}
