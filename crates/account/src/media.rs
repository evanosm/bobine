//! Médias libres de droits (2026-12-01) : la recherche de Bob passe par l'API du site, qui
//! interroge Openverse, Wikimedia Commons, Pexels et Pixabay avec ses propres clés (jamais dans
//! l'app). Ici, la requête seulement ; l'app l'envoie, `editor_ai::found` relit la réponse.

use crate::auth::{ApiRequest, AuthConfig, Method};
use crate::gpu::{request, trim};

/// `GET /media/search?q=&kind=photo|video|audio[&orientation=landscape|portrait|square]`,
/// réservé aux comptes connectés (Bearer = session).
pub fn search(
    config: &AuthConfig,
    token: &str,
    query: &str,
    kind: &str,
    orientation: Option<&str>,
) -> ApiRequest {
    let mut params = form_urlencoded::Serializer::new(String::new());
    params.append_pair("q", query).append_pair("kind", kind);
    if let Some(orientation) = orientation {
        params.append_pair("orientation", orientation);
    }
    let url = format!("{}/media/search?{}", trim(&config.api_url), params.finish());
    let mut built = request(Method::Get, url, token, None);
    // Un GET sans corps : pas de type de contenu.
    built.headers.retain(|(name, _)| name != "content-type");
    built
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://x.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    #[test]
    fn the_search_is_a_signed_get_with_the_query_encoded() {
        let built = search(
            &config(),
            "jwt",
            "café & croissant",
            "photo",
            Some("portrait"),
        );
        assert_eq!(built.method, Method::Get);
        assert_eq!(
            built.url,
            "https://genez.app/api/media/search?q=caf%C3%A9+%26+croissant&kind=photo&orientation=portrait"
        );
        assert!(
            built
                .headers
                .contains(&("authorization".into(), "Bearer jwt".into()))
        );
        assert!(built.body.is_none());
    }

    #[test]
    fn without_orientation_the_parameter_is_left_out() {
        let built = search(&config(), "jwt", "rain", "audio", None);
        assert!(built.url.ends_with("?q=rain&kind=audio"), "{}", built.url);
    }
}
