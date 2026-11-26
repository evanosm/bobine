//! Thème : des valeurs pour les tokens de `ui/src/styles/tokens.css`, en clair et en sombre.
//! Liste FERMÉE de tokens (couleurs, teinte des gris, rayons) et valeurs vérifiées une à une :
//! une valeur passe telle quelle dans une propriété CSS, elle ne doit rien pouvoir y injecter
//! (`;`, `}`, `url(`, `@import`…). Rien d'autre que ces tokens ne change.

use crate::error::ExtError;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::BTreeMap;

/// Plafonds : un thème qui en demande plus n'est pas un thème.
const MAX_TOKENS: usize = 200;
const MAX_VALUE: usize = 80;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Theme {
    /// Token (`--color-bg`) → valeur CSS, pour le thème clair.
    #[serde(default)]
    pub light: BTreeMap<String, String>,
    /// Idem pour le thème sombre.
    #[serde(default)]
    pub dark: BTreeMap<String, String>,
}

impl Theme {
    pub fn parse(json: &[u8]) -> Result<Theme, ExtError> {
        let theme: Theme =
            serde_json::from_slice(json).map_err(|e| ExtError::invalid("theme", e.to_string()))?;
        if theme.light.is_empty() && theme.dark.is_empty() {
            return Err(ExtError::invalid("theme", "no token"));
        }
        if theme.light.len() + theme.dark.len() > MAX_TOKENS {
            return Err(ExtError::invalid("theme", "too many tokens"));
        }
        for (token, value) in theme.light.iter().chain(&theme.dark) {
            check_token(token, value)?;
        }
        Ok(theme)
    }
}

/// Un token permis et une valeur sûre pour lui.
fn check_token(token: &str, value: &str) -> Result<(), ExtError> {
    let value = value.trim();
    let ok = if token.starts_with("--color-") && is_name(&token[8..]) {
        is_color(value)
    } else if token == "--gray-hue" || token == "--gray-chroma" {
        value
            .parse::<f32>()
            .is_ok_and(|v| v.is_finite() && (0.0..=360.0).contains(&v))
    } else if token.starts_with("--radius-") && is_name(&token[9..]) {
        is_length(value)
    } else {
        return Err(ExtError::invalid(
            "theme",
            format!("token `{token}` cannot be themed"),
        ));
    };
    if !ok || value.len() > MAX_VALUE {
        return Err(ExtError::invalid(
            "theme",
            format!("`{token}`: value `{value}` is not allowed"),
        ));
    }
    Ok(())
}

fn is_name(rest: &str) -> bool {
    !rest.is_empty()
        && rest
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// `#abc`, `#aabbcc(dd)`, `oklch(…)`, `rgb(…)`, `rgba(…)`, `hsl(…)`, `transparent`,
/// `var(--color-…)` : chiffres, espaces, `.`, `%`, `,`, `/`, `-` dans les parenthèses, rien d'autre.
fn is_color(value: &str) -> bool {
    if value == "transparent" {
        return true;
    }
    if let Some(hex) = value.strip_prefix('#') {
        return matches!(hex.len(), 3 | 4 | 6 | 8) && hex.chars().all(|c| c.is_ascii_hexdigit());
    }
    if let Some(inner) = value
        .strip_prefix("var(--color-")
        .and_then(|v| v.strip_suffix(')'))
    {
        return is_name(inner);
    }
    ["oklch(", "rgb(", "rgba(", "hsl(", "hsla("]
        .iter()
        .any(|prefix| {
            value
                .strip_prefix(prefix)
                .and_then(|v| v.strip_suffix(')'))
                .is_some_and(|inner| {
                    !inner.trim().is_empty()
                        && inner.chars().all(|c| {
                            c.is_ascii_digit()
                                || " .%,/-".contains(c)
                                || c == 'd'
                                || c == 'e'
                                || c == 'g'
                        })
                })
        })
}

/// `12px`, `0.5rem`, `0` ; 64 px au plus (un rayon, pas une mise en page).
fn is_length(value: &str) -> bool {
    if value == "0" {
        return true;
    }
    let number = value
        .strip_suffix("px")
        .map(|n| (n, 1.0))
        .or_else(|| value.strip_suffix("rem").map(|n| (n, 16.0)));
    number.is_some_and(|(n, scale)| {
        n.parse::<f32>()
            .is_ok_and(|v| v.is_finite() && v >= 0.0 && v * scale <= 64.0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(light: serde_json::Value) -> Result<Theme, ExtError> {
        Theme::parse(serde_json::json!({ "light": light }).to_string().as_bytes())
    }

    #[test]
    fn colors_gray_tint_and_radii_can_be_themed() {
        let t = theme(serde_json::json!({
            "--color-bg": "#fdfaf7",
            "--color-accent": "oklch(64.8% 0.238 21.6)",
            "--color-fg-muted": "rgba(20, 20, 20, 0.7)",
            "--color-surface": "var(--color-neutral-50)",
            "--gray-hue": "40",
            "--radius-md": "10px"
        }))
        .unwrap();
        assert_eq!(t.light.len(), 6);
    }

    #[test]
    fn a_value_that_could_inject_css_is_refused() {
        for value in [
            "red; background: url(https://x)",
            "#fff}body{display:none",
            "oklch(1 0 0) !important",
            "url(x)",
            "expression(alert(1))",
            "var(--color-bg), url(x)",
        ] {
            assert!(
                theme(serde_json::json!({ "--color-bg": value })).is_err(),
                "{value}"
            );
        }
    }

    #[test]
    fn tokens_outside_the_closed_list_are_refused() {
        for token in [
            "--font-sans",
            "--spacing-panel",
            "--dur-fast",
            "color",
            "--color-",
            "--color-Bg",
        ] {
            assert!(
                theme(serde_json::json!({ token: "#fff" })).is_err(),
                "{token}"
            );
        }
        assert!(theme(serde_json::json!({ "--radius-md": "200px" })).is_err());
        assert!(Theme::parse(b"{}").is_err());
    }
}
