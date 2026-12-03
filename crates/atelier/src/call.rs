//! Un appel au modèle qui doit rendre UN objet JSON par un outil unique (sortie structurée) :
//! le brief, le plan éditorial, sa révision. Pas de conversation : chaque étage repart de ses
//! entrées écrites, jamais d'un historique qui grossit.

use editor_ai::llm::{self, LlmConfig, ToolDef, ToolResult, Transport, Turn, Usage};
use serde_json::Value;
use std::cell::Cell;

/// Essais au plus pour obtenir un objet valide (le refus d'un essai revient au modèle).
const ATTEMPTS: usize = 3;

/// Le modèle d'Atelier et ce qu'il a coûté pendant la demande.
pub struct Model<'a> {
    pub config: &'a LlmConfig,
    pub transport: &'a dyn Transport,
    pub usage: Cell<Usage>,
    pub calls: Cell<u32>,
}

impl<'a> Model<'a> {
    pub fn new(config: &'a LlmConfig, transport: &'a dyn Transport) -> Model<'a> {
        Model {
            config,
            transport,
            usage: Cell::new(Usage::default()),
            calls: Cell::new(0),
        }
    }

    /// Demande l'objet `tool` au modèle. `check` relit l'objet : son refus repart au modèle,
    /// qui corrige (au plus `ATTEMPTS` appels).
    pub fn submit(
        &self,
        system: &str,
        user: &str,
        tool: &ToolDef,
        check: &dyn Fn(&Value) -> Result<(), String>,
    ) -> Result<Value, String> {
        let mut turns = vec![Turn::User(format!(
            "{user}\n\nAnswer by calling `{}` once.",
            tool.name
        ))];
        let mut last_error = String::from("no answer");
        for _ in 0..ATTEMPTS {
            let request =
                llm::build_request(self.config, system, std::slice::from_ref(tool), &turns)
                    .map_err(|e| e.to_string())?;
            let body = self.transport.send(&request).map_err(|e| e.to_string())?;
            let reply =
                llm::parse_response(self.config.provider, &body).map_err(|e| e.to_string())?;
            let mut usage = self.usage.get();
            usage.add(reply.usage);
            self.usage.set(usage);
            self.calls.set(self.calls.get() + 1);
            let Some(call) = reply.calls.iter().find(|c| c.name == tool.name).cloned() else {
                last_error = format!("`{}` was not called", tool.name);
                turns.push(Turn::Assistant { raw: reply.raw });
                turns.push(Turn::User(format!("Call `{}` now.", tool.name)));
                continue;
            };
            match check(&call.input) {
                Ok(()) => return Ok(call.input),
                Err(e) => {
                    last_error = e.clone();
                    turns.push(Turn::Assistant { raw: reply.raw });
                    turns.push(Turn::ToolResults(vec![ToolResult {
                        id: call.id,
                        content: format!("Refused: {e}. Call `{}` again, fixed.", tool.name),
                        is_error: true,
                        images: Vec::new(),
                    }]));
                }
            }
        }
        Err(format!("`{}`: {last_error}", tool.name))
    }
}
