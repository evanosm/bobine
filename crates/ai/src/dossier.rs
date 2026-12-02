//! Dossier du média (Bob v2, 2026-12-01, « B pilote, A exécute et vérifie ») : le modèle vidéo
//! REGARDE et ÉCOUTE un média par tranches et décrit chaque phrase dite (regard caméra, lecture
//! d'un écran, voix, statut de la prise), les moments forts et les plans. Rust RECALE chaque
//! phrase sur les mots du transcript : une phrase retrouvée prend leurs instants exacts
//! (`proven`), une phrase introuvable reste un indice, jamais une coupe.
//!
//! Fait une fois par média et gardé par l'hôte (`AgentHost::note`). Bob le lit par `get_dossier`
//! et monte par lignes (`keep_lines`), à travers plusieurs rushes.

use crate::agent::AgentHost;
use crate::llm::ToolDef;
use crate::transcript::Word;
use crate::video::{VideoAsk, VideoSource};
use editor_core::Flicks;
use editor_core::time::FLICKS_PER_SECOND;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const GET_DOSSIER: &str = "get_dossier";
/// Clé de la note gardée par l'hôte ; monter le numéro refait les dossiers.
pub const NOTE_KEY: &str = "dossier-v1";
const VERSION: u32 = 1;
/// Longueur d'une tranche regardée d'un coup (secondes).
const CHUNK_S: f64 = 300.0;
/// Marge autour des instants annoncés par le modèle pour retrouver les mots (secondes).
const SLACK_S: f64 = 3.0;
/// Part des mots de la phrase annoncée retrouvés dans le transcript pour la dire prouvée.
const PROVEN: f64 = 0.5;

/// Une phrase dite, avec ce que montre l'image et ce qu'on entend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Line {
    /// `<média>#<n>` : ce que Bob cite dans `keep_lines`.
    pub id: String,
    pub media: String,
    /// Instants du MÉDIA (secondes), recalés sur les mots quand `proven`.
    pub start: f64,
    pub end: f64,
    pub text: String,
    /// Part de la phrase passée à regarder l'objectif (0 à 1).
    pub camera: f32,
    /// Lit un écran ou un papier, regarde ailleurs ou en bas.
    pub reads: bool,
    /// normal, whisper, loud, laugh, off_mic.
    pub voice: String,
    /// final, retake, failed, single, off_script.
    pub take: String,
    pub why: String,
    /// Retrouvée dans le transcript (instants exacts).
    pub proven: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Moment {
    pub media: String,
    pub start: f64,
    pub end: f64,
    /// laugh, reaction, strong_line, visual, action, emotion.
    pub kind: String,
    /// 1 à 5.
    pub strength: u8,
    pub what: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub media: String,
    pub start: f64,
    pub end: f64,
    pub what: String,
    /// good, ok, bad.
    pub quality: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dossier {
    pub version: u32,
    pub media: String,
    pub summary: String,
    pub lines: Vec<Line>,
    pub moments: Vec<Moment>,
    pub shots: Vec<Shot>,
    /// Coût réel du visionnage (dollars).
    pub usd: f64,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: GET_DOSSIER.into(),
        description: "What a video model SAW and HEARD in a media, checked against the \
            transcript: every spoken line with an id, whether the speaker looks at the camera, \
            reads a screen, whispers, and whether it is the final take, a retake, a failed take \
            or off-script talk; strong moments (also actions and music drops: works without \
            speech) and shots. Read it before cutting raw rushes; edit by line ids with `keep_lines`. Made once per media (about 1 credit per minute)."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {"media": {"type": "string", "description": "Default: every media of the active sequence."}}
        }),
    }
}

