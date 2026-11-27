//! `watch` (perception-v1 §11.3, décision du 2026-11-27) : Bob fait regarder ET écouter un extrait
//! de la séquence active par un modèle vidéo (Gemini), et ne reçoit que du texte. Facultatif :
//! l'outil n'est proposé que si la demande l'autorise (`AgentRequest::watch`, accord de
//! l'utilisateur, décompté en crédits).
//!
//! Ici : la définition de l'outil et la lecture de la demande. L'envoi est fait par l'hôte
//! (`AgentHost::watch`) : ce crate ne lit aucun média.

use crate::llm::ToolDef;
use crate::look::parse_timecode;
use editor_core::Flicks;
use editor_core::model::Sequence;
use serde_json::{Value, json};

pub const WATCH: &str = "watch";
/// Durée maximale d'un extrait, en secondes (coût et taille de l'envoi).
pub const MAX_SECONDS: i64 = 180;

/// Une demande validée : l'extrait de la séquence et la question posée au modèle vidéo.
#[derive(Debug, Clone, PartialEq)]
pub struct WatchRequest {
    pub start: Flicks,
    pub end: Flicks,
    pub question: String,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: WATCH.into(),
        description: format!(
            "Have a video model WATCH AND LISTEN to a range of the active sequence (up to \
            {MAX_SECONDS} s) and answer a question in text: laughter, tone, emotion, music, \
            sounds, on-screen text and motion over time. Timestamps in its answer are seconds \
            from the start of the range, precise to about one second: snap cuts locally. The \
            user already allowed it for this request: NEVER offer to watch, do it. A question or \
            an edit about laughter, reactions, tone or music (\"the funny moments\", \"where do \
            they laugh\") needs it: watch the likely moments first (loudest moments and funny \
            moments of `get_outline`, 15 to 40 s each, one call per moment), then answer from \
            what was heard. Not needed when the transcript or `look_sequence` answer. About 1 \
            credit per minute watched. Give \
            `start_f` and `end_f` (frame numbers) or `start_tc` and `end_tc` (`HH:MM:SS:FF`)."
        ),
        input_schema: json!({
            "type": "object",
            "properties": {
                "start_f": {"type": "integer", "minimum": 0},
                "end_f": {"type": "integer", "minimum": 1},
                "start_tc": {"type": "string"},
                "end_tc": {"type": "string"},
                "question": {"type": "string",
                    "description": "What to look or listen for, precisely."}
            },
            "required": ["question"]
        }),
    }
}

/// Lit et borne la demande. `Err` : message pour le modèle (que corriger).
pub fn parse(sequence: &Sequence, input: &Value) -> Result<WatchRequest, String> {
    let fps = sequence.fps;
    let frame = |f: &str, tc: &str| -> Result<i64, String> {
        match (input.get(f).and_then(Value::as_i64), input.get(tc)) {
            (Some(n), _) => Ok(n),
            (None, Some(text)) => parse_timecode(text.as_str().unwrap_or_default(), fps),
            (None, None) => Err(format!("give `{f}` or `{tc}`")),
        }
    };
    let (start, end) = (frame("start_f", "start_tc")?, frame("end_f", "end_tc")?);
    if start < 0 || end <= start {
        return Err("the range must have `end` after `start`".into());
    }
    let (start, end) = (Flicks::from_frame(start, fps), Flicks::from_frame(end, fps));
    if end > sequence.duration() {
        return Err("the range ends after the sequence".into());
    }
    if end - start > Flicks::from_seconds(MAX_SECONDS) {
        return Err(format!("at most {MAX_SECONDS} s per call: split the range"));
    }
    let question = input
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|q| !q.is_empty())
        .ok_or("`question` is required")?;
    Ok(WatchRequest {
        start,
        end,
        question: question.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor_core::ids::{ProjectId, SequenceId};
    use editor_core::model::Project;
    use editor_core::{Origin, Transaction, apply_transaction};

    /// Séquence à 30 i/s (défaut du projet) longue de `seconds` (un titre sur V1).
    fn sequence(seconds: i64) -> Sequence {
        let p = Project::new(ProjectId("p".into()), SequenceId("s".into()));
        let title = json!({"type": "AddTextClip", "id": "t", "track": "s.v1", "at": 0,
            "duration": Flicks::from_seconds(seconds).0, "text": "x"});
        let tx = Transaction {
            label: "t".into(),
            origin: Origin::User,
            commands: vec![serde_json::from_value(title).unwrap()],
        };
        let p = apply_transaction(&p, &tx).unwrap().project;
        p.active().unwrap().clone()
    }

    #[test]
    fn a_range_in_frames_becomes_a_range_in_flicks() {
        let input = json!({"start_f": 300, "end_f": 600, "question": "rires ?"});
        let r = parse(&sequence(600), &input).unwrap();
        assert_eq!(r.start, Flicks::from_seconds(10));
        assert_eq!(r.end, Flicks::from_seconds(20));
        assert_eq!(r.question, "rires ?");
    }

    #[test]
    fn a_range_in_timecodes_is_accepted() {
        let input = json!({"start_tc": "00:01:00:00", "end_tc": "00:01:30:00", "question": "ton"});
        let r = parse(&sequence(600), &input).unwrap();
        assert_eq!(r.end - r.start, Flicks::from_seconds(30));
    }

    #[test]
    fn a_range_longer_than_the_limit_is_refused() {
        let input = json!({"start_f": 0, "end_f": 30 * 200, "question": "x"});
        assert!(parse(&sequence(600), &input).unwrap_err().contains("split"));
    }

    #[test]
    fn a_range_past_the_end_or_without_question_is_refused() {
        let s = sequence(60);
        assert!(
            parse(
                &s,
                &json!({"start_f": 0, "end_f": 30 * 70, "question": "x"})
            )
            .is_err()
        );
        assert!(parse(&s, &json!({"start_f": 0, "end_f": 30})).is_err());
    }
}
