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

/// Crédits offerts par le parrainage, au parrain et au filleul (docs/compte/credits.md).
pub const REFERRAL_CREDITS: u32 = 250;

impl Plan {
    /// Crédits du mois d'un compte (d'un siège pour `Team`), quand le jeton n'en dit rien
    /// (docs/compte/credits.md, tranché le 2026-11-27, Gratuit à 50 le 2026-11-28). 1 crédit =
    /// 1 centime de dollar de coût réel ; le serveur reste seul juge du solde.
    pub fn default_credits(self) -> u32 {
        match self {
            Plan::Free => 50,
            Plan::Starter => 400,
            Plan::Pro => 1_500,
            Plan::Team => 2_500,
            Plan::Founder => 600,
        }
    }

    /// Kits de marque d'un compte quand le jeton n'en dit rien (décision du 2026-11-30 : UN kit
    /// pour Gratuit et Starter, 10 pour Pro et Fondateur, 50 pour Entreprise : confirmé le 2026-11-30,
    /// docs/compte/kit-de-marque.md). Le serveur reste seul juge.
    pub fn default_brand_kits(self) -> u32 {
        match self {
            Plan::Free | Plan::Starter => 1,
            Plan::Pro | Plan::Founder => 10,
            Plan::Team => 50,
        }
    }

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
    fn monthly_credits_follow_the_offers_decided_on_2026_11_27() {
        assert_eq!(Plan::Free.default_credits(), 50);
        assert_eq!(Plan::Starter.default_credits(), 400);
        assert_eq!(Plan::Pro.default_credits(), 1_500);
        assert_eq!(Plan::Team.default_credits(), 2_500);
        assert_eq!(Plan::Founder.default_credits(), 600);
    }

    #[test]
    fn free_and_starter_get_one_brand_kit_pro_and_team_several() {
        assert_eq!(Plan::Free.default_brand_kits(), 1);
        assert_eq!(Plan::Starter.default_brand_kits(), 1);
        assert!(Plan::Pro.default_brand_kits() > 1);
        assert_eq!(
            Plan::Founder.default_brand_kits(),
            Plan::Pro.default_brand_kits()
        );
        assert!(Plan::Team.default_brand_kits() > 1);
    }

    #[test]
    fn founders_get_the_pro_quota() {
        assert_eq!(Plan::Founder.default_quota(), Plan::Pro.default_quota());
    }

    #[test]
    fn plans_serialize_in_snake_case_like_the_server() {
        assert_eq!(
            serde_json::to_string(&Plan::Founder).unwrap(),
            "\"founder\""
        );
    }
}
