//! Juge Gemini du banc : regarde ET écoute l'aperçu vidéo du résultat (`preview.rs`) et le note
//! sur une grille courte, À PART du score du code. Modèles Flash seulement (décision de
//! l'utilisateur), un appel par scénario, un autre modèle seulement si le premier est saturé.
//! Coût compté sur les tokens d'usage de la réponse et plafonné (`DUEL_JUDGE_MAX_USD`).

use crate::preview::Preview;
use crate::scenario::Expect;
use editor_ai::llm::{HttpRequest, LlmError, Transport};
use serde_json::{Value, json};
use std::cell::Cell;

/// Modèles essayés dans l'ordre (`DUEL_JUDGE_MODEL` pour changer) : Flash seulement.
pub const DEFAULT_MODELS: &str =
    "gemini-3.8-flash,gemini-3.7-flash,gemini-3.6-flash,gemini-3.5-flash";
/// Critères notés de 0 à 10 : la demande, puis la grille PAR ACTION de Bob v2, la même que la
/// relecture vidéo du brouillon (`editor_ai::review::ACTIONS`, 2026-12-01) : on mesure ce que Bob vise.
pub const CRITERIA: [(&str, &str); 9] = [
    (
        "demande",
        "the request is done as asked (content, expected duration, expected format, the style guides), nothing off-topic or missing",
    ),
    ACTIONS[0],
    ACTIONS[1],
    ACTIONS[2],
    ACTIONS[3],
    ACTIONS[4],
    ACTIONS[5],
    ACTIONS[6],
    ACTIONS[7],
];
use editor_ai::review::ACTIONS;

/// Les capacités de Bob, données au juge (2026-12-01) : il dit ce qui manque et ce qu'il ferait
/// mieux AVEC ces outils, pas avec ceux d'un autre logiciel.
const TOOLBOX: &str = include_str!("../../../../bench/duel/CAPACITES.md");

/// Ce que la demande attend, dit au juge : durée et format (tirés des attentes du scénario).
#[derive(Debug, Clone, Default)]
pub struct Brief {
    /// « at most 45 s », « about 40 s », « between 15 and 90 s each » ; `None` = pas de durée.
    pub duration: Option<String>,
    /// `Some(true)` : vertical 9:16 attendu ; `Some(false)` : horizontal ; `None` : libre.
    pub vertical: Option<bool>,
    /// Format de la séquence de départ (largeur, hauteur).
    pub source: (u32, u32),
    /// Ce que sont les rushes (scénario), dit au juge.
    pub rushes: Option<String>,
}

impl Brief {
    /// Ce que les attentes (déjà complétées par `Expect::with_defaults`) disent de la durée et
    /// du format. `source` : format de la séquence de départ.
    pub fn of(expect: &Expect, source: (u32, u32)) -> Brief {
        let duration = match (expect.max_duration_s, expect.requested_s, expect.duration_s) {
            (Some(max), _, _) => Some(format!("at most {max} s")),
            (None, Some(about), _) => Some(format!("about {about} s")),
            (None, None, Some([min, max])) => {
                Some(format!("between {min} and {max} s for each sequence"))
            }
            _ => None,
        };
        Brief {
            duration,
            vertical: expect.vertical,
            source,
            rushes: None,
        }
    }

    fn format(&self) -> String {
        let (w, h) = self.source;
        match self.vertical {
            Some(true) => "vertical 9:16".into(),
            Some(false) => format!("horizontal, like the source ({w}×{h})"),
            None => format!(
                "not imposed: keeping the source format ({w}×{h}) is right, do NOT ask for vertical"
            ),
        }
    }
}
/// Tarif pris au plus haut des Flash (3.5 Flash : 1,50 $ / 9 $ par million de tokens, comme
/// `bench/style-refs/tiktok-refs.sh`) : la dépense réelle est au plus celle-ci.
const USD_PER_INPUT_TOKEN: f64 = 1.5e-6;
const USD_PER_OUTPUT_TOKEN: f64 = 9e-6;
/// Images par seconde lues par Gemini dans la vidéo (1 par défaut ; 2 pour voir les coupes).
pub const VIDEO_FPS: u32 = 2;
/// Estimation avant l'appel : tokens par image, par seconde de son, du texte, et de sortie
/// (réflexion comprise, bornée par `MAX_OUTPUT_TOKENS`). Recalée le 2026-12-01 sur le banc
/// complet (11 jugements de 26 à 90 s : 0,209 $, 0,019 $ chacun en moyenne) en restant au double
/// du mesuré : à 300 tokens par image, un aperçu de 90 s était prévu à 0,115 $ et refusé sous un
/// plafond de 0,10 $ alors qu'il en coûte ~0,023 $.
const TOKENS_PER_FRAME: f64 = 100.0;
const TOKENS_PER_AUDIO_SECOND: f64 = 32.0;
const PROMPT_TOKENS: f64 = 2_000.0;
const EXPECTED_OUTPUT_TOKENS: f64 = 5_000.0;
const MAX_OUTPUT_TOKENS: u32 = 8_192;

