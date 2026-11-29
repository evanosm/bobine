//! Extensions de Bobine (lot P1 du plan `docs/plugins/plan-v1.md`) : plugins, thèmes et skills.
//! Voir `README.md`.
//!
//! - `manifest` : `bobine.json`, validé (identifiant, chemins, permissions, contributions) ;
//! - `package` : fichiers d'un paquet (dossier ou zip), plafonds, empreinte, signature Ed25519 ;
//! - `registry` : extensions installées sur le disque, activation, désinstallation ;
//! - `theme` : tokens de couleur d'un thème, liste fermée et valeurs vérifiées ;
//! - `skill` : consignes d'un skill pour Bob ;
//! - `native` : protocole des programmes natifs (lot P4), pur ;
//! - `worker` : processus d'un programme natif (lancement, délai, arrêt), sans politique.
//! - `resources` : ressources déclarées (validation, rangement, données durables) ; `download` :
//!   leur téléchargement vérifié (lot 0.6.6-R).

pub mod download;
pub mod error;
pub mod manifest;
pub mod native;
pub mod package;
pub mod resources;

pub use error::ExtError;
pub use manifest::{ExtensionKind, Manifest, Permission};
pub use package::Package;
pub mod registry;
pub mod skill;
pub mod theme;
pub mod worker;

pub use registry::{Installed, Registry, Source};
pub use theme::Theme;
