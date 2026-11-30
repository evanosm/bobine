//! Kit de marque (2026-11-30, docs/compte/kit-de-marque.md) : logo, police, couleurs, filigrane,
//! carte de fin et look des sous-titres d'un compte, réutilisés d'un projet à l'autre. Le kit vit
//! HORS du projet (`<données>/brand-kits.json`, synchronisé avec le compte) : ce module n'en donne
//! que la forme, la validation et le résumé pour Bob. Rien ici ne lit le disque.
//!
//! Les commandes qui appliquent un kit sur une séquence sont construites par `editor-ai`
//! (`brand.rs`), le même calcul pour le geste de l'app, Bob et le MCP.

use crate::graphics::parse_color;
use crate::model::{MediaInfo, MediaKind};
use crate::svg::VectorInfo;
use serde::{Deserialize, Serialize};
use specta::Type;

/// Version de `brand-kits.json` et de la forme envoyée au serveur.
pub const FORMAT_VERSION: u32 = 1;
/// Longueur maximale d'un nom de kit, d'un texte de filigrane ou de carte de fin (caractères).
pub const MAX_NAME_CHARS: usize = 60;
pub const MAX_TEXT_CHARS: usize = 120;
/// Durée de la carte de fin, en millisecondes (entier : jamais de flottant pour le temps).
pub const END_CARD_MIN_MS: u32 = 500;
pub const END_CARD_MAX_MS: u32 = 10_000;

/// Coin du filigrane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Corner {
    TopLeft,
    #[default]
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "top_left",
            Corner::TopRight => "top_right",
            Corner::BottomLeft => "bottom_left",
            Corner::BottomRight => "bottom_right",
        }
    }
}

/// Ce que montre le filigrane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum WatermarkKind {
    #[default]
    Logo,
    Text,
}

