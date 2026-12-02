//! Style d'une vidéo de référence (Bob v2, 2026-12-02) : l'utilisateur importe une vidéo dont il
//! aime le montage (Bobine ne télécharge rien), le modèle vidéo la regarde UNE fois et rend une
//! fiche de style (rythme, sous-titres, accroche, zooms, bruitages, illustrations, fin). Rust la
//! traduit en réglages des outils de Bobine (look de sous-titres, densité des accents…) : Bob la
//! suit comme un skill, avec SES médias. Gardée par l'hôte (`AgentHost::note`, clé `style-v1`).

use crate::agent::AgentHost;
use crate::llm::ToolDef;
use crate::video::{VideoAsk, VideoSource};
use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;
use serde_json::{Value, json};

pub const STUDY_STYLE: &str = "study_style";
pub const NOTE_KEY: &str = "style-v1";
/// Le style se lit dans les premières minutes : au-delà, on paie sans rien apprendre.
const WATCH_S: f64 = 180.0;

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: STUDY_STYLE.into(),
        description: "A reference video the user imported to copy its editing style: a video \
            model watches it once and Bobine returns its style sheet (pace, captions, hook, zooms, \
            sounds, illustrations, ending) with the matching Bobine settings. Follow it like a \
            style guide with the user's own media; never reuse the reference's footage."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {"media": {"type": "string"}},
            "required": ["media"]
        }),
    }
}

