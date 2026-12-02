//! Format des vidéos courtes donné par les skills (banc 0.8.3, 2026-12-01) : avec un skill TikTok
//! coché, un extrait sortait en 16:9 sans sous-titres quand Bob l'oubliait. Le skill le dit dans
//! son en-tête (`skill.md`), Rust le garantit sur `assemble` et `cut_list` : 9:16 (1080×1920),
//! recadrage sur le visage et sous-titres au look du style, sauf si Bob a écrit le contraire.
//!
//! En-tête d'un skill, avant les consignes (retiré du texte donné à Bob) :
//!
//! ```text
//! ---
//! short_video: vertical
//! captions: podcast
//! ---
//! ```
//!
//! `short_video` : `vertical` (9:16) ou `keep` (format de la séquence). `captions` : `auto` (look
//! par défaut), le nom d'un look de `presets/captions.json`, ou `none`. Plusieurs skills : `keep`
//! l'emporte sur `vertical`, `none` sur un look, un look sur `auto`.

use editor_core::Flicks;
use serde_json::{Value, json};

/// Au-delà, le résultat d'un `cut_list` n'est pas une vidéo courte (nettoyage d'une longue vidéo).
pub const MAX_SHORT_S: i64 = 180;

/// Sous-titres voulus par les skills.
#[derive(Debug, Clone, PartialEq)]
pub enum Captions {
    /// Look par défaut (celui du kit de marque s'il y en a un).
    Auto,
    Look(String),
    None,
}

/// Ce que les skills cochés demandent pour une vidéo courte.
#[derive(Debug, Clone, PartialEq)]
pub struct ShortFormat {
    pub vertical: bool,
    pub captions: Option<Captions>,
}

/// L'en-tête `---` … `---` d'un skill (paires `clé: valeur`) et le reste du texte.
pub fn front_matter(text: &str) -> (Vec<(String, String)>, &str) {
    let Some(rest) = text.strip_prefix("---\n") else {
        return (Vec::new(), text);
    };
    let Some(end) = rest.find("\n---") else {
        return (Vec::new(), text);
    };
    let pairs = rest[..end]
        .lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
        .collect();
    // Le texte reprend après la ligne `---` de fin.
    let body = rest[end + 4..].trim_start_matches(['\n', '\r']);
    (pairs, body)
}

/// Le format commun aux skills donnés (leurs textes complets), `None` si aucun n'en parle.
pub fn of_skills<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<ShortFormat> {
    let (mut vertical, mut keep, mut captions) = (false, false, None::<Captions>);
    for text in texts {
        for (key, value) in front_matter(text).0 {
            match (key.as_str(), value.as_str()) {
                ("short_video", "vertical") => vertical = true,
                ("short_video", "keep") => keep = true,
                ("captions", wanted) => {
                    let next = match wanted {
                        "auto" => Captions::Auto,
                        "none" => Captions::None,
                        look => Captions::Look(look.to_string()),
                    };
                    // `none` > un look > `auto`.
                    let rank = |c: &Captions| match c {
                        Captions::Auto => 0,
                        Captions::Look(_) => 1,
                        Captions::None => 2,
                    };
                    if captions.as_ref().is_none_or(|c| rank(&next) >= rank(c)) {
                        captions = Some(next);
                    }
                }
                _ => {}
            }
        }
    }
    let vertical = vertical && !keep;
    (vertical || captions.is_some()).then_some(ShortFormat { vertical, captions })
}

/// Un `cut_list` dont le résultat dure au plus `MAX_SHORT_S` et raccourcit la séquence : un
/// extrait (« 45 s sur le meilleur moment »), pas le nettoyage d'une longue vidéo.
pub fn is_extract(before: Flicks, after: Flicks) -> bool {
    after < before && after <= Flicks::from_seconds(MAX_SHORT_S)
}

/// L'entrée d'`assemble` ou de `cut_list` complétée : `captions` si Bob n'en a rien dit (un
/// `false` écrit est respecté), et le passage en 9:16 si la séquence est horizontale et que les
/// `commands` ne changent pas déjà le format.
pub fn complete(input: &Value, format: &ShortFormat, horizontal: bool) -> Value {
    let mut out = input.clone();
    if input.get("captions").is_none() {
        match &format.captions {
            Some(Captions::Auto) => out["captions"] = json!(true),
            Some(Captions::Look(look)) => out["captions"] = json!({"look": look}),
            Some(Captions::None) | None => {}
        }
    }
    let commands = input
        .get("commands")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let resized = commands
        .iter()
        .any(|c| c["type"] == "SetSequenceSettings" && c.get("height").is_some());
    if format.vertical && horizontal && !resized {
        let mut commands = commands;
        commands.insert(
            0,
            json!({"type": "SetSequenceSettings", "width": 1080, "height": 1920, "conform": "fill"}),
        );
        out["commands"] = json!(commands);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TIKTOK: &str = "---\nshort_video: vertical\ncaptions: auto\n---\nShort vertical video.";
    const PODCAST: &str = "---\ncaptions: podcast\n---\nPodcast clip.";

    #[test]
    fn the_skill_header_is_read_and_removed_from_the_instructions() {
        let (pairs, body) = front_matter(TIKTOK);
        assert_eq!(pairs.len(), 2);
        assert_eq!(body, "Short vertical video.");
        // Sans en-tête, le texte reste entier.
        assert_eq!(front_matter("Rules.").1, "Rules.");
    }

    #[test]
    fn a_style_look_wins_over_auto_and_none_wins_over_a_look() {
        let format = of_skills([TIKTOK, PODCAST]).unwrap();
        assert!(format.vertical);
        assert_eq!(format.captions, Some(Captions::Look("podcast".into())));
        let silent = of_skills([PODCAST, TIKTOK, "---\ncaptions: none\n---\n"]).unwrap();
        assert_eq!(silent.captions, Some(Captions::None));
        assert_eq!(of_skills(["Rules without header."]), None);
    }

    #[test]
    fn an_extract_gets_vertical_format_and_captions_unless_bob_said_otherwise() {
        let format = of_skills([TIKTOK, PODCAST]).unwrap();
        let input = json!({"label": "x", "commands": []});
        let done = complete(&input, &format, true);
        assert_eq!(done["captions"]["look"], "podcast");
        assert_eq!(done["commands"][0]["height"], 1920);
        // Bob a refusé les sous-titres et passé lui-même en 9:16 : rien n'est ajouté.
        let asked = json!({"captions": false, "commands": [
            {"type": "SetSequenceSettings", "width": 1080, "height": 1920, "conform": "fit"}]});
        let kept = complete(&asked, &format, true);
        assert_eq!(kept["captions"], false);
        assert_eq!(kept["commands"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn only_a_short_result_counts_as_an_extract() {
        let s = Flicks::from_seconds;
        assert!(is_extract(s(2700), s(45)));
        assert!(!is_extract(s(300), s(250)));
        assert!(!is_extract(s(45), s(45)));
    }
}
