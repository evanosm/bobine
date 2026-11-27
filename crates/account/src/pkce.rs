//! PKCE (RFC 7636) : prouve que celui qui échange le code est celui qui a lancé la connexion,
//! sans secret embarqué dans l'app (client public, RFC 8252).

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::rand::{SecureRandom, SystemRandom};

/// Un couple vérificateur / défi, à usage unique.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pkce {
    pub verifier: String,
    pub challenge: String,
}

/// Défi S256 : base64url(SHA-256(vérificateur)).
pub fn challenge_for(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(digest(&SHA256, verifier.as_bytes()).as_ref())
}

/// Nouveau vérificateur (32 octets aléatoires, 43 caractères) et son défi.
pub fn new_pkce() -> Pkce {
    let verifier = random_token(32);
    let challenge = challenge_for(&verifier);
    Pkce {
        verifier,
        challenge,
    }
}

/// Jeton aléatoire en base64url (état anti-CSRF, chemin de retour unique).
pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    // Le générateur du système ne peut échouer que si l'OS n'a plus d'entropie : on s'arrête net.
    SystemRandom::new()
        .fill(&mut buf)
        .expect("générateur aléatoire du système indisponible");
    URL_SAFE_NO_PAD.encode(buf)
}

/// UUID v4 aléatoire (`8-4-4-4-12` en hexadécimal) : l'identifiant d'une demande à Bob
/// (`x-bobine-demand-id`, que le proxy n'accepte que sous cette forme).
pub fn random_uuid() -> String {
    let mut b = [0u8; 16];
    SystemRandom::new()
        .fill(&mut b)
        .expect("générateur aléatoire du système indisponible");
    // Version 4 (aléatoire) et variante RFC 4122 : les bits que tout lecteur d'UUID vérifie.
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn the_challenge_is_the_base64url_sha256_of_the_verifier() {
        // Valeur de référence calculée hors de Rust :
        // printf '%s' <vérificateur> | openssl dgst -sha256 -binary | openssl base64 | tr '+/' '-_' | tr -d '='
        assert_eq!(
            challenge_for("dBjftJeZ4CVP-mJ0kzc3iV7ou2ijCxyMH7-JQKSMwaw"),
            "K_xnkauS9pFCzZ_yAni15R9eTRQHhQ0f95vZhzurLTs"
        );
    }

    #[test]
    fn a_demand_id_is_a_unique_version_4_uuid() {
        let id = random_uuid();
        let parts: Vec<&str> = id.split('-').collect();
        assert_eq!(
            parts.iter().map(|p| p.len()).collect::<Vec<_>>(),
            [8, 4, 4, 4, 12]
        );
        assert!(id.chars().all(|c| c == '-' || c.is_ascii_hexdigit()));
        assert!(parts[2].starts_with('4'));
        assert!(matches!(
            parts[3].chars().next(),
            Some('8' | '9' | 'a' | 'b')
        ));
        assert_ne!(id, random_uuid());
    }

    #[test]
    fn a_new_verifier_is_long_enough_and_unique() {
        let a = new_pkce();
        let b = new_pkce();
        // La RFC demande 43 à 128 caractères.
        assert_eq!(a.verifier.len(), 43);
        assert_ne!(a.verifier, b.verifier);
        assert_eq!(a.challenge, challenge_for(&a.verifier));
    }
}
