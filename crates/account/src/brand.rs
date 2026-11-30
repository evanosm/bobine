//! Kits de marque du compte (docs/compte/kit-de-marque.md) : requêtes vers l'API et lecture de
//! ses réponses. Le kit voyage en JSON (forme de `editor_core::brand::BrandKit`, sans le chemin
//! local du logo) ; le logo à part, en base64, vérifié des deux côtés (type par les premiers
//! octets, taille plafonnée). Sans réseau ici : l'app envoie.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use crate::auth::{ApiRequest, AuthConfig, AuthError, Method};
use crate::gpu::{request, trim};

/// Taille maximale d'un logo (octets), dans l'app comme sur le serveur.
pub const LOGO_MAX_BYTES: usize = 1024 * 1024;
/// Plus grand côté d'un logo (pixels).
pub const LOGO_MAX_SIDE: u32 = 4096;

/// Un id de kit sûr dans une adresse et un nom de fichier (lettres, chiffres, `-`, `_`).
pub fn is_kit_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Le type d'une image de logo d'après ses premiers octets : PNG, JPEG, WebP ou SVG (texte
/// seul : pas de `.svgz`), jamais GIF animé. `None` : refusé. Un SVG doit encore passer
/// `svg_problem` (ici, seulement la reconnaissance du type).
pub fn logo_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else if looks_like_svg(bytes) {
        Some("image/svg+xml")
    } else {
        None
    }
}

/// Du texte (BOM et blancs permis) qui commence par `<` et ouvre une balise `<svg` dans ses
/// premiers octets.
fn looks_like_svg(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(2048)];
    let head = head.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(head);
    let trimmed = head.trim_ascii_start();
    trimmed.first() == Some(&b'<') && trimmed.windows(4).any(|w| w.eq_ignore_ascii_case(b"<svg"))
}

/// Ce qui rend un SVG de logo inacceptable, ou `None`. Jamais exécuté chez nous (rendu statique
/// par `editor_media::parse_svg`), mais il est renvoyé au serveur et peut être servi : on refuse
/// script, `foreignObject`, entités, gestionnaires `on…=`, `@import` et toute référence qui
/// n'est pas interne (`#id`) ou une image `data:` PNG / JPEG.
pub fn svg_problem(bytes: &[u8]) -> Option<&'static str> {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Some("an SVG logo must be UTF-8 text");
    };
    let text = text.to_ascii_lowercase();
    if text.contains("<script") || text.contains("<foreignobject") {
        return Some("an SVG logo has no script nor foreignObject");
    }
    if text.contains("<!entity") || text.contains("@import") {
        return Some("an SVG logo has no entity nor import");
    }
    if has_event_handler(&text) {
        return Some("an SVG logo has no event handler");
    }
    let internal = |value: &str| {
        value.starts_with('#')
            || value.starts_with("data:image/png")
            || value.starts_with("data:image/jpeg")
    };
    // `href="…"` et `xlink:href="…"` (même motif), puis `url(…)` des styles et attributs.
    for value in attribute_values(&text, "href") {
        if !internal(value) {
            return Some("an SVG logo has no external link");
        }
    }
    for value in function_values(&text, "url(") {
        if !internal(value) {
            return Some("an SVG logo has no external link");
        }
    }
    None
}

/// Un attribut `on…=` (`onclick`, `onload`…) : un blanc, `on`, des lettres, puis `=`.
fn has_event_handler(text: &str) -> bool {
    text.match_indices("on").any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let rest = &text[i + 2..];
        let name = rest.chars().take_while(|c| c.is_ascii_alphabetic()).count();
        before.is_some_and(|c| c.is_ascii_whitespace() || c == '"' || c == '\'')
            && name > 0
            && rest[name..].trim_start().starts_with('=')
    })
}

/// Valeurs entre guillemets des attributs `name=` (minuscules déjà).
fn attribute_values<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    for (i, _) in text.match_indices(name) {
        let rest = text[i + name.len()..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            out.push(rest);
            continue;
        };
        let rest = &rest[1..];
        out.push(rest.split(quote).next().unwrap_or("").trim());
    }
    out
}

/// Début de ce qui suit chaque `url(` (guillemets retirés).
fn function_values<'a>(text: &'a str, open: &str) -> Vec<&'a str> {
    text.match_indices(open)
        .map(|(i, _)| {
            text[i + open.len()..]
                .trim_start()
                .trim_start_matches(['"', '\''])
                .trim_start()
        })
        .collect()
}

/// Extension de fichier d'un type accepté.
pub fn logo_extension(content_type: &str) -> Option<&'static str> {
    match content_type {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/webp" => Some("webp"),
        "image/svg+xml" => Some("svg"),
        _ => None,
    }
}

/// Type d'un fichier de logo d'après son extension (celle que `logo_extension` a choisie).
pub fn logo_content_type(extension: &str) -> Option<&'static str> {
    match extension {
        "png" => Some("image/png"),
        "jpg" => Some("image/jpeg"),
        "webp" => Some("image/webp"),
        "svg" => Some("image/svg+xml"),
        _ => None,
    }
}