/// Le schéma de la réponse attendue du modèle vidéo, pour une tranche.
pub fn schema() -> Value {
    let span = |extra: Value| {
        let mut props = json!({
            "start_s": {"type": "number"}, "end_s": {"type": "number"}
        });
        if let (Some(p), Some(e)) = (props.as_object_mut(), extra.as_object()) {
            p.extend(e.clone());
        }
        props
    };
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string"},
            "lines": {"type": "array", "items": {"type": "object", "properties": span(json!({
                "said": {"type": "string"},
                "looks_at_camera": {"type": "number"},
                "reads": {"type": "boolean"},
                "voice": {"type": "string", "enum": ["normal", "whisper", "loud", "laugh", "off_mic"]},
                "take": {"type": "string", "enum": ["final", "retake", "failed", "single", "off_script"]},
                "why": {"type": "string"}
            }))}},
            "moments": {"type": "array", "items": {"type": "object", "properties": span(json!({
                "kind": {"type": "string", "enum": ["laugh", "reaction", "strong_line", "visual", "action", "emotion"]},
                "strength": {"type": "integer"},
                "what": {"type": "string"}
            }))}},
            "shots": {"type": "array", "items": {"type": "object", "properties": span(json!({
                "what": {"type": "string"},
                "quality": {"type": "string", "enum": ["good", "ok", "bad"]}
            }))}}
        },
        "required": ["summary", "lines", "moments", "shots"]
    })
}

/// La consigne d'une tranche (anglais).
fn prompt(from: f64, to: f64) -> String {
    format!(
        "You are an assistant editor logging RAW footage (seconds {from:.0} to {to:.0} of the \
        file; give every time in seconds from the start of THIS clip). Watch the image AND listen.\n\
        lines: EVERY sentence spoken, in order: start_s, end_s, said (the exact words), \
        looks_at_camera (0 to 1, share of the sentence the speaker looks into the lens), reads \
        (true when reading a screen or paper, looking down or away instead of at the lens), voice \
        (normal, whisper, loud, laugh, off_mic), take: final = the best complete version of a line \
        said several times; retake = an earlier or worse version of a line said again later; \
        failed = interrupted, stumbled, blooper, swearing or a comment about the take; single = \
        said once, usable; off_script = talk with the crew or not meant for the video. why: a few \
        words (e.g. \"reads the laptop, whispered\").\n\
        lines stay empty when nobody speaks (gameplay, music, sport, b-roll).\n\
        moments: laughs, reactions, strong lines, actions (a kill, a win, a fail, a goal, a \
        trick), music drops and changes, visual highlights, with strength 1 to 5.\n\
        shots: changes of shot or framing, what is seen, quality (blur, dark, shaky = bad).\n\
        summary: two sentences on what this footage is."
    )
}

/// Le dossier d'un média : celui gardé par l'hôte s'il est à jour, sinon le modèle vidéo le
/// fait (une demande par tranche) et l'hôte le garde.
/// Le dossier déjà fait d'un média, sans rien demander au modèle vidéo (`None` s'il n'existe pas).
pub fn saved(host: &dyn AgentHost, media: &str) -> Option<Dossier> {
    host.note(media, NOTE_KEY)
        .and_then(|text| serde_json::from_str::<Dossier>(&text).ok())
        .filter(|d| d.version == VERSION)
}

