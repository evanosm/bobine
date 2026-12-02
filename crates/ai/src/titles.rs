//! Titre d'accroche (`apply_preset` `title.hook`, banc 0.8.3 : « titre peu visible », « trop
//! haut ») : une carte lisible construite par Rust, pas des réglages de texte écrits par Bob.
//! Police lourde, blanc sur une boîte presque noire, taille rapportée au cadre, placée sous le
//! centre (16:9) ou au-dessus des sous-titres (9:16), à l'écran assez longtemps pour être lue.
//! Sans animation d'entrée (règle TikTok : posé dès la première image).

use editor_core::Flicks;
use editor_core::model::Sequence;
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

/// Centre vertical du titre, en fraction de la hauteur depuis le haut. 16:9 : sous les visages
/// (yeux vers 30 à 40 %), au-dessus des sous-titres du bas. 9:16 : entre les yeux recadrés à
/// 27 % et les sous-titres (52 à 72 %).
const LANDSCAPE_Y: f64 = 0.64;
const PORTRAIT_Y: f64 = 0.42;
/// Taille du texte : 4,5 % de la largeur en 16:9, 6,5 % de la hauteur en 9:16.
const LANDSCAPE_SIZE: f64 = 0.045;
const PORTRAIT_SIZE: f64 = 0.065;
/// Temps de lecture : 1 s + 0,3 s par mot, entre 2,5 et 5 s (fiches de style : 4 mots tenus
/// 2,5 s ; banc 0.8.3 : « reste affiché trop longtemps » à 3,5 s).
const MIN_S: f64 = 2.5;
const MAX_S: f64 = 5.0;

/// Les commandes du titre : une piste au-dessus de tout (`index: 0`) et la carte de texte.
/// `text` : 3 à 8 mots ; `at` : son début ; `seconds` : durée voulue (sinon le temps de lecture).
pub fn hook(
    sequence: &Sequence,
    text: &str,
    at: Flicks,
    seconds: Option<f64>,
    id_prefix: &str,
) -> Result<Vec<Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("`layout.text` is missing: the hook title (3 to 8 words)".into());
    }
    let (w, h) = (sequence.width as f64, sequence.height as f64);
    let portrait = h > w;
    let size = if portrait {
        h * PORTRAIT_SIZE
    } else {
        w * LANDSCAPE_SIZE
    }
    .round();
    let words = text.split_whitespace().count() as f64;
    let seconds = seconds.unwrap_or(1.0 + 0.3 * words).clamp(MIN_S, MAX_S);
    let duration = (seconds * FLICKS_PER_SECOND as f64).round() as i64;
    let y = if portrait { PORTRAIT_Y } else { LANDSCAPE_Y };
    let track = format!("{id_prefix}-hook-track");
    Ok(vec![
        json!({"type": "AddTrack", "id": track, "kind": "video", "index": 0, "name": "Accroche"}),
        json!({"type": "AddTextClip", "id": format!("{id_prefix}-hook"), "track": track,
            "at": at.0, "duration": duration, "text": text,
            "style": {
                "font_family": "Archivo Black", "font_weight": 400, "font_size": size,
                "fill": {"type": "solid", "color": "#FFFFFF"},
                "background": {"enabled": true, "color": "#0B0B0FE6", "shape": "box",
                    "padding": (size * 0.45).round(), "corner_radius": (size * 0.18).round()},
                "align": "center", "line_height": 1.1, "max_width": (w * if portrait { 0.7 } else { 0.8 }).round()
            },
            // Décalage du centre du cadre, en pixels de séquence (+y vers le bas).
            "position": {"x": 0.0, "y": ((y - 0.5) * h).round()}}),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::Project;

    fn sequence(width: u32, height: u32) -> Sequence {
        let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let mut s = p.active().unwrap().clone();
        s.width = width;
        s.height = height;
        s
    }

    #[test]
    fn a_hook_title_is_a_large_boxed_card_below_the_faces_and_long_enough_to_read() {
        let commands = hook(
            &sequence(1920, 1080),
            "Le vrai frein de l'IA",
            Flicks(0),
            None,
            "ai-1",
        )
        .unwrap();
        assert_eq!(commands[0]["index"], 0);
        let card = &commands[1];
        assert_eq!(card["style"]["font_size"], 86.0);
        assert_eq!(card["style"]["background"]["enabled"], true);
        // Sous le centre en 16:9 (64 % de la hauteur).
        assert_eq!(card["position"]["y"], 151.0);
        // 5 mots : 1 + 1,5 = 2,5 s.
        assert_eq!(card["duration"], 5 * FLICKS_PER_SECOND / 2);
        // En 9:16, au-dessus des sous-titres, plus gros.
        let tall = hook(&sequence(1080, 1920), "Accroche", Flicks(0), None, "ai-1").unwrap();
        assert_eq!(tall[1]["style"]["font_size"], 125.0);
        assert_eq!(tall[1]["position"]["y"], -154.0);
        assert!(hook(&sequence(1080, 1920), " ", Flicks(0), None, "x").is_err());
    }
}
