//! Questions à choix de Bob (2026-12-01, décision de l'utilisateur : « poser des questions en cas
//! de doute ») : quand deux lectures d'une demande donnent des montages très différents, Bob
//! appelle `ask_user`. La demande s'arrête là ; l'UI montre chaque question avec ses réponses en
//! boutons (celle par défaut en avant) et renvoie la demande complétée de la réponse choisie.
//!
//! Bob agit par défaut : la description de l'outil et le prompt réservent la question à une vraie
//! ambiguïté. La validation (pure) garantit la forme : 1 ou 2 questions, 2 à 4 réponses courtes,
//! une réponse par défaut prise parmi elles.

use crate::llm::ToolDef;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use specta::Type;

pub const ASK_USER: &str = "ask_user";
/// Questions par appel, au plus.
pub const MAX_QUESTIONS: usize = 2;
/// Réponses par question : au moins 2, au plus 4.
pub const MIN_CHOICES: usize = 2;
pub const MAX_CHOICES: usize = 4;
/// Longueur d'une question et d'une réponse, en caractères (un bouton reste court).
const MAX_QUESTION_CHARS: usize = 160;
const MAX_CHOICE_CHARS: usize = 48;

/// Une question posée à l'utilisateur, avec ses réponses et celle que Bob prendrait.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct AgentQuestion {
    pub question: String,
    /// Réponses proposées, dans l'ordre de Bob (2 à 4).
    pub choices: Vec<String>,
    /// La réponse mise en avant : toujours l'une de `choices`.
    pub default: String,
}

pub fn tool_definition() -> ToolDef {
    ToolDef {
        name: ASK_USER.into(),
        description: "Ask ONLY if the request is truly ambiguous (two readings give very \
            different edits); otherwise act. Ends the request: the user clicks an answer and the \
            request comes back with it. At most 2 questions, 2 to 4 short choices each, `default` \
            = the choice you would make."
            .into(),
        input_schema: json!({
            "type": "object",
            "properties": {"questions": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "question": {"type": "string"},
                    "choices": {"type": "array", "items": {"type": "string"}},
                    "default": {"type": "string"}
                },
                "required": ["question", "choices", "default"]
            }}},
            "required": ["questions"]
        }),
    }
}

/// Lit et vérifie l'appel de Bob. L'erreur est écrite pour lui (il corrige et rappelle).
pub fn validate(input: &Value) -> Result<Vec<AgentQuestion>, String> {
    let list = input["questions"]
        .as_array()
        .ok_or("`questions` must be an array")?;
    if list.is_empty() || list.len() > MAX_QUESTIONS {
        return Err(format!("ask 1 to {MAX_QUESTIONS} questions"));
    }
    let mut out = Vec::new();
    for item in list {
        let question = text_of(&item["question"]);
        if question.is_empty() || question.chars().count() > MAX_QUESTION_CHARS {
            return Err(format!(
                "each `question` is one sentence of 1 to {MAX_QUESTION_CHARS} characters"
            ));
        }
        let choices: Vec<String> = item["choices"]
            .as_array()
            .map(|c| c.iter().map(text_of).collect())
            .unwrap_or_default();
        if choices.len() < MIN_CHOICES || choices.len() > MAX_CHOICES {
            return Err(format!(
                "\"{question}\": give {MIN_CHOICES} to {MAX_CHOICES} `choices`"
            ));
        }
        for (i, choice) in choices.iter().enumerate() {
            if choice.is_empty() || choice.chars().count() > MAX_CHOICE_CHARS {
                return Err(format!(
                    "\"{question}\": each choice is 1 to {MAX_CHOICE_CHARS} characters"
                ));
            }
            if choices[..i].contains(choice) {
                return Err(format!("\"{question}\": choice \"{choice}\" is repeated"));
            }
        }
        let default = text_of(&item["default"]);
        if !choices.contains(&default) {
            return Err(format!(
                "\"{question}\": `default` is required and must be one of the choices"
            ));
        }
        out.push(AgentQuestion {
            question,
            choices,
            default,
        });
    }
    Ok(out)
}

/// Texte d'un champ, sans blancs autour (vide s'il manque ou n'est pas un texte).
fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format_question() -> Value {
        json!({"question": "Pour quelle plateforme ?",
            "choices": ["TikTok (9:16)", "YouTube (16:9)"], "default": "TikTok (9:16)"})
    }

    #[test]
    fn a_question_with_choices_and_a_default_is_accepted() {
        let questions = validate(&json!({"questions": [format_question()]})).unwrap();
        assert_eq!(questions.len(), 1);
        assert_eq!(questions[0].default, "TikTok (9:16)");
        assert_eq!(questions[0].choices.len(), 2);
    }

    #[test]
    fn a_question_without_a_default_is_refused() {
        let mut q = format_question();
        q.as_object_mut().unwrap().remove("default");
        let error = validate(&json!({"questions": [q]})).unwrap_err();
        assert!(error.contains("default"), "{error}");
    }

    #[test]
    fn a_default_outside_the_choices_is_refused() {
        let mut q = format_question();
        q["default"] = json!("Instagram");
        assert!(validate(&json!({"questions": [q]})).is_err());
    }

    #[test]
    fn one_choice_or_five_choices_are_refused() {
        let mut one = format_question();
        one["choices"] = json!(["TikTok (9:16)"]);
        assert!(validate(&json!({"questions": [one]})).is_err());
        let mut five = format_question();
        five["choices"] = json!(["a", "b", "c", "d", "TikTok (9:16)"]);
        assert!(validate(&json!({"questions": [five]})).is_err());
    }

    #[test]
    fn three_questions_or_none_are_refused() {
        let q = format_question();
        assert!(validate(&json!({"questions": [q.clone(), q.clone(), q]})).is_err());
        assert!(validate(&json!({"questions": []})).is_err());
    }

    #[test]
    fn a_repeated_or_too_long_choice_is_refused() {
        let mut twice = format_question();
        twice["choices"] = json!(["TikTok (9:16)", "TikTok (9:16)"]);
        assert!(validate(&json!({"questions": [twice]})).is_err());
        let mut long = format_question();
        long["choices"] = json!(["TikTok (9:16)", "x".repeat(MAX_CHOICE_CHARS + 1)]);
        assert!(validate(&json!({"questions": [long]})).is_err());
    }

    #[test]
    fn blanks_around_the_texts_are_trimmed() {
        let questions = validate(&json!({"questions": [{"question": " Durée ? ",
            "choices": [" 30 s", "1 min "], "default": "30 s "}]}))
        .unwrap();
        assert_eq!(questions[0].question, "Durée ?");
        assert_eq!(questions[0].choices, vec!["30 s", "1 min"]);
        assert_eq!(questions[0].default, "30 s");
    }
}