fn kits_url(config: &AuthConfig) -> String {
    format!("{}/v1/me/brand-kits", trim(&config.api_url))
}

/// `GET /v1/me/brand-kits` : `{ kits, active, limit }`.
pub fn list(config: &AuthConfig, token: &str) -> ApiRequest {
    request(Method::Get, kits_url(config), token, None)
}

/// `PUT /v1/me/brand-kits/:id` : crée ou remplace un kit (sans son logo).
pub fn put_kit(config: &AuthConfig, token: &str, id: &str, kit: &Value) -> ApiRequest {
    request(
        Method::Put,
        format!("{}/{id}", kits_url(config)),
        token,
        Some(kit.clone()),
    )
}

/// `DELETE /v1/me/brand-kits/:id` (logo compris).
pub fn delete_kit(config: &AuthConfig, token: &str, id: &str) -> ApiRequest {
    request(
        Method::Delete,
        format!("{}/{id}", kits_url(config)),
        token,
        None,
    )
}

/// `PUT /v1/me/brand-kits/active` `{ id }`.
pub fn set_active(config: &AuthConfig, token: &str, id: &str) -> ApiRequest {
    request(
        Method::Put,
        format!("{}/active", kits_url(config)),
        token,
        Some(json!({ "id": id })),
    )
}

/// `PUT /v1/me/brand-kits/:id/logo` `{ content_type, data_base64 }`. `Err` : image refusée avant
/// tout envoi (type ou taille).
pub fn put_logo(
    config: &AuthConfig,
    token: &str,
    id: &str,
    bytes: &[u8],
) -> Result<ApiRequest, AuthError> {
    let content_type = check_logo(bytes)?;
    Ok(request(
        Method::Put,
        format!("{}/{id}/logo", kits_url(config)),
        token,
        Some(json!({ "content_type": content_type, "data_base64": STANDARD.encode(bytes) })),
    ))
}

/// `GET /v1/me/brand-kits/:id/logo` : `{ content_type, data_base64 }`.
pub fn get_logo(config: &AuthConfig, token: &str, id: &str) -> ApiRequest {
    request(
        Method::Get,
        format!("{}/{id}/logo", kits_url(config)),
        token,
        None,
    )
}

fn check_logo(bytes: &[u8]) -> Result<&'static str, AuthError> {
    if bytes.len() > LOGO_MAX_BYTES {
        return Err(AuthError::BadResponse("logo too large".into()));
    }
    let kind = logo_type(bytes)
        .ok_or_else(|| AuthError::BadResponse("logo must be PNG, JPEG, WebP or SVG".into()))?;
    if kind == "image/svg+xml"
        && let Some(problem) = svg_problem(bytes)
    {
        return Err(AuthError::BadResponse(problem.into()));
    }
    Ok(kind)
}

/// Les kits du compte lus sur l'API.
#[derive(Debug, Clone, PartialEq)]
pub struct RemoteKits {
    /// Chaque kit en JSON (forme de `BrandKit`, `logo` = `{ fingerprint, width, height,
    /// content_type }` ou `null`), validé par l'app.
    pub kits: Vec<Value>,
    pub active: Option<String>,
    /// Nombre de kits permis par l'offre (le serveur fait foi).
    pub limit: Option<u32>,
}

pub fn parse_list(body: &Value) -> Result<RemoteKits, AuthError> {
    let kits = body
        .get("kits")
        .and_then(Value::as_array)
        .ok_or_else(|| AuthError::BadResponse("missing kits".into()))?
        .iter()
        .filter(|k| k.get("id").and_then(Value::as_str).is_some_and(is_kit_id))
        .cloned()
        .collect();
    Ok(RemoteKits {
        kits,
        active: body
            .get("active")
            .and_then(Value::as_str)
            .filter(|id| is_kit_id(id))
            .map(String::from),
        limit: body
            .get("limit")
            .and_then(Value::as_u64)
            .map(|n| n.min(1000) as u32),
    })
}

