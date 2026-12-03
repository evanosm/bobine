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
/// 2 (2026-12-03) : le champ libre `why` faisait boucler le modèle jusqu'à la limite de tokens, JSON
/// coupé, aucune ligne gardée ; les dossiers sans ligne de la version 1 sont refaits.
const VERSION: u32 = 2;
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
/// Chaque champ est obligatoire et dans un ordre fixe (`propertyOrdering` de Gemini), et une
/// ligne n'a aucun texte libre en dehors des mots dits : un champ libre placé tôt (`why`) faisait
/// boucler le modèle jusqu'à la limite de tokens (essai 8 du 2026-12-03, mesuré sur C0006 :
/// JSON coupé à 8 178 tokens, contre 2 998 sans lui).
pub fn schema() -> Value {
    let item = |fields: Value| {
        let names: Vec<String> = ["start_s", "end_s"]
            .into_iter()
            .map(String::from)
            .chain(
                fields
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| f[0].as_str().map(String::from)),
            )
            .collect();
        let mut props = json!({
            "start_s": {"type": "number"}, "end_s": {"type": "number"}
        });
        for f in fields.as_array().into_iter().flatten() {
            if let Some(name) = f[0].as_str() {
                props[name] = f[1].clone();
            }
        }
        json!({"type": "array", "items": {
            "type": "object", "properties": props, "required": names, "propertyOrdering": names
        }})
    };
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string"},
            "lines": item(json!([
                ["said", {"type": "string"}],
                ["looks_at_camera", {"type": "number"}],
                ["reads", {"type": "boolean"}],
                ["voice", {"type": "string", "enum": ["normal", "whisper", "loud", "laugh", "off_mic"]}],
                ["take", {"type": "string", "enum": ["final", "retake", "failed", "single", "off_script"]}]
            ])),
            "moments": item(json!([
                ["kind", {"type": "string", "enum": ["laugh", "reaction", "strong_line", "visual", "action", "emotion"]}],
                ["strength", {"type": "integer"}],
                ["what", {"type": "string"}]
            ])),
            "shots": item(json!([
                ["what", {"type": "string"}],
                ["quality", {"type": "string", "enum": ["good", "ok", "bad"]}]
            ]))
        },
        "required": ["summary", "lines", "moments", "shots"],
        "propertyOrdering": ["summary", "lines", "moments", "shots"]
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
        said once, usable; off_script = talk with the crew or not meant for the video.\n\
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
            end = crate::assemble::said_end(words, b);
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
            line.end = crate::assemble::said_end(words, b).max(line.start + 0.1);
            line.text = words[a..=b]
                .iter()
                .map(|w| w.text.trim())
                .collect::<Vec<_>>()
                .join(" ");
            line.proven = true;
            cursor = Some(b);
        }
    }
    // Seconde passe sans l'ordre : une phrase mal placée plus loin rendait introuvables toutes
    // les suivantes (essai 12 du 2026-12-03 : la meilleure prise d'une phrase refusée par
    // `keep_lines`). Jamais sur des mots déjà pris par une autre phrase.
    let taken = |lines: &[Line], a: f64, b: f64| {
        lines
            .iter()
            .any(|l| l.proven && l.start < b - 0.05 && a < l.end - 0.05)
    };
    for n in 0..dossier.lines.len() {
        if dossier.lines[n].proven {
            continue;
        }
        let line = &dossier.lines[n];
        let chunk = (line.start / CHUNK_S).floor() * CHUNK_S;
        let Some((a, b)) = locate_ordered(
            words,
            &line.text,
            line.start,
            chunk - SLACK_S,
            chunk + CHUNK_S + SLACK_S,
            None,
        ) else {
            continue;
        };
        let (start, end) = (words[a].start, crate::assemble::said_end(words, b));
        if taken(&dossier.lines, start, end) {
            continue;
        }
        let line = &mut dossier.lines[n];
        line.start = start;
        line.end = end.max(start + 0.1);
        line.text = words[a..=b]
            .iter()
            .map(|w| w.text.trim())
            .collect::<Vec<_>>()
            .join(" ");
        line.proven = true;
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

/// La meilleure prise de chaque chose dite, dans l'ordre du tournage (méthode du dérush validé
/// par l'utilisateur le 2026-12-03 : toutes les prises d'une phrase côte à côte, la meilleure
/// gardée). Valable pour toute vidéo parlée (face caméra, interview, plusieurs personnes,
/// podcast, commentaire) : aucun seuil absolu de regard ni de longueur.
/// - Utilisables : retrouvées dans le transcript, ni ratées ni hors texte.
/// - Un début abandonné (sans fin de phrase, repris en entier par une autre ligne) est écarté.
/// - Meilleure = `final`, puis `single`, puis regard caméra, puis la plus complète, puis la plus
///   tardive (on se reprend jusqu'à la bonne). Voix chuchotée ou texte lu à l'écran passent
///   après toute prise normale, mais restent si c'est la seule.
/// - Sans fin de phrase et moins de 6 mots : un bout lâché (« Donc, je disais, »), écarté.
/// - Une prise dont la plupart des SUITES de mots (paires dans l'ordre), ou 70 % des mots dans
///   le même ordre, ou 6 mots d'affilée, sont déjà dits par une meilleure est une autre prise de
///   la même chose (ou un morceau d'une prise gardée) : écartée. Deux phrases spontanées qui partagent des mots sans
///   les dire dans le même ordre restent toutes les deux.
///
/// `dossiers` dans l'ordre des médias de la timeline.
pub fn script(dossiers: &[Dossier]) -> Vec<&Line> {
    use std::collections::BTreeSet;
    let tokens = |l: &Line| -> Vec<String> {
        l.text
            .split_whitespace()
            .map(token)
            .filter(|t| !t.is_empty())
            .collect()
    };
    // Les paires de mots consécutifs (un seul mot : le mot).
    let pairs = |l: &Line| -> BTreeSet<String> {
        let t = tokens(l);
        if t.len() == 1 {
            return t.into_iter().collect();
        }
        t.windows(2).map(|w| format!("{} {}", w[0], w[1])).collect()
    };
    let rank = |l: &Line| {
        let take = match l.take.as_str() {
            "final" => 3.0,
            "single" => 2.0,
            _ => 1.0,
        };
        let gaze = if l.camera >= 0.8 {
            1.0
        } else {
            f64::from(l.camera)
        };
        let unusual = if l.reads || !matches!(l.voice.as_str(), "normal" | "") {
            -2.0
        } else {
            0.0
        };
        // À regard égal, la prise la plus complète (une prise entière bien dite plutôt que ses
        // morceaux repris ailleurs).
        take + gaze + unusual + 0.01 * tokens(l).len() as f64
    };
    let candidates: Vec<(usize, &Line)> = dossiers
        .iter()
        .enumerate()
        .flat_map(|(n, d)| d.lines.iter().map(move |l| (n, l)))
        .filter(|(_, l)| l.proven && !matches!(l.take.as_str(), "failed" | "off_script"))
        .collect();
    // Début abandonné (« Donc, je disais, ») : pas de fin de phrase et 70 % de ses mots, DANS
    // L'ORDRE, dans une ligne qui, elle, va au bout. Court sans fin de phrase : un bout lâché.
    let ends = |l: &Line| crate::transcript::ends_sentence(&l.text);
    let mut usable: Vec<(usize, &Line)> = candidates
        .iter()
        .filter(|(_, l)| {
            if ends(l) {
                return true;
            }
            let own = tokens(l);
            if own.len() < LOOSE_WORDS {
                return false;
            }
            !candidates.iter().any(|(_, other)| {
                !std::ptr::eq(*other, *l)
                    && ends(other)
                    && common_in_order(&own, &tokens(other)) * 10 >= own.len() * 7
            })
        })
        .copied()
        .collect();
    // Meilleures d'abord ; à égalité, la plus tardive.
    usable.sort_by(|(na, a), (nb, b)| {
        rank(b)
            .total_cmp(&rank(a))
            .then(nb.cmp(na))
            .then(b.start.total_cmp(&a.start))
    });
    let mut kept: Vec<(usize, &Line, BTreeSet<String>, Vec<String>)> = Vec::new();
    for (n, line) in usable {
        let said = pairs(line);
        let words = tokens(line);
        if said.is_empty() {
            continue;
        }
        // Écartée si une SEULE prise gardée dit déjà la même chose :
        // - la moitié de ses paires de mots (des paires et non des mots, pour que deux phrases
        //   spontanées qui partagent des mots courants restent toutes les deux) ;
        // - ou 70 % des mots de la plus courte des deux, dans le même ordre : tient malgré un mot
        //   ajouté (« qui nous tombe ») ou mal transcrit, et écarte les morceaux d'une prise
        //   entière gardée.
        // Ou si elle chevauche une prise gardée (deux lignes du dossier sur les mêmes mots).
        let repeats = kept.iter().any(|(_, _, k, kw)| {
            let shared = said.iter().filter(|w| k.contains(*w)).count();
            let shorter = words.len().min(kw.len());
            shared * 2 >= said.len()
                || shared * 10 >= k.len() * 6
                || (shorter >= LOOSE_WORDS && common_in_order(&words, kw) * 10 >= shorter * 7)
                || longest_run(&words, kw) >= RETAKE_RUN
        });
        let overlaps = kept
            .iter()
            .any(|(m, k, _, _)| *m == n && k.start < line.end && line.start < k.end);
        if repeats || overlaps {
            continue;
        }
        kept.push((n, line, said, words));
    }
    kept.sort_by(|(na, a, _, _), (nb, b, _, _)| na.cmp(nb).then(a.start.total_cmp(&b.start)));
    kept.into_iter().map(|(_, l, _, _)| l).collect()
}

/// Sous ce nombre de mots, une ligne sans fin de phrase est un bout lâché, et une ligne n'est
/// pas comparée mot à mot (trop peu de mots pour conclure).
const LOOSE_WORDS: usize = 6;

/// Autant de mots d'affilée identiques dans deux lignes : la même phrase dite deux fois (une
/// tournure courante, « c'est pour ça que », en fait moins).
const RETAKE_RUN: usize = 6;

/// La plus longue suite de mots consécutifs commune à `a` et `b`.
fn longest_run(a: &[String], b: &[String]) -> usize {
    let mut best = 0;
    let mut row = vec![0usize; b.len() + 1];
    for word in a {
        // Parcours à l'envers : `row[j]` vaut encore la ligne précédente.
        for j in (0..b.len()).rev() {
            row[j + 1] = if *word == b[j] { row[j] + 1 } else { 0 };
            best = best.max(row[j + 1]);
        }
    }
    best
}

/// Combien de mots de `a` se retrouvent dans `b` dans le même ordre (plus longue sous-suite
/// commune), pour reconnaître deux prises d'une même phrase malgré un mot ajouté ou manqué.
fn common_in_order(a: &[String], b: &[String]) -> usize {
    // Une ligne du tableau classique, mise à jour sur place.
    let mut row = vec![0usize; b.len() + 1];
    for word in a {
        let mut diagonal = 0;
        for (j, other) in b.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if word == other {
                diagonal + 1
            } else {
                above.max(row[j])
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

/// Le script tel que Bob le lit (`get_dossier` sur plusieurs médias).
pub fn describe_script(lines: &[&Line]) -> String {
    let mut out = String::from(
        "Script: the best take of each thing said, in shooting order (keep_lines these ids, \
        dropping the ones the request does not need, in this order):\n",
    );
    for l in lines {
        out += &format!(
            "{} {} cam {:.0}% «{}»\n",
            l.id,
            l.take,
            l.camera * 100.0,
            l.text
        );
    }
    out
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
        // Une phrase pas retrouvée dans le transcript n'a pas d'instant fiable (le modèle dérive de
        // plusieurs dizaines de secondes) : aucun instant montré, Bob la cherche
        // (`search_transcripts`) ; sinon il montait ce qui s'y disait vraiment (« Noooon »,
        // « Fuck ! », essai 13 du 2026-12-03).
        let when = if l.proven {
            format!("{}-{}", clock(l.start), clock(l.end))
        } else {
            "time unknown: search its words".to_string()
        };
        out += &format!(
            "{} [{}] {} cam {:.0}%{} «{}»{}\n",
            l.id,
            when,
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
    fn the_script_keeps_the_best_take_of_each_thing_said_in_shooting_order() {
        let line = |id: &str, start: f64, text: &str, take: &str, camera: f32| Line {
            id: id.into(),
            media: "m".into(),
            start,
            end: start + 2.0,
            text: text.into(),
            camera,
            reads: false,
            voice: "normal".into(),
            take: take.into(),
            why: String::new(),
            proven: true,
        };
        let d = Dossier {
            version: VERSION,
            media: "m".into(),
            summary: String::new(),
            lines: vec![
                line(
                    "m#1",
                    0.0,
                    "Ton contrat, tu l'as lu en entier ?",
                    "retake",
                    1.0,
                ),
                line(
                    "m#2",
                    3.0,
                    "Ton contrat, tu l'as lu en entier ?",
                    "final",
                    1.0,
                ),
                line(
                    "m#3",
                    6.0,
                    "Bon je recommence, j'en ai marre.",
                    "off_script",
                    0.0,
                ),
                line(
                    "m#4",
                    9.0,
                    "Wesur compare les offres pour toi.",
                    "retake",
                    0.9,
                ),
                line(
                    "m#5",
                    12.0,
                    "Wesur compare les offres pour toi.",
                    "retake",
                    0.1,
                ),
                line("m#6", 15.0, "Wesur compare les offres", "retake", 1.0),
            ],
            moments: vec![],
            shots: vec![],
            usd: 0.0,
        };
        let ids: Vec<&str> = script(std::slice::from_ref(&d))
            .iter()
            .map(|l| l.id.as_str())
            .collect();
        // La prise finale, puis celle face caméra ; ni hors texte, ni fragment abandonné.
        assert_eq!(ids, vec!["m#2", "m#4"]);
    }

    fn script_of(lines: Vec<Line>) -> Vec<String> {
        let d = Dossier {
            version: VERSION,
            media: "m".into(),
            summary: String::new(),
            lines,
            moments: vec![],
            shots: vec![],
            usd: 0.0,
        };
        script(std::slice::from_ref(&d))
            .iter()
            .map(|l| l.id.clone())
            .collect()
    }

    fn plain(id: &str, start: f64, text: &str) -> Line {
        Line {
            id: id.into(),
            media: "m".into(),
            start,
            end: start + 2.0,
            text: text.into(),
            camera: 1.0,
            reads: false,
            voice: "normal".into(),
            take: "single".into(),
            why: String::new(),
            proven: true,
        }
    }

    #[test]
    fn the_script_keeps_every_speaker_whatever_their_gaze() {
        // Interview ou podcast : l'invité ne regarde pas la caméra, il reste.
        let mut guest = plain("m#2", 3.0, "J'ai commencé le vélo à douze ans.");
        guest.camera = 0.1;
        let host = plain("m#1", 0.0, "Comment tout a commencé pour toi ?");
        assert_eq!(script_of(vec![host, guest]), vec!["m#1", "m#2"]);
    }

    #[test]
    fn lines_sharing_common_words_are_not_taken_for_repeats() {
        let a = plain("m#1", 0.0, "Le prix est bas et la qualité est là.");
        let b = plain("m#2", 3.0, "La qualité est là, et le service suit.");
        assert_eq!(script_of(vec![a, b]), vec!["m#1", "m#2"]);
    }

    #[test]
    fn a_take_with_one_word_added_is_still_a_repeat() {
        let a = plain(
            "m#1",
            0.0,
            "On prend le premier venu qui tombe sous la main.",
        );
        let b = plain(
            "m#2",
            3.0,
            "On prend le premier venu qui nous tombe sous la main.",
        );
        assert_eq!(script_of(vec![a, b]), vec!["m#2"]);
    }

    #[test]
    fn pieces_of_a_kept_whole_take_are_dropped() {
        let mut whole = plain(
            "m#1",
            0.0,
            "Ici on répare les vélos de tout le quartier, même le dimanche matin.",
        );
        whole.take = "final".into();
        let piece = plain(
            "m#2",
            5.0,
            "On répare les vélos du quartier, même le dimanche.",
        );
        assert_eq!(script_of(vec![whole, piece]), vec!["m#1"]);
    }

    #[test]
    fn two_takes_sharing_a_long_run_of_words_are_one_thing_said() {
        // Deux prises qui se chevauchent : chacune a son début ou sa fin, le cœur est dit deux fois.
        let mut a = plain(
            "m#1",
            0.0,
            "Du coup on fait quoi ? On prend le premier contrat qui passe sous la main,",
        );
        a.take = "final".into();
        let b = plain(
            "m#2",
            4.0,
            "Eh bien, on prend le premier contrat qui passe, parce que c'est pas cher.",
        );
        assert_eq!(script_of(vec![a, b]), vec!["m#1"]);
    }

    #[test]
    fn a_short_loose_fragment_is_dropped() {
        let loose = plain("m#1", 0.0, "Donc, j'ai dit, je disais,");
        let line = plain("m#2", 3.0, "Le magasin ouvre à neuf heures.");
        assert_eq!(script_of(vec![loose, line]), vec!["m#2"]);
    }

    #[test]
    fn a_read_line_is_kept_only_when_nothing_better_says_it() {
        let mut read = plain("m#1", 0.0, "Rendez-vous sur le site dès ce soir.");
        read.reads = true;
        assert_eq!(script_of(vec![read.clone()]), vec!["m#1"]);
        let spoken = plain("m#2", 3.0, "Rendez-vous sur le site dès ce soir.");
        assert_eq!(script_of(vec![read, spoken]), vec!["m#2"]);
    }

    #[test]
    fn a_line_found_out_of_order_still_gets_its_words() {
        let mut words = said("Bonjour à tous.", 0.0);
        words.extend(said("Au revoir à demain.", 10.0));
        let line = |text: &str, start: f64| Line {
            id: format!("m#{start}"),
            media: "m".into(),
            start,
            end: start + 1.0,
            text: text.into(),
            camera: 1.0,
            reads: false,
            voice: "normal".into(),
            take: "final".into(),
            why: String::new(),
            proven: false,
        };
        // Le modèle a inversé les instants : la première phrase retrouvée est la dernière dite.
        let mut d = Dossier {
            version: VERSION,
            media: "m".into(),
            summary: String::new(),
            lines: vec![line("Au revoir à demain", 2.0), line("Bonjour à tous", 9.0)],
            moments: vec![],
            shots: vec![],
            usd: 0.0,
        };
        relocate(&mut d, &words);
        assert!(d.lines.iter().all(|l| l.proven), "{:?}", d.lines);
        assert!(d.lines[0].text.starts_with("Bonjour") && d.lines[0].start < 1.0);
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