/// Un problème relevé par le juge, à son instant dans l'aperçu.
#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub at_s: f64,
    pub text: String,
}

/// La note du juge pour un scénario.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    pub model: String,
    /// Une note de 0 à 10 par critère, dans l'ordre de `CRITERIA`.
    pub scores: Vec<(String, u32)>,
    /// Note globale sur 100.
    pub total: u32,
    pub problems: Vec<Problem>,
    /// Ce qu'un monteur pro aurait fait AVEC les outils de Bob (`CAPACITES.md`) et qu'il n'a pas fait.
    pub missing: Vec<Problem>,
    /// Ce que Bob a fait et qui se ferait mieux, et comment.
    pub better: Vec<Problem>,
    /// Changements de MÉTHODE pour Bob (valables au-delà de cette vidéo).
    pub method: Vec<String>,
    pub usd: f64,
}

/// Le choix du juge entre deux montages de la même demande.
#[derive(Debug, Clone, PartialEq)]
pub struct Preference {
    /// `A`, `B` ou `tie`, dans l'ordre MONTRÉ au juge.
    pub choice: String,
    /// Écart ressenti, 0 (égal) à 10 (sans comparaison).
    pub gap: u32,
    pub why: String,
    pub usd: f64,
}

/// Consigne du duel : la même demande, deux montages, lequel publierait un monteur exigeant.
pub fn prefer_instructions(prompt: &str, skills: &[String], brief: &Brief) -> String {
    format!(
        "You are a demanding social media video editor. VIDEO A and VIDEO B are two automatic \
        edits of the SAME rushes for the same request from the user (in French): «{prompt}». \
        Style guides checked by the user: {skills}. Expected duration: {duration}. Expected \
        format: {format}. Both are real exports of the editing app, reduced in size.{rushes} \
        Judge ONLY against this request: never prefer an edit for something nobody asked for. \
        Which one would you publish? Answer with JSON only: {{\"preference\":\"A\"|\"B\"|\"tie\",\
        \"ecart\":n (0 = equal, 10 = no contest),\"pourquoi\":\"two short sentences in French\"}}",
        skills = if skills.is_empty() {
            "none".to_string()
        } else {
            skills.join(", ")
        },
        duration = brief.duration.as_deref().unwrap_or("not specified"),
        format = brief.format(),
        rushes = brief
            .rushes
            .as_deref()
            .map_or(String::new(), |r| format!(" The rushes: {r}.")),
    )
}

/// Lit la réponse du duel ; une préférence absente ou inconnue est une erreur.
pub fn parse_preference(text: &str, usd: f64) -> Result<Preference, String> {
    let json: Value = text
        .find('{')
        .zip(text.rfind('}'))
        .and_then(|(a, b)| serde_json::from_str(&text[a..=b]).ok())
        .ok_or("réponse illisible")?;
    let choice = json["preference"].as_str().unwrap_or_default().to_string();
    if !["A", "B", "tie"].contains(&choice.as_str()) {
        return Err(format!("préférence inconnue : {choice:?}"));
    }
    Ok(Preference {
        choice,
        gap: json["ecart"].as_u64().unwrap_or(0).min(10) as u32,
        why: json["pourquoi"].as_str().unwrap_or_default().to_string(),
        usd,
    })
}

/// Clé Gemini : `GEMINI_API_KEY`, sinon le trousseau macOS (service `gemini-api`). Jamais affichée.
pub fn key() -> Option<String> {
    if let Ok(k) = std::env::var("GEMINI_API_KEY")
        && !k.trim().is_empty()
    {
        return Some(k.trim().to_string());
    }
    let out = std::process::Command::new("security")
        .args(["find-generic-password", "-s", "gemini-api", "-w"])
        .output()
        .ok()?;
    let k = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !k.is_empty()).then_some(k)
}

/// Dollars d'un appel d'après ses tokens d'usage (réflexion comptée en sortie).
pub fn usd(input_tokens: u64, output_tokens: u64) -> f64 {
    input_tokens as f64 * USD_PER_INPUT_TOKEN + output_tokens as f64 * USD_PER_OUTPUT_TOKEN
}

/// Coût probable du jugement d'un aperçu de `seconds` secondes.
pub fn estimate_usd(seconds: f64) -> f64 {
    let input = seconds * (f64::from(VIDEO_FPS) * TOKENS_PER_FRAME + TOKENS_PER_AUDIO_SECOND)
        + PROMPT_TOKENS;
    input * USD_PER_INPUT_TOKEN + EXPECTED_OUTPUT_TOKENS * USD_PER_OUTPUT_TOKEN
}