/// Lit un logo téléchargé et le vérifie comme un logo choisi sur la machine. Le type annoncé par
/// le serveur n'est pas cru : seuls les octets comptent.
pub fn parse_logo(body: &Value) -> Result<(&'static str, Vec<u8>), AuthError> {
    let data = body
        .get("data_base64")
        .and_then(Value::as_str)
        .ok_or_else(|| AuthError::BadResponse("missing data_base64".into()))?;
    // Base64 d'un fichier au plafond : 4/3 de sa taille, on refuse avant de décoder.
    if data.len() > LOGO_MAX_BYTES / 3 * 4 + 8 {
        return Err(AuthError::BadResponse("logo too large".into()));
    }
    let bytes = STANDARD
        .decode(data)
        .map_err(|e| AuthError::BadResponse(e.to_string()))?;
    let kind = check_logo(&bytes)?;
    Ok((kind, bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn config() -> AuthConfig {
        AuthConfig {
            supabase_url: "https://x.supabase.co".into(),
            anon_key: "anon".into(),
            api_url: "https://genez.app/api/".into(),
        }
    }

    const PNG: [u8; 12] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];

    #[test]
    fn kit_requests_follow_the_documented_routes() {
        let r = list(&config(), "tok");
        assert_eq!(r.method, Method::Get);
        assert_eq!(r.url, "https://genez.app/api/v1/me/brand-kits");
        let r = put_kit(&config(), "tok", "k1", &json!({"id": "k1"}));
        assert_eq!(r.method, Method::Put);
        assert_eq!(r.url, "https://genez.app/api/v1/me/brand-kits/k1");
        let r = set_active(&config(), "tok", "k1");
        assert_eq!(r.url, "https://genez.app/api/v1/me/brand-kits/active");
        assert_eq!(r.body, Some(json!({"id": "k1"})));
        let r = delete_kit(&config(), "tok", "k1");
        assert_eq!(r.method, Method::Delete);
        let r = put_logo(&config(), "tok", "k1", &PNG).unwrap();
        assert_eq!(r.url, "https://genez.app/api/v1/me/brand-kits/k1/logo");
        assert_eq!(r.body.as_ref().unwrap()["content_type"], "image/png");
    }

    #[test]
    fn only_png_jpeg_webp_and_svg_logos_under_the_size_cap_are_accepted() {
        assert_eq!(logo_type(&PNG), Some("image/png"));
        assert_eq!(logo_type(&[0xFF, 0xD8, 0xFF, 0xE0]), Some("image/jpeg"));
        assert_eq!(logo_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        assert_eq!(
            logo_type(b"<?xml version=\"1.0\"?>\n<svg xmlns=\"x\"/>"),
            Some("image/svg+xml")
        );
        assert_eq!(logo_type(b"<html><body>hi</body></html>"), None);
        assert_eq!(logo_type(b"GIF89a"), None);
        assert!(put_logo(&config(), "tok", "k1", b"<html/>").is_err());
        let r = put_logo(&config(), "tok", "k1", b"<svg xmlns=\"x\"><rect/></svg>").unwrap();
        assert_eq!(r.body.as_ref().unwrap()["content_type"], "image/svg+xml");
        let mut big = PNG.to_vec();
        big.resize(LOGO_MAX_BYTES + 1, 0);
        assert!(put_logo(&config(), "tok", "k1", &big).is_err());
    }

    #[test]
    fn an_svg_logo_with_script_external_link_entity_or_handler_is_refused() {
        let bad = [
            &br#"<svg xmlns="x"><script>alert(1)</script></svg>"#[..],
            br#"<svg xmlns="x"><foreignObject/></svg>"#,
            br#"<svg xmlns="x"><image href="https://evil.test/a.png"/></svg>"#,
            br#"<svg xmlns="x"><image xlink:href = 'file:///etc/passwd'/></svg>"#,
            br#"<svg xmlns="x"><rect style="fill:url(http://evil.test/x)"/></svg>"#,
            br#"<svg xmlns="x" onload="alert(1)"/>"#,
            br#"<!DOCTYPE svg [<!ENTITY a "b">]><svg xmlns="x">&a;</svg>"#,
            br#"<svg xmlns="x"><style>@import url(//evil.test/a.css);</style></svg>"#,
        ];
        for svg in bad {
            assert!(
                put_logo(&config(), "tok", "k1", svg).is_err(),
                "{}",
                String::from_utf8_lossy(svg)
            );
        }
    }

    #[test]
    fn a_simple_svg_logo_with_internal_references_passes() {
        let svg = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10">
            <defs><linearGradient id="g"/></defs>
            <rect width="10" height="10" fill="url(#g)"/><use href="#g"/>
            <image href="data:image/png;base64,AAAA"/></svg>"##;
        assert_eq!(svg_problem(svg), None);
        assert!(put_logo(&config(), "tok", "k1", svg).is_ok());
    }

    #[test]
    fn a_downloaded_logo_is_judged_by_its_bytes_not_by_its_announced_type() {
        let body = json!({"content_type": "image/png", "data_base64": STANDARD.encode(b"<html/>")});
        assert!(parse_logo(&body).is_err());
        let body = json!({"content_type": "text/html", "data_base64": STANDARD.encode(PNG)});
        assert_eq!(parse_logo(&body).unwrap().0, "image/png");
    }

    #[test]
    fn kits_with_an_unsafe_id_are_dropped_from_the_list() {
        let body = json!({"kits": [{"id": "k1"}, {"id": "../etc"}, {"name": "no id"}],
            "active": "../x", "limit": 10});
        let list = parse_list(&body).unwrap();
        assert_eq!(list.kits, vec![json!({"id": "k1"})]);
        assert_eq!(list.active, None);
        assert_eq!(list.limit, Some(10));
    }
}
