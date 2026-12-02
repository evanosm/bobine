//! Jeton de droits (knowledge/13, §8) : un JWT signé en EdDSA (Ed25519) par l'API Bobine,
//! vérifié hors ligne avec la clé publique embarquée dans l'app.
//!
//! Le jeton sert à l'affichage et au hors-ligne, jamais à autoriser une dépense : le serveur
//! décompte lui-même chaque demande.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::signature::{ED25519, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::plan::{Plan, Quota};

/// Après l'expiration du jeton, l'app garde l'offre 7 jours sans réseau.
pub const GRACE_SECONDS: i64 = 7 * 24 * 3600;

/// Ce que dit un jeton valide.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Claims {
    /// Identifiant du compte.
    pub sub: String,
    pub plan: Plan,
    /// Sièges (Entreprise) ; 1 pour les autres offres.
    pub seats: u32,
    /// Quota total du compte pour la période (sièges compris). Ancienne unité, encore émise
    /// pour les apps d'avant les crédits ; l'app ne l'affiche plus.
    pub quota: Quota,
    /// Crédits du mois du compte (sièges compris). `serde(default)` : un jeton émis avant les
    /// crédits se relit avec 0, et le solde vient alors de `/v1/me/usage`.
    #[serde(default)]
    pub credits: u32,
    /// Fin de la période d'abonnement en cours (secondes Unix).
    pub period_end: i64,
    /// Le serveur MCP local est ouvert à ce compte (liste privée côté serveur, knowledge/13 §2).
    /// `serde(default)` : un jeton émis avant ce champ vaut « non ».
    #[serde(default)]
    pub mcp: bool,
    /// Nombre de kits de marque permis (docs/compte/kit-de-marque.md). `serde(default)` : un jeton
    /// émis avant ce champ vaut 0, et l'app prend alors le nombre de l'offre (`Access::brand_kits`).
    #[serde(default)]
    pub brand_kits: u32,
    /// Accord vidéo de Bob (2026-12-01) : le compte permet que ses rushes soient analysés par
    /// Gemini (routes `/api/video/*`). `serde(default)` : un jeton émis avant ce champ vaut « non ».
    #[serde(default)]
    pub video: bool,
    /// Émission et expiration du jeton (secondes Unix).
    pub iat: i64,
    pub exp: i64,
}

/// Pourquoi un jeton est refusé.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("malformed token")]
    Malformed,
    #[error("unsupported algorithm")]
    Algorithm,
    #[error("bad signature")]
    Signature,
}

/// Pourquoi l'app retombe sur l'offre gratuite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FreeReason {
    NoAccount,
    /// Jeton expiré depuis plus que la période de grâce.
    Expired,
    /// Jeton falsifié ou illisible.
    Invalid,
}

/// L'offre effective de l'app à un instant donné.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Access {
    Active {
        claims: Claims,
    },
    /// Jeton expiré mais encore dans la période de grâce (pas de réseau pour le renouveler).
    Grace {
        claims: Claims,
        seconds_left: i64,
    },
    Free {
        reason: FreeReason,
    },
}

impl Access {
    /// L'offre à appliquer : celle du jeton tant qu'il est actif ou en grâce.
    pub fn plan(&self) -> Plan {
        match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.plan,
            Access::Free { .. } => Plan::Free,
        }
    }

    /// Le serveur MCP est ouvert : droit du jeton, actif ou en grâce (hors ligne, il reste ouvert).
    pub fn mcp(&self) -> bool {
        match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.mcp,
            Access::Free { .. } => false,
        }
    }

    /// Le modèle vidéo de Bob est permis : accord vidéo du compte, jeton actif ou en grâce. Le
    /// serveur revérifie l'accord à chaque appel ; sans lui, Bob travaille en local seul.
    pub fn video(&self) -> bool {
        match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.video,
            Access::Free { .. } => false,
        }
    }

    /// Le jeton doit être celui de l'utilisateur connecté : le jeton d'un autre compte (fichier copié,
    /// session changée) ne donne rien. Sans utilisateur connecté, aucune offre.
    pub fn bound_to(self, user_id: Option<&str>) -> Access {
        let sub = match &self {
            Access::Active { claims } | Access::Grace { claims, .. } => &claims.sub,
            Access::Free { .. } => return self,
        };
        if user_id == Some(sub.as_str()) {
            self
        } else {
            Access::Free {
                reason: FreeReason::Invalid,
            }
        }
    }

    /// Le quota à afficher.
    pub fn quota(&self) -> Quota {
        match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.quota,
            Access::Free { .. } => Plan::Free.default_quota(),
        }
    }

    /// Kits de marque permis : le nombre du jeton, sinon celui de l'offre (jeton d'avant ce
    /// droit, ou pas de jeton). Jamais moins d'un : le kit sert aussi sans compte.
    pub fn brand_kits(&self) -> u32 {
        let given = match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.brand_kits,
            Access::Free { .. } => 0,
        };
        if given > 0 {
            given
        } else {
            self.plan().default_brand_kits()
        }
    }

    /// Crédits du mois selon le jeton (0 pour un jeton d'avant les crédits).
    pub fn credits(&self) -> u32 {
        match self {
            Access::Active { claims } | Access::Grace { claims, .. } => claims.credits,
            Access::Free { .. } => Plan::Free.default_credits(),
        }
    }
}