/// Consigne envoyée avec la vidéo : la demande, les skills cochés, la durée et le format
/// attendus, ce que montre l'aperçu, la grille. Le juge note selon la DEMANDE : rien n'est
/// retiré pour ce que personne n'a demandé (format vertical, sous-titres, titres, musique).
pub fn instructions(prompt: &str, skills: &[String], brief: &Brief, preview: &Preview) -> String {
    let sequences: Vec<String> = preview
        .sequences
        .iter()
        .zip(&preview.formats)
        .map(|((name, start, shown, real), (w, h))| {
            let cut = if shown + 0.05 < *real {
                format!(
                    ", {real:.1} s in total, CUT for this preview: its abrupt end at {:.1} s is not a problem",
                    start + shown
                )
            } else {
                String::new()
            };
            format!(
                "\"{name}\" ({w}×{h}) from {start:.1} s to {:.1} s{cut}",
                start + shown
            )
        })
        .collect();
    let cuts: Vec<String> = preview.cuts.iter().map(|c| format!("{c:.2}")).collect();
    let grid: Vec<String> = CRITERIA
        .iter()
        .map(|(k, what)| format!("- {k}: {what}"))
        .collect();
    let fields: Vec<String> = CRITERIA.iter().map(|(k, _)| format!("\"{k}\":n")).collect();
    format!(
        "You are a demanding social media video editor. Watch and listen to the RESULT of an \
        automatic edit, made for this request from the user (in French): «{prompt}»\n\
        Style guides checked by the user: {skills}.\n\
        Expected duration: {duration}. Expected format: {format}.\n\
        Judge ONLY against this request and these style guides: never lower a score for \
        something nobody asked for (vertical format, captions, titles, music, a hook, more \
        cuts). A criterion with nothing to judge (no text, no cut) gets 10 when nothing is wrong.\n\
        The video ({seconds:.1} s) shows: {sequences}.\n\
        Measured cuts between shots (seconds of this video): {cuts}.\n\
        It is the real export of the editing app, reduced to {height} px high: framing, crops, \
        captions with their active word, titles, shapes, effects, transitions and the sound mix \
        are what the user would publish. The source footage may already carry its own graphics \
        (slides, diagrams, lower thirds, logos, on-screen text): they come with the rushes, never \
        blame the edit for them, only for what it added, cut or framed.{rushes}\n\
        Score each criterion from 0 to 10:\n{grid}\n\
        \"total\": overall score out of 100 (not necessarily the mean), on this scale: 90 to 100 = \
        what a professional editor would publish as is for this request; 75 to 89 = publishable, \
        a few small flaws a viewer may notice; 50 to 74 = clear flaws a viewer notices (cut \
        mid-sentence, face out of frame, unreadable text, request partly done); under 50 = not \
        publishable. Small or arguable details cost a few points, not tens; a flaw is counted \
        once, in the criterion it belongs to.\n\
        \"problemes\": 1 to 3 concrete problems, the worst first, each with its time in seconds \
        of this video, one short sentence in French.\n\
        The editor had THIS toolbox, all usable in one request:\n{toolbox}\n\
        Then, to make the editor better, in French, concrete and short:\n\
        \"manque\": 1 to 4 things a professional editor would have ADDED with these tools for this \
        request and style (which tool, where, why), with their time; none if nothing is missing.\n\
        \"mieux\": 1 to 4 things the editor did that a professional would do better, and exactly how.\n\
        \"methode\": 1 to 3 changes to the editor's METHOD that would improve all his edits of this \
        kind, not only this one.\n\
        Answer with JSON only: {{{fields},\"total\":n,\"problemes\":[{{\"instant_s\":12.5,\"probleme\":\"…\"}}],\
        \"manque\":[{{\"instant_s\":3.0,\"quoi\":\"…\"}}],\"mieux\":[{{\"instant_s\":8.0,\"quoi\":\"…\"}}],\
        \"methode\":[\"…\"]}}",
        skills = if skills.is_empty() {
            "none".to_string()
        } else {
            skills.join(", ")
        },
        toolbox = TOOLBOX,
        rushes = brief.rushes.as_deref().map_or(String::new(), |r| format!(
            " The rushes given to the editor: {r}."
        )),
        seconds = preview.seconds,
        sequences = sequences.join("; "),
        cuts = if cuts.is_empty() {
            "none".to_string()
        } else {
            cuts.join(", ")
        },
        duration = brief.duration.as_deref().unwrap_or("not specified"),
        format = brief.format(),
        height = crate::preview::HEIGHT,
        grid = grid.join("\n"),
        fields = fields.join(","),
    )
}

/// Corps de `generateContent` : la vidéo en ligne (base64), lue à `VIDEO_FPS`, puis la consigne.
pub fn request_body(video_base64: &str, instructions: &str) -> Value {
    json!({
        "contents": [{"parts": [
            {"inline_data": {"mime_type": "video/mp4", "data": video_base64},
             "video_metadata": {"fps": VIDEO_FPS}},
            {"text": instructions}
        ]}],
        "generationConfig": {
            "responseMimeType": "application/json",
            "maxOutputTokens": MAX_OUTPUT_TOKENS,
            // Réflexion moyenne : en « low », le juge notait tout entre 52 et 65, vrais montages
            // pro compris (calibration du 2026-12-01) ; la sortie coûte 6 fois l'entrée.
            "thinkingConfig": {"thinkingLevel": "medium"}
        }
    })
}

