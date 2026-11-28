//! IA du POC (knowledge/06). Voir `README.md`.
//!
//! - `transcript` : transcription locale (whisper.cpp), horodatage au mot ;
//! - `vad` : détection de la parole (Silero, exécuté par whisper.cpp) ;
//! - `silences` : passages à couper et transaction de suppression (fonctions pures) ;
//! - `retakes` : prises ratées (faux départs) repérées dans le transcript (fonctions pures) ;
//! - `models` : téléchargement des modèles au premier usage ;
//! - `llm` : appels aux LLM en BYOK (Anthropic, OpenAI, API compatibles OpenAI) ;
//! - `queries` : requêtes en lecture seule sur le projet, pour l'agent ;
//! - `look` : `look_sequence`, images composées de la séquence à quelques instants (rendues par l'app) ;
//! - `commands` : catalogue des commandes, schéma exact à la demande (`describe_commands`), décodage ;
//! - `cut_list` : transaction de coupes construite à partir de plages en images (PE-1) ;
//! - `layering` : ordre des pistes des clips graphiques que Bob ajoute (jamais cachés sous une vidéo) ;
//! - `agent` : la boucle demande → réponse ou transaction proposée, validée en dry-run ;
//! - `dictation` : dictée à l'agent (transcription d'une phrase au relâchement, V2) ;
//! - `context` : références typées des éléments pointés dans l'interface (puces, V2) ;
//! - `mcp` : les mêmes outils exposés en JSON-RPC à un client MCP externe.

pub mod agent;
pub mod assemble;
pub mod captions;
pub mod commands;
pub mod context;
pub mod cut_list;
pub mod dictation;
pub mod layering;
pub mod llm;
pub mod look;
pub mod mcp;
pub mod models;
pub mod outline;
pub mod presets;
pub mod queries;
pub mod retakes;
pub mod review;
pub mod signals;
pub mod silences;
pub mod transcript;
pub mod vad;
pub mod watch;

/// Envoie les messages de whisper.cpp dans les logs de l'app (`tracing`) au lieu de la
/// console. À appeler une fois au démarrage.
pub fn init_logging() {
    whisper_rs::install_logging_hooks();
}