#[derive(Deserialize)]
struct Header {
    alg: String,
}

/// Clé publique Ed25519 embarquée (32 octets, en base64url sans remplissage).
pub fn decode_public_key(text: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD
        .decode(text.trim())
        .ok()
        .filter(|key| key.len() == 32)
}

/// Vérifie la signature et lit les droits. Ne regarde PAS l'expiration (voir `access`).
pub fn verify(token: &str, public_key: &[u8]) -> Result<Claims, TokenError> {
    let parts: Vec<&str> = token.trim().split('.').collect();
    let [header, payload, signature] = parts[..] else {
        return Err(TokenError::Malformed);
    };
    let header: Header = decode_json(header)?;
    // Seul EdDSA est accepté : refuse en particulier `none` et les HMAC (attaque par confusion d'algorithme).
    if header.alg != "EdDSA" {
        return Err(TokenError::Algorithm);
    }
    let signature = URL_SAFE_NO_PAD
        .decode(signature)
        .map_err(|_| TokenError::Malformed)?;
    let signed = format!("{header_b64}.{payload}", header_b64 = parts[0]);
    UnparsedPublicKey::new(&ED25519, public_key)
        .verify(signed.as_bytes(), &signature)
        .map_err(|_| TokenError::Signature)?;
    decode_json(payload)
}

/// Recul d'horloge toléré (réglage de l'heure, changement de fuseau mal fait).
pub const CLOCK_TOLERANCE_SECONDS: i64 = 600;

/// L'heure à utiliser pour juger l'expiration : si l'horloge est revenue en arrière de plus que la
/// tolérance par rapport à la plus haute heure déjà vue, on garde cette dernière (reculer l'horloge
/// ne prolonge ni le jeton ni la grâce).
pub fn trusted_now(now: i64, highest_seen: i64) -> i64 {
    if now + CLOCK_TOLERANCE_SECONDS < highest_seen {
        highest_seen
    } else {
        now
    }
}

/// L'offre effective, avec la période de grâce. `now` en secondes Unix (passé en paramètre pour les tests).
pub fn access(token: Option<&str>, public_key: &[u8], now: i64) -> Access {
    let Some(token) = token else {
        return Access::Free {
            reason: FreeReason::NoAccount,
        };
    };
    let claims = match verify(token, public_key) {
        Ok(claims) => claims,
        Err(_) => {
            return Access::Free {
                reason: FreeReason::Invalid,
            };
        }
    };
    if now < claims.exp {
        return Access::Active { claims };
    }
    let seconds_left = claims.exp + GRACE_SECONDS - now;
    if seconds_left > 0 {
        Access::Grace {
            claims,
            seconds_left,
        }
    } else {
        Access::Free {
            reason: FreeReason::Expired,
        }
    }
}