/// Tokens d'entrée et de sortie (réflexion comprise) d'une réponse.
pub fn usage(reply: &Value) -> (u64, u64) {
    let u = &reply["usageMetadata"];
    let n = |k: &str| u[k].as_u64().unwrap_or(0);
    (
        n("promptTokenCount"),
        n("candidatesTokenCount") + n("thoughtsTokenCount"),
    )
}

/// La médiane de plusieurs jugements de la même vidéo (moyenne pour deux) : notes arrondies,
/// problèmes du plus sévère. `None` sans jugement.
pub fn median(mut verdicts: Vec<Verdict>) -> Option<Verdict> {
    if verdicts.is_empty() {
        return None;
    }
    verdicts.sort_by_key(|v| v.total);
    let n = verdicts.len();
    let mid = |f: &dyn Fn(&Verdict) -> u32| -> u32 {
        let mut values: Vec<u32> = verdicts.iter().map(f).collect();
        values.sort_unstable();
        if n % 2 == 1 {
            values[n / 2]
        } else {
            (values[n / 2 - 1] + values[n / 2]).div_ceil(2)
        }
    };
    let total = mid(&|v| v.total);
    let scores = verdicts[0]
        .scores
        .iter()
        .map(|(k, _)| {
            let of = |v: &Verdict| v.scores.iter().find(|(x, _)| x == k).map_or(0, |(_, s)| *s);
            (k.clone(), mid(&of))
        })
        .collect();
    // Les retours des deux jugements, le plus sévère d'abord, sans doublon.
    let gather = |pick: &dyn Fn(&Verdict) -> Vec<Problem>| -> Vec<Problem> {
        let mut out: Vec<Problem> = Vec::new();
        for p in verdicts.iter().flat_map(pick) {
            if !out.iter().any(|q| q.text == p.text) {
                out.push(p);
            }
        }
        out.truncate(6);
        out
    };
    let missing = gather(&|v| v.missing.clone());
    let better = gather(&|v| v.better.clone());
    let mut method: Vec<String> = Vec::new();
    for m in verdicts.iter().flat_map(|v| v.method.clone()) {
        if !method.contains(&m) {
            method.push(m);
        }
    }
    method.truncate(4);
    let usd = verdicts.iter().map(|v| v.usd).sum();
    let strictest = verdicts.swap_remove(0);
    Some(Verdict {
        model: strictest.model,
        scores,
        total,
        problems: strictest.problems,
        missing,
        better,
        method,
        usd,
    })
}