pub fn get_or_make(host: &dyn AgentHost, media: &str) -> Result<Dossier, String> {
    if let Some(saved) = host
        .note(media, NOTE_KEY)
        .and_then(|text| serde_json::from_str::<Dossier>(&text).ok())
        .filter(|d| d.version == VERSION)
    {
        let mut saved = saved;
        if saved.lines.iter().any(|l| !l.proven)
            && let Some(t) = host.transcript(media)
        {
            let before = saved.lines.iter().filter(|l| l.proven).count();
            relocate(&mut saved, &t.words());
            if saved.lines.iter().filter(|l| l.proven).count() > before
                && let Ok(text) = serde_json::to_string(&saved)
            {
                host.keep_note(media, NOTE_KEY, &text);
            }
        }
        return Ok(saved);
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
        .ok_or_else(|| format!("media `{media}` has no duration (still image or not probed)"))?;
    let words = host
        .transcript(media)
        .map(|t| t.words())
        .unwrap_or_default();
    let mut dossier = Dossier {
        version: VERSION,
        media: media.to_string(),
        summary: String::new(),
        lines: Vec::new(),
        moments: Vec::new(),
        shots: Vec::new(),
        usd: 0.0,
    };
    let mut from = 0.0;
    while from < duration - 0.5 {
        let to = (from + CHUNK_S).min(duration);
        let ask = VideoAsk {
            source: VideoSource::Media {
                media: media.to_string(),
                from: seconds(from),
                to: seconds(to),
            },
            prompt: prompt(from, to),
            schema: schema(),
            fps: 1.0,
        };
        // Une réponse illisible (JSON coupé) arrive parfois : une seconde demande suffit en
        // général (2026-12-02 : un rush entier perdu pour une tranche).
        let answer = host.ask_video(&ask).or_else(|_| host.ask_video(&ask))?;
        dossier.usd += answer.usd;
        merge(&mut dossier, &answer.json, from, to, &words);
        from = to;
    }
    if let Ok(text) = serde_json::to_string(&dossier) {
        host.keep_note(media, NOTE_KEY, &text);
    }
    Ok(dossier)
}

fn seconds(s: f64) -> Flicks {
    Flicks((s * FLICKS_PER_SECOND as f64).round() as i64)
}

/// Ajoute la réponse d'une tranche `[from, to)` au dossier : instants ramenés au média, phrases
/// recalées sur les mots.
pub fn merge(dossier: &mut Dossier, json: &Value, from: f64, to: f64, words: &[Word]) {
    let num = |v: &Value, k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let clamp = |s: f64| (from + s).clamp(from, to);
    if let Some(summary) = json.get("summary").and_then(Value::as_str) {
        if !dossier.summary.is_empty() {
            dossier.summary.push(' ');
        }
        dossier.summary += summary.trim();
    }
    // Dernier mot de la dernière phrase retrouvée : la suivante est cherchée après lui.
    let mut cursor: Option<usize> = None;
    for l in json
        .get("lines")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let said = text(l, "said");
        if said.trim().is_empty() {
            continue;
        }
        let (mut start, mut end) = (clamp(num(l, "start_s")), clamp(num(l, "end_s")));
        // Les instants du modèle dérivent au fil d'une tranche (vu sur un rush : 10 s et plus) :
        // la phrase est cherchée dans toute la tranche, APRÈS la phrase précédente (les prises se
        // suivent), l'instant annoncé ne départage que des reprises identiques.
        let found = locate_ordered(words, &said, start, from - SLACK_S, to + SLACK_S, cursor);
        if let Some((_, b)) = found {
            cursor = Some(b);
        }
        let proven = found.is_some();
        let mut line_text = said.trim().to_string();
        if let Some((a, b)) = found {
            start = words[a].start;
            end = crate::silences::spoken_end(words, b);
            line_text = words[a..=b]
                .iter()
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
        }
        let n = dossier.lines.len() + 1;
        dossier.lines.push(Line {
            id: format!("{}#{n}", dossier.media),
            media: dossier.media.clone(),
            start,
            end: end.max(start + 0.1),
            text: line_text,
            camera: num(l, "looks_at_camera").clamp(0.0, 1.0) as f32,
            reads: l.get("reads").and_then(Value::as_bool).unwrap_or(false),
            voice: text(l, "voice"),
            take: text(l, "take"),
            why: text(l, "why"),
            proven,
        });
    }
    for m in json
        .get("moments")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        dossier.moments.push(Moment {
            media: dossier.media.clone(),
            start: clamp(num(m, "start_s")),
            end: clamp(num(m, "end_s")),
            kind: text(m, "kind"),
            strength: num(m, "strength").clamp(1.0, 5.0) as u8,
            what: text(m, "what"),
        });
    }
    for s in json
        .get("shots")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        dossier.shots.push(Shot {
            media: dossier.media.clone(),
            start: clamp(num(s, "start_s")),
            end: clamp(num(s, "end_s")),
            what: text(s, "what"),
            quality: text(s, "quality"),
        });
    }
    dossier.lines.sort_by(|a, b| a.start.total_cmp(&b.start));
}

