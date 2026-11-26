//! Identifiants des objets du projet.
//!
//! Ce sont des chaînes (ULID en pratique). Ils sont générés AVANT le dispatch et portés par
//! les commandes, jamais inventés dans `apply` : c'est ce qui rend une commande rejouable à
//! l'identique sur une autre machine (déterminisme, knowledge/02).
//!
//! Quand une commande crée plusieurs objets liés (un clip vidéo et son audio, les deux moitiés
//! d'une coupe…), seul l'id principal est fourni ; les autres en sont **dérivés** par
//! `derive` (`"<id>.a1"`, `"<id>.2"`…). C'est une fonction pure de la commande : le
//! déterminisme est conservé.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Génère un nouvel identifiant unique (ULID : triable par date de création).
/// À appeler côté UI, IA ou app, avant de construire une commande. Jamais dans `apply`.
pub fn new_id() -> String {
    ulid::Ulid::generate().to_string()
}

// `macro_rules!` définit une macro : ici, elle écrit pour nous la même petite struct pour
// chaque type d'id. Sans elle, il faudrait copier ce bloc 9 fois. Chaque type d'id est
// distinct pour que le compilateur refuse de passer un `TrackId` là où on attend un `ClipId`.
macro_rules! define_id {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(
            Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash,
            Serialize, Deserialize, JsonSchema, Type,
        )]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            pub fn new(value: impl Into<String>) -> Self {
                $name(value.into())
            }

            /// Id dérivé de celui-ci, ex. `"01J…".derive("a1")` → `"01J….a1"`.
            pub fn derive(&self, suffix: impl std::fmt::Display) -> Self {
                $name(format!("{}.{}", self.0, suffix))
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

define_id!(
    /// Project id.
    ProjectId
);
define_id!(
    /// Media asset id (an imported file).
    MediaId
);
define_id!(
    /// Sequence id.
    SequenceId
);
define_id!(
    /// Track id.
    TrackId
);
define_id!(
    /// Clip id.
    ClipId
);
define_id!(
    /// Link id: clips sharing a link (video + its audio) move, trim and split together.
    LinkId
);
define_id!(
    /// Marker id.
    MarkerId
);
define_id!(
    /// Id of a range marked on a media (favorite, rejected or in/out points).
    RangeId
);
define_id!(
    /// Transition id (a transition on a cut between two clips, V4).
    TransitionId
);
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derived_ids_are_deterministic() {
        let id = ClipId::new("abc");
        assert_eq!(id.derive("a1"), ClipId::new("abc.a1"));
        assert_eq!(id.derive(2), id.derive(2));
    }

    #[test]
    fn new_ids_are_unique() {
        assert_ne!(new_id(), new_id());
    }

    #[test]
    fn ids_serialize_as_plain_strings() {
        assert_eq!(
            serde_json::to_string(&TrackId::new("t1")).unwrap(),
            "\"t1\""
        );
    }
}
