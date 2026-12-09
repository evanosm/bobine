//! Pages HyperFrames (0.9, lot 2b) : lues comme un média vidéo, sans FFmpeg ni navigateur.
//!
//! Une page reçue est hostile : fichier local régulier, taille plafonnée, aucun script exécuté
//! ici. On lit seulement l'élément racine (premier élément qui porte `data-composition-id`) :
//! `data-duration` (secondes), `data-width`, `data-height`, et `data-composition-variables`
//! (réglages déclarés, JSON). Les réglages mal formés sont ignorés, comme le fait HyperFrames.

use crate::MediaError;
use crate::probe::{ProbeInfo, VideoStreamInfo};
use editor_core::composition::{
    CompositionInfo, CompositionValue, CompositionVariable, EnumOption, VariableKind, info_problem,
};
use editor_core::{Flicks, Rational};
use serde::Serialize;
use serde_json::Value;
use specta::Type;
use std::path::Path;

/// Taille d'une page lue, au plus (les médias qu'elle cite sont à côté, pas dedans).
pub const MAX_PAGE_BYTES: u64 = 16 * 1024 * 1024;
/// Plus grand côté et plus longue durée acceptés.
const MAX_SIDE: u32 = 8192;
const MAX_SECONDS: f64 = 3600.0;
/// Cadence du rendu HyperFrames par défaut (la page ne la déclare pas).
const FPS: u32 = 30;

/// Pourquoi une page est refusée : un code stable, traduit par l'UI (`errors.media.composition_refused.*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CompositionRefusal {
    /// Page de plus de 16 Mo.
    TooBig,
    /// Pas de racine HyperFrames, ou durée ou taille absente ou hors bornes.
    NotAComposition,
    /// Réglages déclarés hors bornes (trop nombreux, textes trop longs, ids en double).
    BadSettings,
}

impl std::fmt::Display for CompositionRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            CompositionRefusal::TooBig => "larger than 16 MB",
            CompositionRefusal::NotAComposition => "not a HyperFrames composition",
            CompositionRefusal::BadSettings => "settings out of bounds",
        })
    }
}

pub fn is_composition(path: &Path) -> bool {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(extension.as_str(), "html" | "htm")
}

/// Lit une page HyperFrames locale : le média vidéo qu'elle décrit et ses réglages.
pub fn probe_composition(path: &Path) -> Result<(ProbeInfo, CompositionInfo), MediaError> {
    crate::check_local_file(path)?;
    let refuse = |reason| MediaError::CompositionRefused {
        path: path.to_owned(),
        reason,
    };
    let size = std::fs::metadata(path)
        .map_err(|e| MediaError::Open {
            path: path.to_owned(),
            message: e.to_string(),
        })?
        .len();
    if size > MAX_PAGE_BYTES {
        return Err(refuse(CompositionRefusal::TooBig));
    }
    let bytes = std::fs::read(path).map_err(|e| MediaError::Open {
        path: path.to_owned(),
        message: e.to_string(),
    })?;
    read_page(&String::from_utf8_lossy(&bytes)).map_err(refuse)
}

/// Le média et les réglages décrits par le texte d'une page.
pub fn read_page(html: &str) -> Result<(ProbeInfo, CompositionInfo), CompositionRefusal> {
    let root = root_attributes(html).ok_or(CompositionRefusal::NotAComposition)?;
    let get = |name: &str| {
        root.iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    };
    let side = |name| {
        get(name)
            .and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|n| (1..=MAX_SIDE).contains(n))
    };
    let (Some(width), Some(height)) = (side("data-width"), side("data-height")) else {
        return Err(CompositionRefusal::NotAComposition);
    };
    let seconds = get("data-duration")
        .and_then(|v| v.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s > 0.0 && *s <= MAX_SECONDS)
        .ok_or(CompositionRefusal::NotAComposition)?;
    let fps = Rational::new_unchecked(FPS, 1);
    // Seule conversion depuis un flottant : la durée lue, arrondie à l'image de la cadence.
    let duration = Flicks::from_frame((seconds * f64::from(FPS)).round() as i64, fps);
    let info = CompositionInfo {
        variables: get("data-composition-variables")
            .map(variables)
            .unwrap_or_default(),
    };
    if info_problem(&info).is_some() {
        return Err(CompositionRefusal::BadSettings);
    }
    let probe = ProbeInfo {
        duration,
        video: Some(VideoStreamInfo {
            width,
            height,
            fps,
            codec: "hyperframes".into(),
            pixel_format: "rgba".into(),
            rotation_degrees: 0,
            variable_frame_rate: false,
            hdr: false,
            color: Default::default(),
        }),
        audio_stream_count: 0,
    };
    Ok((probe, info))
}