/// Schéma de la fiche (sortie structurée du modèle vidéo). `looks` : noms des looks de
/// sous-titres de Bobine, pour que le modèle choisisse le plus proche.
pub fn schema(looks: &[&str]) -> Value {
    let mut look_names: Vec<&str> = looks.to_vec();
    look_names.push("none");
    let per_minute = json!({"type": "number"});
    json!({
        "type": "object",
        "properties": {
            "format": {"type": "string", "enum": ["vertical", "horizontal", "square"]},
            "shot_s": {"type": "number"},
            "cuts": {"type": "string", "enum": ["jump_cuts", "hard_cuts", "mixed", "few"]},
            "captions": {"type": "object", "properties": {
                "look": {"type": "string", "enum": look_names},
                "position": {"type": "string", "enum": ["top", "middle", "bottom"]},
                "words_per_line": {"type": "integer"},
                "upper_case": {"type": "boolean"},
                "active_word": {"type": "boolean"},
                "emoji": {"type": "boolean"}
            }},
            "hook": {"type": "object", "properties": {
                "kind": {"type": "string", "enum": ["title", "question", "cold_open", "none"]},
                "seconds": {"type": "number"},
                "what": {"type": "string"}
            }},
            "zooms_per_minute": per_minute,
            "sounds_per_minute": per_minute,
            "sound_kinds": {"type": "array", "items": {"type": "string"}},
            "music": {"type": "string", "enum": ["none", "background", "cut_on_beat"]},
            "illustrations_per_minute": per_minute,
            "illustration_kinds": {"type": "array", "items": {"type": "string"}},
            "transitions": {"type": "string"},
            "motion": {"type": "string"},
            "color": {"type": "string"},
            "ending": {"type": "string"},
            "signature": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["format", "shot_s", "cuts", "captions", "hook", "zooms_per_minute",
            "sounds_per_minute", "illustrations_per_minute", "signature"]
    })
}

pub fn prompt(seconds: f64) -> String {
    format!(
        "You watch the first {seconds:.0} s of a video someone wants to copy the EDITING STYLE \
of (not its content). Measure, don't guess: count the cuts to give the average shot length in \
seconds (`shot_s`), count the zoom-ins and punch-ins, the sound effects and the inserted \
illustrations (stock, drawings, screenshots, memes, b-roll), each per minute. Captions: the \
closest look in the list, where they sit, words per line, upper case or not, whether the spoken \
word is highlighted, emojis. Hook: what happens in the first seconds and how long it lasts. \
`signature`: the 3 to 6 things that make this edit recognisable, each in one short sentence an \
editor can apply (\"a black flash on each new idea\", \"title in yellow on the first 2 s\"). \
Write in English."
    )
}

/// La fiche rendue à Bob : ce qu'a vu le modèle, puis les réglages de Bobine qui la suivent.
pub fn describe(media: &str, sheet: &Value) -> String {
    let num = |k: &str| sheet.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let captions = sheet.get("captions").cloned().unwrap_or(Value::Null);
    let hook = sheet.get("hook").cloned().unwrap_or(Value::Null);
    let mut out = format!(
        "Style of `{media}` (follow it with the user's media):\n- format {}, shots of {:.1} s on \
average ({}), music: {}\n",
        text(sheet, "format"),
        num("shot_s"),
        text(sheet, "cuts"),
        text(sheet, "music"),
    );
    let look = text(&captions, "look");
    if look == "none" || look.is_empty() {
        out += "- no captions\n";
    } else {
        out += &format!(
            "- captions: `add_captions` look `{look}`, {} position, about {} words per line{}{}{}\n",
            text(&captions, "position"),
            captions
                .get("words_per_line")
                .and_then(Value::as_i64)
                .unwrap_or(3),
            if captions.get("upper_case") == Some(&Value::Bool(true)) {
                ", UPPER CASE"
            } else {
                ""
            },
            if captions.get("active_word") == Some(&Value::Bool(true)) {
                ", spoken word highlighted"
            } else {
                ""
            },
            if captions.get("emoji") == Some(&Value::Bool(true)) {
                ", emojis"
            } else {
                ""
            },
        );
    }
    if text(&hook, "kind") != "none" {
        out += &format!(
            "- hook ({}, {:.0} s): {}\n",
            text(&hook, "kind"),
            hook.get("seconds").and_then(Value::as_f64).unwrap_or(0.0),
            text(&hook, "what")
        );
    }
    let zooms = num("zooms_per_minute");
    let sounds = num("sounds_per_minute");
    if zooms >= 1.0 || sounds >= 1.0 {
        out += &format!(
            "- {zooms:.0} zoom(s) and {sounds:.0} sound(s) a minute: `add_accents` density `{}`{}\n",
            if zooms >= 4.0 { "high" } else { "low" },
            if sounds >= 1.0 { ", sounds true" } else { "" },
        );
    }
    let illustrations = num("illustrations_per_minute");
    if illustrations >= 0.5 {
        let kinds: Vec<&str> = sheet
            .get("illustration_kinds")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default();
        out += &format!(
            "- {illustrations:.0} illustration(s) a minute ({}): `find_media` / `use_media` or `draw`\n",
            kinds.join(", ")
        );
    }
    for key in ["transitions", "motion", "color", "ending"] {
        let v = text(sheet, key);
        if !v.is_empty() {
            out += &format!("- {key}: {v}\n");
        }
    }
    if let Some(sig) = sheet.get("signature").and_then(Value::as_array) {
        out += "Signature:\n";
        for s in sig.iter().filter_map(Value::as_str) {
            out += &format!("- {s}\n");
        }
    }
    out
}

/// La fiche du média : gardée, sinon regardée par le modèle vidéo (premières minutes) puis gardée.
pub fn get_or_make(host: &dyn AgentHost, media: &str) -> Result<String, String> {
    if let Some(saved) = host
        .note(media, NOTE_KEY)
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    {
        return Ok(describe(media, &saved));
    }
    let project = host.project();
    let asset = project
        .media
        .iter()
        .find(|m| m.id.0 == media)
        .ok_or_else(|| format!("unknown media `{media}`"))?;
    let duration = asset
        .info
        .as_ref()
        .map(|i| i.duration.0 as f64 / FLICKS_PER_SECOND as f64)
        .filter(|d| *d > 0.0)
        .ok_or_else(|| format!("media `{media}` is not a video"))?;
    let seconds = duration.min(WATCH_S);
    let ask = VideoAsk {
        source: VideoSource::Media {
            media: media.to_string(),
            from: Flicks(0),
            to: Flicks((seconds * FLICKS_PER_SECOND as f64).round() as i64),
        },
        prompt: prompt(seconds),
        schema: schema(&crate::caption_looks::names()),
        // 2 images par seconde : assez pour compter les coupes et les zooms.
        fps: 2.0,
    };
    let answer = host.ask_video(&ask)?;
    if let Ok(text) = serde_json::to_string(&answer.json) {
        host.keep_note(media, NOTE_KEY, &text);
    }
    Ok(describe(media, &answer.json))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_style_sheet_becomes_bobine_settings() {
        let sheet = json!({
            "format": "vertical", "shot_s": 1.8, "cuts": "jump_cuts", "music": "background",
            "captions": {"look": "bold", "position": "middle", "words_per_line": 2,
                "upper_case": true, "active_word": true, "emoji": false},
            "hook": {"kind": "title", "seconds": 2, "what": "yellow title on a freeze frame"},
            "zooms_per_minute": 6, "sounds_per_minute": 3, "illustrations_per_minute": 2,
            "illustration_kinds": ["memes", "screenshots"],
            "signature": ["a whoosh on every new idea"]
        });
        let text = describe("ref", &sheet);
        assert!(text.contains("`add_captions` look `bold`"));
        assert!(text.contains("UPPER CASE"));
        assert!(text.contains("`add_accents` density `high`, sounds true"));
        assert!(text.contains("memes, screenshots"));
        assert!(text.contains("a whoosh on every new idea"));
    }

    #[test]
    fn a_plain_style_asks_for_no_accent_and_no_caption() {
        let sheet = json!({
            "format": "horizontal", "shot_s": 12, "cuts": "few",
            "captions": {"look": "none"}, "hook": {"kind": "none"},
            "zooms_per_minute": 0, "sounds_per_minute": 0, "illustrations_per_minute": 0,
            "signature": []
        });
        let text = describe("ref", &sheet);
        assert!(text.contains("no captions"));
        assert!(!text.contains("add_accents"));
        assert!(!text.contains("hook"));
    }
}
