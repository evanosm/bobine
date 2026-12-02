//! Comptes Bobine (V8, knowledge/13) : offres, quotas, jeton de droits vérifié hors ligne et
//! connexion (requêtes construites ici, envoyées par l'app). Sans réseau, sans Tauri, sans stockage :
//! l'app garde session et jeton dans le trousseau.

pub mod auth;
pub mod brand;
pub mod consent;
pub mod entitlement;
pub mod gpu;
pub mod media;
pub mod pkce;
pub mod plan;
pub mod share;
pub mod video;

pub use auth::{ApiRequest, AuthConfig, AuthError, Method, OAuthProvider, Session};
pub use entitlement::{
    Access, CLOCK_TOLERANCE_SECONDS, Claims, FreeReason, GRACE_SECONDS, TokenError, access,
    decode_public_key, trusted_now, verify,
};
pub use plan::{Plan, Quota, REFERRAL_CREDITS};