/// Minuscules, sans ponctuation autour.
fn token(word: &str) -> String {
    word.trim()
        .replace('’', "'")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// Les mots du transcript qui disent `said` autour de `[start, end]` : premier et dernier
/// indice, si assez de mots de la phrase y sont retrouvés (`PROVEN`). Le modèle se trompe
/// d'instant d'une à deux secondes : on cherche dans une marge.
pub fn locate(words: &[Word], said: &str, start: f64, end: f64) -> Option<(usize, usize)> {
    let said: Vec<String> = said
        .split_whitespace()
        .map(token)
        .filter(|t| !t.is_empty())
        .collect();
    if said.is_empty() {
        return None;
    }
    let window: Vec<usize> = (0..words.len())
        .filter(|&i| words[i].end >= start - SLACK_S && words[i].start <= end + SLACK_S)
        .collect();
    let (&lo, &hi) = (window.first()?, window.last()?);
    // Le meilleur début : un mot de la fenêtre égal au premier ou au deuxième mot dit.
    let heads: Vec<usize> = (lo..=hi)
        .filter(|&i| said.iter().take(2).any(|s| *s == token(&words[i].text)))
        .collect();
    let mut best: Option<(usize, usize, f64)> = None;
    for &a in &heads {
        let length = said.len();
        let b = (a + length + 2).min(hi.max(a));
        // La fin : le dernier mot de la phrase retrouvé entre a et b.
        let last_said = &said[said.len() - 1];
        let b = (a..=b)
            .rev()
            .find(|&i| token(&words[i].text) == *last_said)
            .unwrap_or((a + length - 1).min(hi));
        let span: Vec<String> = words[a..=b].iter().map(|w| token(&w.text)).collect();
        let hits = said.iter().filter(|s| span.contains(s)).count() as f64;
        let score = hits / said.len().max(span.len()) as f64;
        if best.is_none_or(|(_, _, s)| score > s) {
            best = Some((a, b, score));
        }
    }
    best.filter(|(_, _, s)| *s >= PROVEN)
        .map(|(a, b, _)| (a, b))
}

/// Recale à nouveau les phrases non prouvées d'un dossier gardé (méthode de recalage améliorée,
/// transcript refait), sans rappeler le modèle vidéo : dans l'ordre, chacune cherchée dans sa
/// tranche après la phrase précédente.
pub fn relocate(dossier: &mut Dossier, words: &[Word]) {
    let mut cursor: Option<usize> = None;
    for line in dossier.lines.iter_mut() {
        if line.proven {
            cursor = words
                .iter()
                .rposition(|w| w.start <= line.start + 1e-6)
                .or(cursor);
            continue;
        }
        let chunk = (line.start / CHUNK_S).floor() * CHUNK_S;
        if let Some((a, b)) = locate_ordered(
            words,
            &line.text,
            line.start,
            chunk - SLACK_S,
            chunk + CHUNK_S + SLACK_S,
            cursor,
        ) {
            line.start = words[a].start;
            line.end = crate::silences::spoken_end(words, b).max(line.start + 0.1);
            line.text = words[a..=b]
                .iter()
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            line.proven = true;
            cursor = Some(b);
        }
    }
    dossier.lines.sort_by(|a, b| a.start.total_cmp(&b.start));
}

/// Comme `locate`, mais dans toute la plage `[lo, hi]` (secondes) et seulement après le mot
/// `after` : meilleure part des mots retrouvés, l'écart à l'instant annoncé `hint` ne coûte que
/// peu (il départage deux reprises identiques). `None` sous `PROVEN`.
pub fn locate_ordered(
    words: &[Word],
    said: &str,
    hint: f64,
    lo: f64,
    hi: f64,
    after: Option<usize>,
) -> Option<(usize, usize)> {
    let said: Vec<String> = said
        .split_whitespace()
        .map(token)
        .filter(|t| !t.is_empty())
        .collect();
    if said.is_empty() {
        return None;
    }
    let first = after.map_or(0, |i| i + 1);
    let range: Vec<usize> = (first..words.len())
        .filter(|&i| words[i].start >= lo && words[i].start <= hi)
        .collect();
    let (&start_i, &end_i) = (range.first()?, range.last()?);
    let mut best: Option<(usize, usize, f64, f64)> = None;
    for a in start_i..=end_i {
        if !said.iter().take(2).any(|s| *s == token(&words[a].text)) {
            continue;
        }
        let limit = (a + said.len() + 2).min(end_i);
        let last_said = &said[said.len() - 1];
        let b = (a..=limit)
            .rev()
            .find(|&i| token(&words[i].text) == *last_said)
            .unwrap_or((a + said.len() - 1).min(end_i));
        let span: Vec<String> = words[a..=b].iter().map(|w| token(&w.text)).collect();
        let hits = said.iter().filter(|s| span.contains(s)).count() as f64;
        let overlap = hits / said.len().max(span.len()) as f64;
        let score = overlap - 0.15 * ((words[a].start - hint).abs() / 30.0).min(1.0);
        if overlap >= PROVEN && best.is_none_or(|(_, _, _, s)| score > s) {
            best = Some((a, b, overlap, score));
        }
    }
    best.map(|(a, b, _, _)| (a, b))
}

/// Le dossier tel que Bob le lit : une ligne par phrase, les moments, les plans.
pub fn describe(d: &Dossier) -> String {
    let clock = |s: f64| {
        let t = s.max(0.0);
        format!("{}:{:04.1}", (t / 60.0) as u64, t % 60.0)
    };
    let mut out = format!(
        "Dossier of `{}` (watched and checked against the transcript; it holds the words, no need \
        to read the transcript again): {}\n\
        Lines (id [start-end] take, camera, flags «words»; times in media seconds):\n",
        d.media, d.summary
    );
    for l in &d.lines {
        let mut flags = Vec::new();
        if l.reads {
            flags.push("reads");
        }
        if l.voice != "normal" && !l.voice.is_empty() {
            flags.push(l.voice.as_str());
        }
        if !l.proven {
            flags.push("unverified");
        }
        out += &format!(
            "{} [{}-{}] {} cam {:.0}%{} «{}»{}\n",
            l.id,
            clock(l.start),
            clock(l.end),
            l.take,
            l.camera * 100.0,
            if flags.is_empty() {
                String::new()
            } else {
                format!(" {}", flags.join(" "))
            },
            l.text,
            if l.why.is_empty() {
                String::new()
            } else {
                format!(" ({})", l.why)
            }
        );
    }
    if !d.moments.is_empty() {
        out += "Moments:\n";
        for m in &d.moments {
            out += &format!(
                "[{}-{}] {} {}/5 {}\n",
                clock(m.start),
                clock(m.end),
                m.kind,
                m.strength,
                m.what
            );
        }
    }
    if !d.shots.is_empty() {
        out += "Shots:\n";
        for s in &d.shots {
            out += &format!(
                "[{}-{}] {} ({})\n",
                clock(s.start),
                clock(s.end),
                s.what,
                s.quality
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str, at: f64) -> Vec<Word> {
        text.split(' ')
            .enumerate()
            .map(|(i, t)| Word {
                text: t.into(),
                start: at + i as f64 * 0.4,
                end: at + i as f64 * 0.4 + 0.3,
                probability: 0.9,
            })
            .collect()
    }

    #[test]
    fn a_line_the_model_heard_is_snapped_on_the_transcript_words() {
        let mut words = said("Bon. Ton contrat d'assurance, tu l'as lu en entier ?", 10.0);
        words.extend(said("Eh ben moi non plus.", 16.0));
        // Le modèle annonce la phrase 1,5 s trop tôt.
        let (a, b) = locate(
            &words,
            "Ton contrat d'assurance tu l'as lu en entier",
            9.0,
            12.0,
        )
        .unwrap();
        assert_eq!(words[a].text, "Ton");
        assert_eq!(words[b].text, "entier");
    }

    #[test]
    fn a_line_the_transcript_does_not_hold_stays_unproven() {
        let words = said("Bonjour à tous et bienvenue.", 0.0);
        assert!(
            locate(
                &words,
                "On parle de voitures électriques aujourd'hui",
                0.0,
                3.0
            )
            .is_none()
        );
    }

    #[test]
    fn a_chunk_is_brought_back_to_media_time_with_its_flags() {
        let words = said("Le comparateur est boosté à l'IA.", 310.0);
        let mut d = Dossier {
            version: VERSION,
            media: "m".into(),
            summary: String::new(),
            lines: vec![],
            moments: vec![],
            shots: vec![],
            usd: 0.0,
        };
        let json = json!({"summary": "Une personne présente WeSur.", "lines": [
            {"start_s": 10.0, "end_s": 13.0, "said": "Le comparateur est boosté à l'IA",
             "looks_at_camera": 0.2, "reads": true, "voice": "whisper", "take": "retake",
             "why": "lit l'ordinateur"}],
            "moments": [{"start_s": 1, "end_s": 2, "kind": "laugh", "strength": 4, "what": "rit"}],
            "shots": []});
        merge(&mut d, &json, 300.0, 600.0, &words);
        let l = &d.lines[0];
        assert!(l.proven);
        assert_eq!(l.id, "m#1");
        assert!((l.start - 310.0).abs() < 1e-9);
        assert!(l.reads && l.voice == "whisper" && l.take == "retake");
        assert!((d.moments[0].start - 301.0).abs() < 1e-9);
        let text = describe(&d);
        assert!(
            text.contains("m#1 [5:10.0-") && text.contains("retake cam 20% reads whisper"),
            "{text}"
        );
    }
}