// `T: DeserializeOwned` : le type lu ne garde aucune référence vers la chaîne décodée.
fn decode_json<T: serde::de::DeserializeOwned>(part: &str) -> Result<T, TokenError> {
    let bytes = URL_SAFE_NO_PAD
        .decode(part)
        .map_err(|_| TokenError::Malformed)?;
    serde_json::from_slice(&bytes).map_err(|_| TokenError::Malformed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    const NOW: i64 = 1_795_000_000;

    fn key_pair() -> Ed25519KeyPair {
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).unwrap();
        Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap()
    }

    fn claims(plan: Plan, exp: i64) -> Claims {
        Claims {
            sub: "acc_1".into(),
            plan,
            seats: 1,
            quota: plan.default_quota(),
            credits: plan.default_credits(),
            period_end: exp + 30 * 24 * 3600,
            mcp: false,
            brand_kits: 0,
            video: false,
            iat: exp - GRACE_SECONDS,
            exp,
        }
    }

    #[test]
    fn the_mcp_server_is_open_only_to_accounts_the_server_listed() {
        let keys = key_pair();
        let public = keys.public_key().as_ref().to_vec();
        let plain = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW + 3600));
        assert!(!access(Some(&plain), &public, NOW).mcp());
        let listed = Claims {
            mcp: true,
            ..claims(Plan::Free, NOW + 3600)
        };
        assert!(access(Some(&sign(&keys, "EdDSA", &listed)), &public, NOW).mcp());
        assert!(!access(None, &public, NOW).mcp());
    }

    #[test]
    fn a_token_issued_before_the_mcp_right_existed_means_no_mcp() {
        let keys = key_pair();
        let mut old = serde_json::to_value(claims(Plan::Pro, NOW + 3600)).unwrap();
        old.as_object_mut().unwrap().remove("mcp");
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&old).unwrap());
        let signed = format!("{header}.{payload}");
        let signature = URL_SAFE_NO_PAD.encode(keys.sign(signed.as_bytes()).as_ref());
        let claims = verify(&format!("{signed}.{signature}"), keys.public_key().as_ref()).unwrap();
        assert!(!claims.mcp);
    }

    #[test]
    fn a_token_carrying_the_removed_plugins_right_is_still_accepted() {
        let keys = key_pair();
        let mut sent = serde_json::to_value(claims(Plan::Pro, NOW + 3600)).unwrap();
        sent["plugins"] = serde_json::json!(true);
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&sent).unwrap());
        let signed = format!("{header}.{payload}");
        let signature = URL_SAFE_NO_PAD.encode(keys.sign(signed.as_bytes()).as_ref());
        let claims = verify(&format!("{signed}.{signature}"), keys.public_key().as_ref()).unwrap();
        assert_eq!(claims.plan, Plan::Pro);
    }

    #[test]
    fn a_token_issued_before_credits_is_still_accepted_with_zero_credits() {
        let keys = key_pair();
        let mut sent = serde_json::to_value(claims(Plan::Pro, NOW + 3600)).unwrap();
        sent.as_object_mut().unwrap().remove("credits");
        let header = URL_SAFE_NO_PAD.encode(r#"{"alg":"EdDSA","typ":"JWT"}"#);
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&sent).unwrap());
        let signed = format!("{header}.{payload}");
        let signature = URL_SAFE_NO_PAD.encode(keys.sign(signed.as_bytes()).as_ref());
        let token = format!("{signed}.{signature}");
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(access.plan(), Plan::Pro);
        assert_eq!(access.credits(), 0);
    }

    #[test]
    fn brand_kits_come_from_the_token_or_else_from_the_plan() {
        let keys = key_pair();
        let public = keys.public_key().as_ref().to_vec();
        // Jeton d'avant le droit (0) : le nombre de l'offre.
        let old = sign(&keys, "EdDSA", &claims(Plan::Starter, NOW + 3600));
        assert_eq!(access(Some(&old), &public, NOW).brand_kits(), 1);
        let given = Claims {
            brand_kits: 3,
            ..claims(Plan::Pro, NOW + 3600)
        };
        let token = sign(&keys, "EdDSA", &given);
        assert_eq!(access(Some(&token), &public, NOW).brand_kits(), 3);
        // Sans compte : un kit, gardé sur la machine.
        assert_eq!(access(None, &public, NOW).brand_kits(), 1);
    }

    #[test]
    fn the_video_model_needs_the_video_consent_of_the_account() {
        let keys = key_pair();
        let public = keys.public_key().as_ref().to_vec();
        let plain = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW + 3600));
        assert!(!access(Some(&plain), &public, NOW).video());
        let agreed = Claims {
            video: true,
            ..claims(Plan::Free, NOW + 3600)
        };
        assert!(access(Some(&sign(&keys, "EdDSA", &agreed)), &public, NOW).video());
        assert!(!access(None, &public, NOW).video());
    }

    #[test]
    fn a_token_with_credits_gives_its_monthly_credits() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Starter, NOW + 3600));
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(access.credits(), 400);
        assert_eq!(
            super::access(None, keys.public_key().as_ref(), NOW).credits(),
            50
        );
    }

    // Fabrique un jeton comme le ferait l'API Bobine.
    fn sign(keys: &Ed25519KeyPair, alg: &str, claims: &Claims) -> String {
        let header = URL_SAFE_NO_PAD.encode(format!(r#"{{"alg":"{alg}","typ":"JWT"}}"#));
        let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).unwrap());
        let signed = format!("{header}.{payload}");
        let signature = URL_SAFE_NO_PAD.encode(keys.sign(signed.as_bytes()).as_ref());
        format!("{signed}.{signature}")
    }

    #[test]
    fn a_valid_token_gives_its_plan_and_quota() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW + 3600));
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(access.plan(), Plan::Pro);
        assert_eq!(access.quota(), Plan::Pro.default_quota());
        assert!(matches!(access, Access::Active { .. }));
    }

    #[test]
    fn no_token_means_free_without_account() {
        let keys = key_pair();
        assert_eq!(
            access(None, keys.public_key().as_ref(), NOW),
            Access::Free {
                reason: FreeReason::NoAccount
            }
        );
    }

    #[test]
    fn a_token_signed_by_another_key_is_refused() {
        let token = sign(&key_pair(), "EdDSA", &claims(Plan::Pro, NOW + 3600));
        let other = key_pair();
        assert_eq!(
            verify(&token, other.public_key().as_ref()),
            Err(TokenError::Signature)
        );
        assert_eq!(
            access(Some(&token), other.public_key().as_ref(), NOW),
            Access::Free {
                reason: FreeReason::Invalid
            }
        );
    }

    #[test]
    fn a_tampered_payload_is_refused() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Starter, NOW + 3600));
        let forged =
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims(Plan::Team, NOW + 3600)).unwrap());
        let parts: Vec<&str> = token.split('.').collect();
        let tampered = format!("{}.{forged}.{}", parts[0], parts[2]);
        assert_eq!(
            verify(&tampered, keys.public_key().as_ref()),
            Err(TokenError::Signature)
        );
    }

    #[test]
    fn an_algorithm_other_than_eddsa_is_refused() {
        let keys = key_pair();
        let token = sign(&keys, "none", &claims(Plan::Pro, NOW + 3600));
        assert_eq!(
            verify(&token, keys.public_key().as_ref()),
            Err(TokenError::Algorithm)
        );
    }

    #[test]
    fn a_malformed_token_is_refused() {
        let keys = key_pair();
        assert_eq!(
            verify("pas-un-jeton", keys.public_key().as_ref()),
            Err(TokenError::Malformed)
        );
        assert_eq!(
            verify("a.b.c", keys.public_key().as_ref()),
            Err(TokenError::Malformed)
        );
    }

    #[test]
    fn an_expired_token_is_still_honoured_during_the_grace_period() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW - 3600));
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(access.plan(), Plan::Pro);
        assert!(
            matches!(access, Access::Grace { seconds_left, .. } if seconds_left == GRACE_SECONDS - 3600)
        );
    }

    #[test]
    fn a_token_of_another_account_gives_nothing() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW + 3600));
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(access.clone().bound_to(Some("acc_1")).plan(), Plan::Pro);
        assert_eq!(access.clone().bound_to(Some("acc_2")).plan(), Plan::Free);
        assert_eq!(access.bound_to(None).plan(), Plan::Free);
    }

    #[test]
    fn turning_the_clock_back_does_not_extend_the_grace_period() {
        let keys = key_pair();
        let exp = NOW - GRACE_SECONDS + 3600;
        let token = sign(&keys, "EdDSA", &claims(Plan::Pro, exp));
        // Vu juste après la fin de la grâce, puis horloge reculée d'un jour.
        let seen = exp + GRACE_SECONDS + 10;
        let rolled_back = seen - 24 * 3600;
        assert!(matches!(
            access(Some(&token), keys.public_key().as_ref(), rolled_back),
            Access::Grace { .. }
        ));
        let now = trusted_now(rolled_back, seen);
        assert_eq!(
            access(Some(&token), keys.public_key().as_ref(), now),
            Access::Free {
                reason: FreeReason::Expired
            }
        );
    }

    #[test]
    fn a_small_clock_step_back_is_tolerated() {
        assert_eq!(trusted_now(1000 - 60, 1000), 940);
        assert_eq!(trusted_now(1000 + 5, 1000), 1005);
    }

    #[test]
    fn a_token_expired_beyond_the_grace_period_falls_back_to_free() {
        let keys = key_pair();
        let token = sign(&keys, "EdDSA", &claims(Plan::Pro, NOW - GRACE_SECONDS - 1));
        let access = access(Some(&token), keys.public_key().as_ref(), NOW);
        assert_eq!(
            access,
            Access::Free {
                reason: FreeReason::Expired
            }
        );
        assert_eq!(access.quota(), Plan::Free.default_quota());
    }
}
