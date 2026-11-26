use serde::Serialize;
use specta::Type;

/// Erreur d'une extension, avec un `code` stable que l'UI traduit (`extensions.errors.<code>`).
#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Type)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum ExtError {
    /// Manifeste ou fichier refusé : `field` dit lequel, `message` pourquoi (en anglais, pour le
    /// développeur ; l'UI montre un texte traduit et ce détail en petit).
    #[error("invalid {field}: {message}")]
    Invalid { field: String, message: String },
    /// Paquet trop gros, trop de fichiers, archive illisible.
    #[error("package refused: {message}")]
    Package { message: String },
    /// Signature absente ou fausse (paquet non publié par la marketplace).
    #[error("signature refused")]
    Signature,
    /// Extension inconnue du registre.
    #[error("extension {id} is not installed")]
    NotInstalled { id: String },
    /// Lecture ou écriture sur le disque.
    #[error("disk: {message}")]
    Io { message: String },
    /// Marketplace injoignable ou réponse inattendue.
    #[error("network: {message}")]
    Network { message: String },
    /// Ce build n'a pas d'adresse de marketplace (développement sans `.env.app`).
    #[error("marketplace unavailable in this build")]
    Unavailable,
}

impl ExtError {
    pub fn invalid(field: &str, message: impl Into<String>) -> ExtError {
        ExtError::Invalid {
            field: field.to_owned(),
            message: message.into(),
        }
    }

    pub fn package(message: impl Into<String>) -> ExtError {
        ExtError::Package {
            message: message.into(),
        }
    }

    pub fn io(error: impl std::fmt::Display) -> ExtError {
        ExtError::Io {
            message: error.to_string(),
        }
    }

    /// Le champ refusé, pour les tests et l'UI.
    pub fn field(&self) -> Option<&str> {
        match self {
            ExtError::Invalid { field, .. } => Some(field),
            _ => None,
        }
    }
}
