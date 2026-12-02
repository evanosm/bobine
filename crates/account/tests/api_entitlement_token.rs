//! Le jeton de droits signé par l'API (dépôt genez, `src/server/api/entitlement.ts`) passe le vérificateur de l'app.
//! Le jeton de référence est produit par l'API avec une clé de TEST ; `test/api/entitlement.test.ts` du dépôt genez
//! vérifie que l'API produit ce même jeton, octet pour octet. `fixtures/entitlement.json` en est une COPIE : la
//! remplacer par celle de genez à chaque changement des droits. (2026-11-27 : `credits` ajouté et jeton
//! re-signé dans ce dépôt avec la clé de test, en attendant la fixture régénérée par l'API.)
//! (2026-11-30 : `brand_kits` ajouté après `mcp`, re-signé de même ; voir docs/compte/kit-de-marque.md.)
//! (2026-12-01 : fixture RECOPIÉE à l'identique de genez-suite-web, avec `video` ; l'API n'émet pas encore
//! `brand_kits` : l'app prend alors le nombre de l'offre.)

use editor_account::{Access, Plan, Quota, access, decode_public_key, verify};

const FIXTURE: &str = include_str!("fixtures/entitlement.json");

fn fixture_field(name: &str) -> String {
    let json: serde_json::Value = serde_json::from_str(FIXTURE).expect("fixture is JSON");
    json[name]
        .as_str()
        .expect("fixture field is a string")
        .to_string()
}

#[test]
fn a_token_signed_by_the_api_is_accepted_by_the_app() {
    let public_key = decode_public_key(&fixture_field("public_key")).unwrap();
    let claims = verify(&fixture_field("token"), &public_key).unwrap();
    assert_eq!(claims.sub, "11111111-1111-4111-8111-111111111111");
    assert_eq!(claims.plan, Plan::Team);
    assert_eq!(claims.seats, 4);
    // Depuis les crédits, `quota` n'est plus servi qu'en équivalents pour les apps anciennes :
    // demandes = crédits / 5, plus d'heures de rushs ; le stockage reste par siège × 4.
    assert_eq!(
        claims.quota,
        Quota {
            requests: 2500 * 4 / 5,
            edit_hours: 0,
            storage_gb: Plan::Team.default_quota().storage_gb * 4,
        }
    );
    // Crédits du mois : 2 500 par siège.
    assert_eq!(claims.credits, Plan::Team.default_credits() * 4);
    assert_eq!(claims.exp - claims.iat, 7 * 24 * 3600);
    // Kits de marque (2026-11-30) : l'API n'émet pas encore le champ, l'app prend le nombre de l'offre.
    let now = claims.iat + 60;
    assert_eq!(
        access(Some(&fixture_field("token")), &public_key, now).brand_kits(),
        Plan::Team.default_brand_kits()
    );
    // Accord vidéo de Bob (2026-12-01) : le compte de référence l'a donné.
    assert!(claims.video);
}

#[test]
fn a_token_signed_by_the_api_is_active_until_it_expires() {
    let public_key = decode_public_key(&fixture_field("public_key")).unwrap();
    let token = fixture_field("token");
    let claims = verify(&token, &public_key).unwrap();
    let now = claims.iat + 60;
    assert!(matches!(
        access(Some(&token), &public_key, now),
        Access::Active { .. }
    ));
}
