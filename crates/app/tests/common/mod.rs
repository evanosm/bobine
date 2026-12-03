//! Morceaux communs aux bancs du dérush et des effets (`tests/derush`, `tests/effects`) : variables
//! d'environnement, transport plafonné en dollars, chargement des médias du banc en duel.
//! Le duel garde ses propres copies : rien ici ne le touche. Le module hôte (`crate::host`) et
//! `crate::scenario` viennent du duel, inclus par `#[path]` dans chaque banc.

use crate::host::BenchMedia;
use crate::scenario::{self, Bench};
use editor_ai::llm::{
    self, HttpRequest, HttpTransport, LlmConfig, LlmError, ProviderKind, Transport, Usage,
};
use serde_json::Value;
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Duration;

pub fn env_f64(name: &str, default: f64) -> f64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// Liste séparée par des virgules (`A,B`), vide si la variable manque.
pub fn env_list(name: &str) -> Vec<String> {
    std::env::var(name)
        .map(|v| {
            v.split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// Sortie d'une commande (date, commit), vide en cas d'échec.
pub fn shell(program: &str, args: &[&str]) -> String {
    std::process::Command::new(program)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// Coût en dollars au barème de `llm.rs`.
pub fn usd(model: &str, usage: Usage) -> f64 {
    llm::estimate_credits(ProviderKind::Anthropic, model, usage, 1_000_000)
        .map_or(0.0, |c| f64::from(c) * 10.0 / 1_000_000.0)
}

/// Transport plafonné : aucun appel ne part une fois le plafond atteint.
pub struct BudgetTransport {
    pub inner: HttpTransport,
    pub model: String,
    pub cap: f64,
    pub spent: Cell<f64>,
    pub calls: Cell<u32>,
}

impl BudgetTransport {
    pub fn new(model: &str, cap: f64) -> BudgetTransport {
        BudgetTransport {
            inner: HttpTransport::new(Duration::from_secs(300)),
            model: model.to_string(),
            cap,
            spent: Cell::new(0.0),
            calls: Cell::new(0),
        }
    }
}

impl Transport for BudgetTransport {
    fn send(&self, request: &HttpRequest) -> Result<Value, LlmError> {
        if self.spent.get() >= self.cap {
            return Err(LlmError::Network(format!(
                "plafond du banc atteint ({:.2} $)",
                self.cap
            )));
        }
        self.calls.set(self.calls.get() + 1);
        let body = self.inner.send(request)?;
        if let Ok(reply) = llm::parse_response(ProviderKind::Anthropic, &body) {
            self.spent
                .set(self.spent.get() + usd(&self.model, reply.usage));
        }
        Ok(body)
    }
}

/// Réglages du modèle de langage du banc (clé Anthropic de l'environnement).
pub fn anthropic(model: &str, key: String) -> LlmConfig {
    LlmConfig {
        provider: ProviderKind::Anthropic,
        model: model.to_string(),
        base_url: String::new(),
        api_key: Some(key),
        demand_id: None,
    }
}

/// Les médias de ces ids (déclarés dans `bench/duel/scenarios.json`), sondés et chargés.
pub fn load_media(bench: &Bench, ids: &[String]) -> Result<BTreeMap<String, BenchMedia>, String> {
    let mut out = BTreeMap::new();
    for id in ids {
        if out.contains_key(id) {
            continue;
        }
        let file = bench
            .media
            .get(id)
            .ok_or_else(|| format!("média {id} non déclaré dans bench/duel/scenarios.json"))?;
        let path = scenario::media_root().join(&file.path);
        let info = scenario::probe(&path)
            .map_err(|e| format!("{id} ({path:?}) : {e} ; lancer bench/duel/prepare.sh"))?;
        out.insert(id.clone(), BenchMedia::load(file, info)?);
    }
    Ok(out)
}

/// Chemin et infos de chaque média, pour `scenario::build_project`.
pub fn infos(
    media: &BTreeMap<String, BenchMedia>,
) -> BTreeMap<String, (PathBuf, editor_core::model::MediaInfo)> {
    media
        .iter()
        .map(|(id, m)| (id.clone(), (m.path.clone(), m.info.clone())))
        .collect()
}

/// Les mots du transcript d'un média (pour caler les extraits sur des phrases).
pub fn words_of(
    media: &BTreeMap<String, BenchMedia>,
    id: &str,
) -> Option<Vec<editor_ai::transcript::Word>> {
    media.get(id)?.transcript.as_ref().map(|t| t.words())
}
