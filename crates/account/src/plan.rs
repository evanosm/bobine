//! Offres et quotas (knowledge/13, §2). Les quotas par défaut servent à l'affichage hors ligne ;
//! le serveur reste seul juge de ce qui est consommé.

use serde::{Deserialize, Serialize};
use specta::Type;

/// L'offre d'un compte. Sans compte ou sans droit valide : `Free`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Plan {
    Free,
    Starter,
    Pro,
    /// Entreprise : quotas par siège, mis en commun.
    Team,
    /// Prévente : le Pro à prix bloqué.
    Founder,
}

/// Ce qu'une offre donne par mois. Des unités que l'utilisateur comprend, jamais des jetons.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Quota {
    /// Demandes à l'agent.
    pub requests: u32,
    /// Heures de rushes montées par l'IA.
    pub edit_hours: u32,
    /// Stockage cloud, en Go.
    pub storage_gb: u32,
}

impl Plan {
    /// Quota d'un compte (ou d'un siège pour `Team`) quand le serveur n'a rien dit d'autre.
    pub fn default_quota(self) -> Quota {
        match self {
            Plan::Free => Quota {
                requests: 15,
                edit_hours: 0,
                storage_gb: 0,
            },
            Plan::Starter => Quota {
                requests: 60,
                edit_hours: 2,
                storage_gb: 10,
            },
            Plan::Pro | Plan::Founder => Quota {
                requests: 200,
                edit_hours: 8,
                storage_gb: 200,
            },
            Plan::Team => Quota {
                requests: 300,
                edit_hours: 12,
                storage_gb: 500,
            },
        }
    }

    /// Le montage IA (rushes vers montage) est réservé aux offres payantes.
    pub fn can_edit_with_ai(self) -> bool {
        self != Plan::Free
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn default_quotas_follow_the_offers_of_the_business_brief() {
        assert_eq!(
            Plan::Free.default_quota(),
            Quota {
                requests: 15,
                edit_hours: 0,
                storage_gb: 0
            }
        );
        assert_eq!(
            Plan::Starter.default_quota(),
            Quota {
                requests: 60,
                edit_hours: 2,
                storage_gb: 10
            }
        );
        assert_eq!(
            Plan::Pro.default_quota(),
            Quota {
                requests: 200,
                edit_hours: 8,
                storage_gb: 200
            }
        );
        assert_eq!(
            Plan::Team.default_quota(),
            Quota {
                requests: 300,
                edit_hours: 12,
                storage_gb: 500
            }
        );
    }

    #[test]
    fn founders_get_the_pro_quota() {
        assert_eq!(Plan::Founder.default_quota(), Plan::Pro.default_quota());
    }

    #[test]
    fn only_paid_plans_can_edit_with_ai() {
        assert!(!Plan::Free.can_edit_with_ai());
        assert!(Plan::Starter.can_edit_with_ai());
        assert!(Plan::Founder.can_edit_with_ai());
    }

    #[test]
    fn plans_serialize_in_snake_case_like_the_server() {
        assert_eq!(
            serde_json::to_string(&Plan::Founder).unwrap(),
            "\"founder\""
        );
    }
}