/// Lit la réponse de Gemini : JSON de la grille, notes bornées, total recalculé s'il manque.
/// Un critère absent, une réponse vide ou tronquée sont des erreurs (jamais une note inventée).
pub fn parse_reply(model: &str, reply: &Value) -> Result<Verdict, String> {
    let candidate = &reply["candidates"][0];
    let finish = candidate["finishReason"].as_str().unwrap_or("");
    // Les parties de réflexion (`thought: true`) ne sont pas la réponse.
    let text: String = candidate["content"]["parts"]
        .as_array()
        .map(|parts| {
            parts
                .iter()
                .filter(|p| !p["thought"].as_bool().unwrap_or(false))
                .filter_map(|p| p["text"].as_str())
                .collect()
        })
        .unwrap_or_default();
    if text.trim().is_empty() {
        return Err(format!(
            "réponse vide ({}{})",
            if finish.is_empty() { "?" } else { finish },
            reply["error"]["message"]
                .as_str()
                .map_or(String::new(), |m| format!(" : {m}"))
        ));
    }
    let truncated = if finish == "MAX_TOKENS" {
        " (tronquée : MAX_TOKENS)"
    } else {
        ""
    };
    let grid: Value = text
        .find('{')
        .zip(text.rfind('}'))
        .and_then(|(a, b)| serde_json::from_str(&text[a..=b]).ok())
        .ok_or_else(|| {
            let start: String = text.chars().take(160).collect();
            format!("réponse illisible{truncated} : {start}")
        })?;
    let mut scores = Vec::new();
    for (k, _) in CRITERIA {
        let n = grid[k]
            .as_f64()
            .ok_or_else(|| format!("champ manquant : {k}{truncated}"))?;
        scores.push((k.to_string(), n.round().clamp(0.0, 10.0) as u32));
    }
    let mean = scores.iter().map(|(_, n)| f64::from(*n)).sum::<f64>() / scores.len() as f64;
    let total = grid["total"]
        .as_f64()
        .unwrap_or(mean * 10.0)
        .round()
        .clamp(0.0, 100.0) as u32;
    let problems = grid["problemes"]
        .as_array()
        .map(|list| {
            list.iter()
                .take(3)
                .filter_map(|p| {
                    let text = p["probleme"].as_str()?.trim().to_string();
                    let at_s = p["instant_s"]
                        .as_f64()
                        .or_else(|| seconds_of(p["instant_s"].as_str()?))
                        .unwrap_or(0.0);
                    Some(Problem { at_s, text })
                })
                .collect()
        })
        .unwrap_or_default();
    let advice = |key: &str, field: &str| -> Vec<Problem> {
        grid[key]
            .as_array()
            .map(|list| {
                list.iter()
                    .take(4)
                    .filter_map(|p| {
                        let text = p[field].as_str()?.trim().to_string();
                        let at_s = p["instant_s"].as_f64().unwrap_or(0.0);
                        Some(Problem { at_s, text })
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let missing = advice("manque", "quoi");
    let better = advice("mieux", "quoi");
    let method: Vec<String> = grid["methode"]
        .as_array()
        .map(|l| {
            l.iter()
                .take(3)
                .filter_map(|m| m.as_str().map(|s| s.trim().to_string()))
                .collect()
        })
        .unwrap_or_default();
    let (input, output) = usage(reply);
    Ok(Verdict {
        model: model.to_string(),
        scores,
        total,
        problems,
        missing,
        better,
        method,
        usd: usd(input, output),
    })
}

/// « 12.5 », « 0:12 » ou « 1:02.5 » en secondes.
fn seconds_of(text: &str) -> Option<f64> {
    let text = text.trim().trim_end_matches('s').trim();
    match text.split_once(':') {
        Some((m, s)) => Some(m.trim().parse::<f64>().ok()? * 60.0 + s.trim().parse::<f64>().ok()?),
        None => text.parse().ok(),
    }
}

/// Modèle saturé ou indisponible : on passe au suivant (seul cas où un autre appel part).
pub fn is_saturated(error: &LlmError) -> bool {
    match error {
        LlmError::Http { status, message } => {
            matches!(status, 429 | 500 | 503 | 504)
                || ["high demand", "overloaded", "UNAVAILABLE"]
                    .iter()
                    .any(|m| message.contains(m))
        }
        // Délai dépassé ou connexion coupée : vu sous surcharge (`perception_bench`).
        LlmError::Network(_) => true,
        _ => false,
    }
}

/// Le juge et sa dépense du banc.
pub struct Judge {
    pub key: String,
    pub models: Vec<String>,
    pub cap: f64,
    pub spent: Cell<f64>,
}

impl Judge {
    pub fn new(key: String, models: &str, cap: f64) -> Judge {
        Judge {
            key,
            models: models
                .split(',')
                .map(|m| m.trim().to_string())
                .filter(|m| !m.is_empty())
                .collect(),
            cap,
            spent: Cell::new(0.0),
        }
    }

    /// Juge un aperçu : refusé si son coût prévu dépasse le plafond, un appel par modèle tant que
    /// le précédent est saturé. Toute réponse reçue est comptée, même illisible.
    /// Juge `runs` fois la même vidéo et garde la médiane (un même montage variait de ±5 points
    /// d'un banc à l'autre) : notes moyennées, problèmes du jugement le plus sévère, coûts
    /// additionnés. Un jugement en échec est ignoré tant qu'un autre réussit.
    pub fn judge_median(
        &self,
        transport: &dyn Transport,
        video: &[u8],
        instructions: &str,
        seconds: f64,
        runs: usize,
    ) -> Result<Verdict, String> {
        let mut done = Vec::new();
        let mut last_error = String::new();
        for _ in 0..runs.max(1) {
            match self.judge(transport, video, instructions, seconds) {
                Ok(v) => done.push(v),
                Err(e) => last_error = e,
            }
        }
        median(done).ok_or(last_error)
    }

    /// Demande libre au modèle vidéo (Bob v2 dans le banc : visionnage d'un média, relecture d'un
    /// brouillon) : la vidéo en ligne, la consigne, une réponse JSON lue telle quelle. Même
    /// plafond et même relais de modèles que le juge. Rend (JSON, coût en dollars).
    pub fn ask(
        &self,
        transport: &dyn Transport,
        video: &[u8],
        prompt: &str,
        fps: f64,
        seconds: f64,
    ) -> Result<(Value, f64), String> {
        let estimate = estimate_usd(seconds * fps / f64::from(VIDEO_FPS));
        if self.spent.get() + estimate > self.cap {
            return Err(format!(
                "plafond du modèle vidéo : {:.3} $ dépensés + {estimate:.3} $ prévus > {:.2} $",
                self.spent.get(),
                self.cap
            ));
        }
        use base64::Engine;
        let mut body = request_body(
            &base64::engine::general_purpose::STANDARD.encode(video),
            prompt,
        );
        body["contents"][0]["parts"][0]["video_metadata"]["fps"] = json!(fps);
        body["generationConfig"]["maxOutputTokens"] = json!(16_384);
        let mut errors = Vec::new();
        for model in &self.models {
            let request = HttpRequest {
                url: format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                ),
                headers: vec![("x-goog-api-key".into(), self.key.clone())],
                body: body.clone(),
            };
            match transport.send(&request) {
                Ok(reply) => {
                    let (input, output) = usage(&reply);
                    let cost = usd(input, output);
                    self.spent.set(self.spent.get() + cost);
                    let text: String = reply["candidates"][0]["content"]["parts"]
                        .as_array()
                        .map(|parts| {
                            parts
                                .iter()
                                .filter(|p| !p["thought"].as_bool().unwrap_or(false))
                                .filter_map(|p| p["text"].as_str())
                                .collect()
                        })
                        .unwrap_or_default();
                    let json = text
                        .find('{')
                        .zip(text.rfind('}'))
                        .and_then(|(a, b)| serde_json::from_str::<Value>(&text[a..=b]).ok())
                        .ok_or_else(|| {
                            format!(
                                "{model} : réponse illisible ({})",
                                reply["candidates"][0]["finishReason"]
                            )
                        })?;
                    return Ok((json, cost));
                }
                Err(e) if is_saturated(&e) => errors.push(format!("{model} : {e}")),
                Err(e) => {
                    errors.push(format!("{model} : {e}"));
                    break;
                }
            }
        }
        Err(errors.join(" ; "))
    }

    /// Duel à l'aveugle : les deux vidéos l'une après l'autre (« A » puis « B », l'ordre est tiré
    /// par l'appelant), puis la question de la préférence. Rend ("A" | "B" | "tie", écart 0 à
    /// 10, raison en français, coût).
    pub fn prefer(
        &self,
        transport: &dyn Transport,
        a: &[u8],
        b: &[u8],
        instructions: &str,
        seconds: f64,
    ) -> Result<Preference, String> {
        let estimate = 2.0 * estimate_usd(seconds);
        if self.spent.get() + estimate > self.cap {
            return Err(format!(
                "plafond du juge : {:.3} $ dépensés + {estimate:.3} $ prévus > {:.2} $",
                self.spent.get(),
                self.cap
            ));
        }
        use base64::Engine;
        let video = |bytes: &[u8]| {
            json!({"inline_data": {"mime_type": "video/mp4",
                "data": base64::engine::general_purpose::STANDARD.encode(bytes)},
                "video_metadata": {"fps": VIDEO_FPS}})
        };
        let body = json!({
            "contents": [{"parts": [
                {"text": "VIDEO A:"}, video(a),
                {"text": "VIDEO B:"}, video(b),
                {"text": instructions}
            ]}],
            "generationConfig": {
                "responseMimeType": "application/json",
                "maxOutputTokens": MAX_OUTPUT_TOKENS,
                "thinkingConfig": {"thinkingLevel": "medium"}
            }
        });
        let mut errors = Vec::new();
        for model in &self.models {
            let request = HttpRequest {
                url: format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                ),
                headers: vec![("x-goog-api-key".into(), self.key.clone())],
                body: body.clone(),
            };
            match transport.send(&request) {
                Ok(reply) => {
                    let (input, output) = usage(&reply);
                    let cost = usd(input, output);
                    self.spent.set(self.spent.get() + cost);
                    let text: String = reply["candidates"][0]["content"]["parts"]
                        .as_array()
                        .map(|parts| {
                            parts
                                .iter()
                                .filter(|p| !p["thought"].as_bool().unwrap_or(false))
                                .filter_map(|p| p["text"].as_str())
                                .collect()
                        })
                        .unwrap_or_default();
                    return parse_preference(&text, cost).map_err(|e| format!("{model} : {e}"));
                }
                Err(e) if is_saturated(&e) => errors.push(format!("{model} : {e}")),
                Err(e) => {
                    errors.push(format!("{model} : {e}"));
                    break;
                }
            }
        }
        Err(errors.join(" ; "))
    }

    pub fn judge(
        &self,
        transport: &dyn Transport,
        video: &[u8],
        instructions: &str,
        seconds: f64,
    ) -> Result<Verdict, String> {
        let estimate = estimate_usd(seconds);
        if self.spent.get() + estimate > self.cap {
            return Err(format!(
                "plafond du juge : {:.3} $ dépensés + {estimate:.3} $ prévus > {:.2} $ (DUEL_JUDGE_MAX_USD)",
                self.spent.get(),
                self.cap
            ));
        }
        use base64::Engine;
        let body = request_body(
            &base64::engine::general_purpose::STANDARD.encode(video),
            instructions,
        );
        let mut errors = Vec::new();
        for model in &self.models {
            let request = HttpRequest {
                url: format!(
                    "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent"
                ),
                headers: vec![("x-goog-api-key".into(), self.key.clone())],
                body: body.clone(),
            };
            match transport.send(&request) {
                Ok(reply) => {
                    let (input, output) = usage(&reply);
                    self.spent.set(self.spent.get() + usd(input, output));
                    return parse_reply(model, &reply).map_err(|e| format!("{model} : {e}"));
                }
                Err(e) if is_saturated(&e) => errors.push(format!("{model} : {e}")),
                Err(e) => {
                    errors.push(format!("{model} : {e}"));
                    break;
                }
            }
        }
        Err(errors.join(" ; "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::path::PathBuf;

    fn preview() -> Preview {
        Preview {
            path: PathBuf::from("x.mp4"),
            seconds: 42.0,
            sequences: vec![("Extrait 1".into(), 0.0, 42.0, 42.0)],
            formats: vec![(1920, 1080)],
            cuts: vec![3.5, 10.25],
        }
    }

    fn reply(text: &str, finish: &str) -> Value {
        json!({
            "candidates": [{"content": {"parts": [
                {"text": "je réfléchis", "thought": true},
                {"text": text}
            ]}, "finishReason": finish}],
            "usageMetadata": {"promptTokenCount": 20_000, "candidatesTokenCount": 300,
                "thoughtsTokenCount": 700}
        })
    }

    const FULL: &str = r#"{"demande":8,"story":7,"takes":6,"cuts":7,"rhythm":9,"framing":5,"text":7,"emphasis":7,"ending":8,
        "total":71,"problemes":[{"instant_s":12.5,"probleme":"Coupe au milieu d'un mot."},
        {"instant_s":"0:31","probleme":"Titre sur le visage."}]}"#;

    /// Rejoue des réponses enregistrées et garde les modèles appelés.
    struct Replay {
        replies: RefCell<Vec<Result<Value, LlmError>>>,
        called: RefCell<Vec<String>>,
    }

    impl Transport for Replay {
        fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
            self.called.borrow_mut().push(request.url.clone());
            self.replies.borrow_mut().remove(0)
        }
    }

    fn replay(replies: Vec<Result<Value, LlmError>>) -> Replay {
        Replay {
            replies: RefCell::new(replies),
            called: RefCell::new(Vec::new()),
        }
    }

    #[test]
    fn the_request_sends_the_video_inline_with_the_grid_and_asks_for_json() {
        let text = instructions(
            "Ajoute un titre d'accroche au début.",
            &["genez.titres".into()],
            &Brief::default(),
            &preview(),
        );
        let body = request_body("QUJD", &text);
        let parts = &body["contents"][0]["parts"];
        assert_eq!(parts[0]["inline_data"]["mime_type"], "video/mp4");
        assert_eq!(parts[0]["inline_data"]["data"], "QUJD");
        assert_eq!(parts[0]["video_metadata"]["fps"], VIDEO_FPS);
        assert_eq!(
            body["generationConfig"]["responseMimeType"],
            "application/json"
        );
        let prompt = parts[1]["text"].as_str().unwrap();
        for needle in [
            "Ajoute un titre d'accroche",
            "genez.titres",
            "3.50, 10.25",
            "\"Extrait 1\" (1920×1080) from 0.0 s to 42.0 s",
            "\"total\":n",
        ] {
            assert!(prompt.contains(needle), "{needle} absent de : {prompt}");
        }
        for (k, _) in CRITERIA {
            assert!(prompt.contains(&format!("\"{k}\":n")), "{k}");
        }
    }

    #[test]
    fn the_judge_is_told_the_expected_duration_and_format_and_not_to_ask_for_more() {
        let brief = |expect: Expect| Brief::of(&expect, (1920, 1080));
        let text = |b: &Brief| instructions("Ajoute des sous-titres.", &[], b, &preview());
        // Rien sur le format : garder le 16:9 est juste, le juge ne doit pas réclamer le vertical.
        let free = text(&brief(Expect::default()));
        assert!(free.contains("Expected duration: not specified"), "{free}");
        assert!(free.contains("do NOT ask for vertical"), "{free}");
        assert!(free.contains("never lower a score for something nobody asked for"));
        let tiktok = text(&brief(Expect {
            vertical: Some(true),
            max_duration_s: Some(45.0),
            duration_s: Some([15.0, 47.0]),
            ..Expect::default()
        }));
        assert!(
            tiktok.contains("Expected duration: at most 45 s"),
            "{tiktok}"
        );
        assert!(
            tiktok.contains("Expected format: vertical 9:16"),
            "{tiktok}"
        );
        let about = brief(Expect {
            requested_s: Some(40.0),
            ..Expect::default()
        });
        assert_eq!(about.duration.as_deref(), Some("about 40 s"));
    }

    #[test]
    fn a_sequence_cut_for_the_preview_is_flagged_so_its_end_is_not_judged() {
        let mut p = preview();
        p.sequences = vec![
            ("TikTok 1".into(), 0.0, 60.0, 60.0),
            ("TikTok 2".into(), 60.0, 30.0, 55.0),
        ];
        p.formats = vec![(1080, 1920), (1080, 1920)];
        let text = instructions("x", &[], &Brief::default(), &p);
        assert!(
            text.contains(
                "55.0 s in total, CUT for this preview: its abrupt end at 90.0 s is not a problem"
            ),
            "{text}"
        );
    }

    #[test]
    fn a_valid_reply_gives_every_score_the_total_the_problems_and_the_cost() {
        let v = parse_reply("gemini-3.8-flash", &reply(FULL, "STOP")).unwrap();
        assert_eq!(v.total, 71);
        assert_eq!(v.scores.len(), CRITERIA.len());
        assert_eq!(v.scores[5], ("framing".to_string(), 5));
        assert_eq!(v.problems.len(), 2);
        assert_eq!(v.problems[0].at_s, 12.5);
        assert_eq!(v.problems[1].at_s, 31.0);
        assert!((v.usd - (20_000.0 * 1.5e-6 + 1_000.0 * 9e-6)).abs() < 1e-9);
    }

    #[test]
    fn the_judge_says_what_a_pro_would_add_do_better_and_change_in_the_method() {
        let text = r#"{"demande":8,"story":7,"takes":6,"cuts":7,"rhythm":9,"framing":5,"text":7,"emphasis":7,"ending":8,"total":71,
            "problemes":[],"manque":[{"instant_s":3,"quoi":"Un zoom d'impact sur la chute."}],
            "mieux":[{"instant_s":8,"quoi":"Sous-titres plus courts."}],
            "methode":["Monter les prises finales seulement."]}"#;
        let v = parse_reply("m", &reply(text, "STOP")).unwrap();
        assert_eq!(v.missing[0].text, "Un zoom d'impact sur la chute.");
        assert_eq!(v.missing[0].at_s, 3.0);
        assert_eq!(v.better.len(), 1);
        assert_eq!(v.method, ["Monter les prises finales seulement."]);
        // La consigne donne au juge la boîte à outils de Bob.
        assert!(TOOLBOX.contains("Sound effects bank"));
    }

    #[test]
    fn scores_out_of_range_are_clamped_and_a_missing_total_is_the_mean() {
        let text = r#"{"demande":12,"story":5,"takes":-1,"cuts":5,"rhythm":5,"framing":5,"text":5,"emphasis":5,"ending":5}"#;
        let v = parse_reply("m", &reply(text, "STOP")).unwrap();
        assert_eq!(v.scores[0].1, 10);
        assert_eq!(v.scores[2].1, 0);
        assert_eq!(v.total, 50);
        assert!(v.problems.is_empty());
    }

    #[test]
    fn a_truncated_reply_is_an_error_that_says_so() {
        let e =
            parse_reply("m", &reply(r#"{"demande":8,"textes":6,"ry"#, "MAX_TOKENS")).unwrap_err();
        assert!(e.contains("tronquée"), "{e}");
    }

    #[test]
    fn a_missing_criterion_is_an_error_not_a_zero() {
        let text = r#"{"demande":8,"story":7,"takes":6,"cuts":7,"rhythm":9,"framing":5,"text":7,"emphasis":7,"total":70}"#;
        let e = parse_reply("m", &reply(text, "STOP")).unwrap_err();
        assert!(e.contains("champ manquant : ending"), "{e}");
    }

    #[test]
    fn an_empty_reply_is_an_error() {
        let e = parse_reply("m", &json!({"candidates": [{"finishReason": "SAFETY"}]})).unwrap_err();
        assert!(e.contains("SAFETY"), "{e}");
    }

    #[test]
    fn the_judge_sends_nothing_when_the_estimate_would_pass_the_cap() {
        let judge = Judge::new("k".into(), DEFAULT_MODELS, 0.5);
        judge.spent.set(0.5 - estimate_usd(60.0) + 0.001);
        let transport = replay(vec![]);
        let e = judge.judge(&transport, b"mp4", "x", 60.0).unwrap_err();
        assert!(e.contains("plafond"), "{e}");
        assert!(transport.called.borrow().is_empty());
    }

    #[test]
    fn a_minute_of_preview_costs_a_few_cents_at_most() {
        let e = estimate_usd(60.0);
        assert!(e > 0.02 && e < 0.1, "{e}");
    }

    #[test]
    fn a_saturated_model_hands_over_to_the_next_and_the_cost_is_counted() {
        let judge = Judge::new("k".into(), "a-flash,b-flash,c-flash", 0.5);
        let transport = replay(vec![
            Err(LlmError::Http {
                status: 503,
                message: "This model is currently experiencing high demand.".into(),
            }),
            Ok(reply(FULL, "STOP")),
        ]);
        let v = judge.judge(&transport, b"mp4", "x", 30.0).unwrap();
        assert_eq!(v.model, "b-flash");
        assert_eq!(transport.called.borrow().len(), 2);
        assert!((judge.spent.get() - v.usd).abs() < 1e-12);
    }

    #[test]
    fn any_other_error_stops_without_trying_another_model() {
        let judge = Judge::new("k".into(), "a-flash,b-flash", 0.5);
        let transport = replay(vec![Err(LlmError::Http {
            status: 400,
            message: "bad request".into(),
        })]);
        assert!(judge.judge(&transport, b"mp4", "x", 30.0).is_err());
        assert_eq!(transport.called.borrow().len(), 1);
        assert_eq!(judge.spent.get(), 0.0);
    }
}