/// Réglages déclarés (JSON de HyperFrames) ; une déclaration mal formée est ignorée.
fn variables(json: &str) -> Vec<CompositionVariable> {
    let Ok(Value::Array(items)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    items.iter().filter_map(variable).collect()
}

fn variable(v: &Value) -> Option<CompositionVariable> {
    let text = |key: &str| v.get(key)?.as_str().map(str::to_owned);
    let number = |key: &str| v.get(key).and_then(Value::as_f64);
    let default = v.get("default")?;
    let (kind, default) = match v.get("type")?.as_str()? {
        "string" => (
            VariableKind::String,
            CompositionValue::Text(default.as_str()?.into()),
        ),
        "color" => (
            VariableKind::Color,
            CompositionValue::Text(default.as_str()?.into()),
        ),
        "number" => (
            VariableKind::Number {
                min: number("min"),
                max: number("max"),
                step: number("step"),
            },
            CompositionValue::Number(default.as_f64()?),
        ),
        "boolean" => (
            VariableKind::Boolean,
            CompositionValue::Bool(default.as_bool()?),
        ),
        "enum" => {
            let options = v
                .get("options")?
                .as_array()?
                .iter()
                .filter_map(|o| match o {
                    Value::String(s) => Some(EnumOption {
                        value: s.clone(),
                        label: s.clone(),
                    }),
                    Value::Object(_) => {
                        let value = o.get("value")?.as_str()?.to_owned();
                        let label = o.get("label").and_then(Value::as_str).unwrap_or(&value);
                        Some(EnumOption {
                            label: label.to_owned(),
                            value,
                        })
                    }
                    _ => None,
                })
                .collect();
            (
                VariableKind::Enum { options },
                CompositionValue::Text(default.as_str()?.into()),
            )
        }
        // Police et image : un texte, ou l'objet de HyperFrames dont on garde le nom ou l'adresse.
        "font" => (
            VariableKind::Font,
            CompositionValue::Text(
                default
                    .as_str()
                    .or_else(|| default.get("name")?.as_str())?
                    .into(),
            ),
        ),
        "image" => (
            VariableKind::Image,
            CompositionValue::Text(
                default
                    .as_str()
                    .or_else(|| default.get("url")?.as_str())?
                    .into(),
            ),
        ),
        _ => return None,
    };
    Some(CompositionVariable {
        id: text("id")?,
        label: text("label")?,
        kind,
        default,
    })
}

/// Attributs du premier élément qui porte `data-composition-id` (noms en minuscules, valeurs
/// décodées). Lecture simple des balises : suffisante pour la racine, posée avant tout script.
fn root_attributes(html: &str) -> Option<Vec<(String, String)>> {
    let mut rest = html;
    while let Some(start) = rest.find('<') {
        rest = &rest[start + 1..];
        // Un commentaire ou un script ne contient pas la racine : on les saute.
        if let Some(after) = rest.strip_prefix("!--") {
            rest = &after[after.find("-->")? + 3..];
            continue;
        }
        let attributes = parse_tag(rest);
        if attributes.iter().any(|(k, _)| k == "data-composition-id") {
            return Some(attributes);
        }
        if rest
            .get(..6)
            .is_some_and(|t| t.eq_ignore_ascii_case("script"))
        {
            rest = &rest[rest.to_ascii_lowercase().find("</script")? + 1..];
        }
    }
    None
}

/// Attributs d'une balise ouvrante (`rest` commence après `<`), jusqu'au `>`.
fn parse_tag(rest: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut chars = rest.char_indices().peekable();
    // Nom de la balise.
    while let Some(&(_, c)) = chars.peek() {
        if c.is_whitespace() || c == '>' || c == '/' {
            break;
        }
        chars.next();
    }
    loop {
        while chars
            .peek()
            .is_some_and(|&(_, c)| c.is_whitespace() || c == '/')
        {
            chars.next();
        }
        let Some(&(start, c)) = chars.peek() else {
            return out;
        };
        if c == '>' {
            return out;
        }
        let mut end = start;
        while let Some(&(i, c)) = chars.peek() {
            if c.is_whitespace() || c == '=' || c == '>' || c == '/' {
                break;
            }
            end = i + c.len_utf8();
            chars.next();
        }
        let name = rest[start..end].to_ascii_lowercase();
        while chars.peek().is_some_and(|&(_, c)| c.is_whitespace()) {
            chars.next();
        }
        let mut value = String::new();
        if chars.peek().is_some_and(|&(_, c)| c == '=') {
            chars.next();
            while chars.peek().is_some_and(|&(_, c)| c.is_whitespace()) {
                chars.next();
            }
            match chars.peek().map(|&(_, c)| c) {
                Some(quote @ ('"' | '\'')) => {
                    chars.next();
                    for (_, c) in chars.by_ref() {
                        if c == quote {
                            break;
                        }
                        value.push(c);
                    }
                }
                _ => {
                    while let Some(&(_, c)) = chars.peek() {
                        if c.is_whitespace() || c == '>' {
                            break;
                        }
                        value.push(c);
                        chars.next();
                    }
                }
            }
        }
        if name.is_empty() {
            // Caractère inattendu : on l'avance pour ne pas boucler.
            chars.next();
            continue;
        }
        out.push((name, decode_entities(&value)));
    }
}

fn decode_entities(text: &str) -> String {
    text.replace("&quot;", "\"")
        .replace("&#34;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAGE: &str = r#"<!doctype html><html lang="fr"><head>
      <!-- <div data-composition-id="faux"> -->
      <script>const s = '<div data-composition-id="script">';</script></head>
      <body><div id="root" data-composition-id="main" data-start="0" data-duration="29.133"
        data-width="1080" data-height="1920"
        data-composition-variables='[{"id":"title","label":"Titre","type":"string","default":"Salut &amp; bravo"},
          {"id":"enter","label":"Entrée","type":"enum","options":["pop",{"value":"fade","label":"Fondu"}],"default":"pop"},
          {"id":"bad","type":"number","default":1},
          {"id":"logo","label":"Logo","type":"image","default":{"url":"assets/logo.svg"}}]'>
      </div></body></html>"#;

    #[test]
    fn a_hyperframes_page_reads_as_a_30_fps_video_with_its_settings() {
        let (probe, info) = read_page(PAGE).expect("page lue");
        let video = probe.video.expect("vidéo");
        assert_eq!((video.width, video.height), (1080, 1920));
        // 29,133 s = 874 images à 30 i/s.
        assert_eq!(
            probe.duration,
            Flicks::from_frame(874, Rational::new_unchecked(30, 1))
        );
        assert_eq!(probe.audio_stream_count, 0);
        let ids: Vec<_> = info.variables.iter().map(|v| v.id.as_str()).collect();
        // `bad` (sans libellé) est ignoré, comme dans HyperFrames.
        assert_eq!(ids, ["title", "enter", "logo"]);
        assert_eq!(
            info.variables[0].default,
            CompositionValue::Text("Salut & bravo".into())
        );
        assert_eq!(
            info.variables[1].kind,
            VariableKind::Enum {
                options: vec![
                    EnumOption {
                        value: "pop".into(),
                        label: "pop".into()
                    },
                    EnumOption {
                        value: "fade".into(),
                        label: "Fondu".into()
                    },
                ]
            }
        );
        assert_eq!(
            info.variables[2].default,
            CompositionValue::Text("assets/logo.svg".into())
        );
    }

    #[test]
    fn a_page_without_root_size_or_duration_is_refused() {
        for page in [
            "<html><body>rien</body></html>",
            r#"<div data-composition-id="a" data-width="1080" data-height="1920">"#,
            r#"<div data-composition-id="a" data-duration="3" data-width="0" data-height="1920">"#,
            r#"<div data-composition-id="a" data-duration="NaN" data-width="10" data-height="10">"#,
            "<!-- jamais fermé",
            "<script> jamais fermé",
        ] {
            assert_eq!(
                read_page(page).err(),
                Some(CompositionRefusal::NotAComposition),
                "{page}"
            );
        }
    }
}