/// Le logo du kit : une image déjà vérifiée et copiée dans les données de l'app (jamais un
/// chemin choisi par Bob ni reçu du serveur tel quel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BrandLogo {
    /// Chemin absolu de la copie locale (`<données>/brand/<empreinte>.<ext>`).
    pub path: String,
    /// Empreinte du fichier (`editor_media::fingerprint`), celle de l'import.
    pub fingerprint: String,
    /// Sondage de l'image (posé tel quel par `SetMediaInfo` à l'import du logo).
    pub info: MediaInfo,
    /// Descriptif d'un logo SVG (posé par `SetMediaVector` à l'import) ; `None` pour une image.
    pub vector: Option<VectorInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct BrandColors {
    /// `#RRGGBB` : fond de la carte de fin, boîtes.
    pub primary: String,
    /// `#RRGGBB` : mot actif des sous-titres, mises en valeur.
    pub accent: String,
    /// `#RRGGBB` : texte des titres et des sous-titres.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct Watermark {
    pub enabled: bool,
    pub kind: WatermarkKind,
    /// Texte du filigrane (`kind: text`), sinon ignoré.
    #[serde(default)]
    pub text: String,
    pub corner: Corner,
    /// Largeur du logo (ou taille du texte) en % de la largeur de la séquence, 3 à 40.
    pub size: f32,
    /// 0,05 à 1.
    pub opacity: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct EndCard {
    pub enabled: bool,
    pub text: String,
    /// Durée en millisecondes (`END_CARD_MIN_MS` à `END_CARD_MAX_MS`).
    pub duration_ms: u32,
}

/// Un kit de marque.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
pub struct BrandKit {
    /// Identifiant (ULID), créé par l'app.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub logo: Option<BrandLogo>,
    /// Famille de police des titres et des sous-titres (embarquée ou du système).
    pub font: String,
    pub colors: BrandColors,
    pub watermark: Watermark,
    pub end_card: EndCard,
    /// Look de sous-titres par défaut (clé de `presets/captions.json`). `None` : celui de Bobine.
    #[serde(default)]
    pub captions_look: Option<String>,
    /// Dernière modification (millisecondes Unix), pour la synchronisation : le plus récent gagne.
    #[serde(default)]
    pub updated_at: i64,
}

/// Le fichier `brand-kits.json` : les kits du compte et celui qui s'applique.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, Type)]
pub struct BrandKits {
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub kits: Vec<BrandKit>,
    /// Le kit actif (lu par Bob, le MCP et le geste « Appliquer le kit »). `None` : le premier.
    #[serde(default)]
    pub active: Option<String>,
}

impl BrandKits {
    /// Le kit actif, sinon le premier.
    pub fn active_kit(&self) -> Option<&BrandKit> {
        self.active
            .as_ref()
            .and_then(|id| self.kits.iter().find(|k| &k.id == id))
            .or(self.kits.first())
    }
}

impl BrandKit {
    /// Un kit neuf aux valeurs de Bobine (logo absent, filigrane de texte coupé).
    pub fn new(id: String, name: String) -> BrandKit {
        BrandKit {
            id,
            name,
            logo: None,
            font: "Montserrat".into(),
            colors: BrandColors {
                primary: "#111111".into(),
                accent: "#FFE600".into(),
                text: "#FFFFFF".into(),
            },
            watermark: Watermark {
                enabled: false,
                kind: WatermarkKind::Logo,
                text: String::new(),
                corner: Corner::TopRight,
                size: 12.0,
                opacity: 0.85,
            },
            end_card: EndCard {
                enabled: false,
                text: String::new(),
                duration_ms: 2_000,
            },
            captions_look: None,
            updated_at: 0,
        }
    }

    /// Ce qui ne va pas dans le kit (reçu de l'UI ou du serveur), en anglais pour le journal.
    /// `None` : kit valide. Le look des sous-titres est vérifié par l'app (la liste est dans
    /// `editor-ai`).
    pub fn problem(&self) -> Option<String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
            return Some(format!("name must be 1 to {MAX_NAME_CHARS} characters"));
        }
        if self.id.is_empty()
            || self.id.len() > 64
            || !self
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Some("id must be 1 to 64 letters, digits, - or _".into());
        }
        let font = self.font.trim();
        if font.is_empty() || font.chars().count() > MAX_NAME_CHARS {
            return Some("font must be a family name".into());
        }
        for (field, color) in [
            ("primary", &self.colors.primary),
            ("accent", &self.colors.accent),
            ("text", &self.colors.text),
        ] {
            // `#RRGGBB` seulement : une transparence n'a pas de sens pour une couleur de marque.
            if color.len() != 7 || parse_color(color).is_none() {
                return Some(format!("color {field} must be #RRGGBB"));
            }
        }
        let w = &self.watermark;
        if !(3.0..=40.0).contains(&w.size) {
            return Some("watermark size must be 3 to 40 (% of the width)".into());
        }
        if !(0.05..=1.0).contains(&w.opacity) {
            return Some("watermark opacity must be 0.05 to 1".into());
        }
        if w.text.chars().count() > MAX_TEXT_CHARS
            || self.end_card.text.chars().count() > MAX_TEXT_CHARS
        {
            return Some(format!("texts are {MAX_TEXT_CHARS} characters at most"));
        }
        if w.enabled && w.kind == WatermarkKind::Text && w.text.trim().is_empty() {
            return Some("a text watermark needs a text".into());
        }
        if w.enabled && w.kind == WatermarkKind::Logo && self.logo.is_none() {
            return Some("a logo watermark needs a logo".into());
        }
        if !(END_CARD_MIN_MS..=END_CARD_MAX_MS).contains(&self.end_card.duration_ms) {
            return Some(format!(
                "end card duration must be {END_CARD_MIN_MS} to {END_CARD_MAX_MS} ms"
            ));
        }
        if self.end_card.enabled && self.end_card.text.trim().is_empty() {
            return Some("an end card needs a text".into());
        }
        if let Some(logo) = &self.logo
            && (logo.info.kind != MediaKind::Image || logo.info.width == 0 || logo.info.height == 0)
        {
            return Some("the logo must be an image".into());
        }
        if let Some(logo) = &self.logo
            && let Some(problem) = logo.vector.as_ref().and_then(crate::svg::vector_problem)
        {
            return Some(problem);
        }
        None
    }

    /// Le kit en une ligne pour Bob et le MCP (anglais, quelques dizaines de tokens).
    pub fn summary(&self) -> String {
        let mut parts = vec![format!("\"{}\"", self.name)];
        parts.push(match &self.logo {
            Some(logo) => format!("logo {}x{}", logo.info.width, logo.info.height),
            None => "no logo".into(),
        });
        parts.push(format!("font {}", self.font));
        parts.push(format!(
            "colors primary {} accent {} text {}",
            self.colors.primary, self.colors.accent, self.colors.text
        ));
        let w = &self.watermark;
        if w.enabled {
            let what = match w.kind {
                WatermarkKind::Logo => "logo".to_string(),
                WatermarkKind::Text => format!("text \"{}\"", w.text),
            };
            parts.push(format!(
                "watermark {what} {} {}% opacity {}",
                w.corner.name(),
                w.size,
                w.opacity
            ));
        }
        if self.end_card.enabled {
            parts.push(format!(
                "end card \"{}\" {} ms",
                self.end_card.text, self.end_card.duration_ms
            ));
        }
        if let Some(look) = &self.captions_look {
            parts.push(format!("captions look {look}"));
        }
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Flicks;
    use crate::Rational;
    use pretty_assertions::assert_eq;

    fn logo() -> BrandLogo {
        BrandLogo {
            path: "/data/brand/abc.png".into(),
            fingerprint: "abc".into(),
            info: MediaInfo {
                kind: MediaKind::Image,
                duration: Flicks::ZERO,
                width: 400,
                height: 200,
                fps: Rational { num: 25, den: 1 },
                audio_streams: 0,
            },
            vector: None,
        }
    }

    #[test]
    fn a_new_kit_is_valid() {
        assert_eq!(BrandKit::new("k1".into(), "Média".into()).problem(), None);
    }

    #[test]
    fn a_kit_with_a_bad_color_or_an_unbounded_watermark_is_refused() {
        let mut kit = BrandKit::new("k1".into(), "Média".into());
        kit.colors.accent = "#FF000080".into();
        assert!(kit.problem().unwrap().contains("accent"));
        let mut kit = BrandKit::new("k1".into(), "Média".into());
        kit.watermark.size = 80.0;
        assert!(kit.problem().is_some());
        let mut kit = BrandKit::new("k1".into(), "Média".into());
        kit.end_card.duration_ms = 60_000;
        assert!(kit.problem().is_some());
    }

    #[test]
    fn a_logo_watermark_needs_a_logo_and_an_end_card_needs_a_text() {
        let mut kit = BrandKit::new("k1".into(), "Média".into());
        kit.watermark.enabled = true;
        assert!(kit.problem().unwrap().contains("logo"));
        kit.logo = Some(logo());
        assert_eq!(kit.problem(), None);
        kit.end_card.enabled = true;
        assert!(kit.problem().unwrap().contains("end card"));
    }

    #[test]
    fn an_id_that_could_be_a_path_is_refused() {
        let kit = BrandKit::new("../x".into(), "Média".into());
        assert!(kit.problem().unwrap().contains("id"));
    }

    #[test]
    fn the_summary_names_what_bob_needs_in_one_line() {
        let mut kit = BrandKit::new("k1".into(), "Le Média".into());
        kit.logo = Some(logo());
        kit.watermark.enabled = true;
        kit.captions_look = Some("news".into());
        assert_eq!(
            kit.summary(),
            "\"Le Média\", logo 400x200, font Montserrat, colors primary #111111 accent #FFE600 \
             text #FFFFFF, watermark logo top_right 12% opacity 0.85, captions look news"
        );
    }

    #[test]
    fn the_active_kit_is_the_chosen_one_or_else_the_first() {
        let mut kits = BrandKits {
            version: FORMAT_VERSION,
            kits: vec![
                BrandKit::new("a".into(), "A".into()),
                BrandKit::new("b".into(), "B".into()),
            ],
            active: None,
        };
        assert_eq!(kits.active_kit().unwrap().id, "a");
        kits.active = Some("b".into());
        assert_eq!(kits.active_kit().unwrap().id, "b");
        kits.active = Some("gone".into());
        assert_eq!(kits.active_kit().unwrap().id, "a");
    }
}
