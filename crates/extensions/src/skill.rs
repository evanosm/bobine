//! Skill : des consignes pour Bob (Markdown), ajoutées à son prompt quand le skill est actif.
//! Un skill n'exécute rien : Bob propose, l'utilisateur applique (comme toute demande).

use crate::error::ExtError;

/// Assez pour une façon de monter détaillée, pas assez pour noyer le prompt de Bob.
pub const MAX_SKILL_BYTES: usize = 16 * 1024;
/// Skills actifs pris en compte à la fois.
pub const MAX_ACTIVE_SKILLS: usize = 5;

/// Les consignes d'un skill, vérifiées : UTF-8, taille plafonnée, sans caractère de contrôle
/// autre que retour à la ligne et tabulation.
pub fn parse_skill(bytes: &[u8]) -> Result<String, ExtError> {
    if bytes.len() > MAX_SKILL_BYTES {
        return Err(ExtError::invalid("skill", "16 KB at most"));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| ExtError::invalid("skill", "not UTF-8"))?;
    if text
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t' && c != '\r')
    {
        return Err(ExtError::invalid(
            "skill",
            "control characters are not allowed",
        ));
    }
    let text = text.trim();
    if text.is_empty() {
        return Err(ExtError::invalid("skill", "empty"));
    }
    Ok(text.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skill_is_plain_text_with_a_size_limit() {
        assert_eq!(
            parse_skill(b"  Rythme TikTok : plans de 2 s.\n").unwrap(),
            "Rythme TikTok : plans de 2 s."
        );
        assert!(parse_skill(&vec![b'a'; MAX_SKILL_BYTES + 1]).is_err());
        assert!(parse_skill(b"\x00bad").is_err());
        assert!(parse_skill(b"   ").is_err());
        assert!(parse_skill(&[0xff, 0xfe]).is_err());
    }
}
