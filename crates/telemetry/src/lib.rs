//! Mesure d'usage de l'app (V8, knowledge/13 §9), envoyée à PostHog (région UE) si l'utilisateur
//! l'a acceptée. Fonctions pures : la liste fermée des événements, le nettoyage des propriétés,
//! la file d'attente bornée et le lot au format de l'API `/batch/` de PostHog. L'app s'occupe du
//! consentement, du stockage et de l'envoi.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use specta::Type;

/// Événements autorisés. Une liste fermée : impossible d'envoyer un nom libre depuis l'UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum EventName {
    AppStarted,
    OnboardingStep,
    ProjectCreated,
    MediaImported,
    ExportDone,
    AiRequest,
    AiEditDone,
    ProposalApplied,
    ProposalUndone,
    QuotaReached,
    PaywallShown,
    CheckoutStarted,
    SignedIn,
    SignedOut,
    AppCrashed,
}

impl EventName {
    pub fn as_str(self) -> &'static str {
        match self {
            EventName::AppStarted => "app_started",
            EventName::OnboardingStep => "onboarding_step",
            EventName::ProjectCreated => "project_created",
            EventName::MediaImported => "media_imported",
            EventName::ExportDone => "export_done",
            EventName::AiRequest => "ai_request",
            EventName::AiEditDone => "ai_edit_done",
            EventName::ProposalApplied => "proposal_applied",
            EventName::ProposalUndone => "proposal_undone",
            EventName::QuotaReached => "quota_reached",
            EventName::PaywallShown => "paywall_shown",
            EventName::CheckoutStarted => "checkout_started",
            EventName::SignedIn => "signed_in",
            EventName::SignedOut => "signed_out",
            EventName::AppCrashed => "app_crashed",
        }
    }
}

/// Valeur d'une propriété venue de l'UI (un `Value` JSON complet n'a pas de type TS généré).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Type)]
#[serde(untagged)]
pub enum EventProp {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// Propriétés de l'UI vers JSON ; un nombre non fini (NaN, infini) est ignoré.
pub fn to_properties(props: std::collections::HashMap<String, EventProp>) -> Map<String, Value> {
    let mut map = Map::new();
    for (key, value) in props {
        let json = match value {
            EventProp::Bool(b) => json!(b),
            EventProp::Number(n) if n.is_finite() => json!(n),
            EventProp::Number(_) => continue,
            EventProp::Text(s) => json!(s),
        };
        map.insert(key, json);
    }
    map
}

/// Un événement en attente d'envoi.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub name: EventName,
    pub properties: Map<String, Value>,
    /// Horodatage RFC 3339 (UTC), pris au moment de l'événement : le lot part plus tard.
    pub timestamp: String,
}

/// Au-delà, les plus anciens événements sont abandonnés (hors ligne longtemps).
pub const MAX_QUEUE: usize = 1000;
/// Taille d'un lot envoyé.
pub const BATCH_SIZE: usize = 50;
const MAX_PROPERTIES: usize = 12;
const MAX_STRING: usize = 40;

/// Garde seulement des valeurs courtes et sans risque : nombres, booléens, chaînes courtes qui ne
/// ressemblent pas à un chemin. Jamais de texte de l'utilisateur, de nom de fichier ni de média.
pub fn sanitize(properties: Map<String, Value>) -> Map<String, Value> {
    let mut clean = Map::new();
    for (key, value) in properties {
        if clean.len() >= MAX_PROPERTIES || !is_safe_key(&key) {
            continue;
        }
        let keep = match &value {
            Value::Bool(_) | Value::Number(_) => true,
            Value::String(s) => {
                s.chars().count() <= MAX_STRING && !s.contains(['/', '\\', '@']) && !s.contains(':')
            }
            _ => false,
        };
        if keep {
            clean.insert(key, value);
        }
    }
    clean
}

fn is_safe_key(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 32
        && key
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        // Les clés qui désignent du contenu de l'utilisateur sont refusées même si la valeur est courte.
        && !["path", "file", "name", "text", "prompt", "email", "title"]
            .iter()
            .any(|bad| key.contains(bad))
}

/// File bornée des événements en attente.
#[derive(Debug, Default)]
pub struct Queue {
    events: VecDeque<Event>,
}

impl Queue {
    pub fn push(&mut self, event: Event) {
        if self.events.len() >= MAX_QUEUE {
            self.events.pop_front();
        }
        self.events.push_back(event);
    }

    pub fn len(&self) -> usize {
        self.events.len()
    }

    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Retire au plus `BATCH_SIZE` événements à envoyer.
    pub fn take_batch(&mut self) -> Vec<Event> {
        let n = self.events.len().min(BATCH_SIZE);
        self.events.drain(..n).collect()
    }

    /// Remet un lot en tête après un échec d'envoi (dans l'ordre d'origine).
    pub fn put_back(&mut self, batch: Vec<Event>) {
        for event in batch.into_iter().rev() {
            if self.events.len() >= MAX_QUEUE {
                break;
            }
            self.events.push_front(event);
        }
    }

    /// Consentement retiré : tout ce qui attend est effacé.
    pub fn clear(&mut self) {
        self.events.clear();
    }
}

/// Corps de `POST {hôte}/batch/` de PostHog. `common` est ajouté à chaque événement (version, OS, offre).
pub fn batch_body(
    api_key: &str,
    distinct_id: &str,
    common: &Map<String, Value>,
    events: &[Event],
) -> Value {
    let batch: Vec<Value> = events
        .iter()
        .map(|event| {
            let mut properties = common.clone();
            properties.extend(event.properties.clone());
            properties.insert("distinct_id".into(), json!(distinct_id));
            // Pas de profil de personne pour un simple appareil : moins de données, moins de coût.
            properties.insert("$process_person_profile".into(), json!(false));
            json!({ "event": event.name.as_str(), "properties": properties, "timestamp": event.timestamp })
        })
        .collect();
    json!({ "api_key": api_key, "batch": batch })
}

/// Relie l'appareil au compte à la connexion : l'historique anonyme rejoint le compte.
pub fn identify_body(api_key: &str, install_id: &str, account_id: &str, timestamp: &str) -> Value {
    json!({
        "api_key": api_key,
        "batch": [{
            "event": "$identify",
            "properties": { "distinct_id": account_id, "$anon_distinct_id": install_id },
            "timestamp": timestamp,
        }]
    })
}

/// Secondes Unix vers RFC 3339 UTC (sans dépendance de date).
pub fn rfc3339(unix_seconds: i64) -> String {
    let days = unix_seconds.div_euclid(86_400);
    let secs = unix_seconds.rem_euclid(86_400);
    // Algorithme « days from civil » de Howard Hinnant, à l'envers.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs % 3600 / 60,
        secs % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn props(value: Value) -> Map<String, Value> {
        value.as_object().cloned().unwrap()
    }

    fn event(name: EventName) -> Event {
        Event {
            name,
            properties: Map::new(),
            timestamp: "2026-11-19T10:00:00Z".into(),
        }
    }

    #[test]
    fn numbers_booleans_and_short_labels_are_kept() {
        let clean = sanitize(props(
            json!({ "preset": "youtube_1080p", "seconds": 12, "hardware": true }),
        ));
        assert_eq!(clean.len(), 3);
    }

    #[test]
    fn paths_user_text_and_nested_values_never_leave_the_machine() {
        let clean = sanitize(props(json!({
            "source": "/Users/me/rushes/mariage.mov",
            "windows": "C:\\Videos\\a.mp4",
            "file_name": "a",
            "prompt": "coupe les silences",
            "contact": "a@b.fr",
            "list": [1, 2],
            "nested": { "a": 1 },
            "long": "x".repeat(41),
            "Bad-Key": 1,
        })));
        assert!(clean.is_empty(), "{clean:?}");
    }

    #[test]
    fn the_queue_drops_the_oldest_events_beyond_its_limit() {
        let mut queue = Queue::default();
        for _ in 0..MAX_QUEUE + 5 {
            queue.push(event(EventName::AppStarted));
        }
        assert_eq!(queue.len(), MAX_QUEUE);
    }

    #[test]
    fn a_failed_batch_goes_back_in_front_in_order() {
        let mut queue = Queue::default();
        queue.push(event(EventName::AppStarted));
        queue.push(event(EventName::ExportDone));
        let batch = queue.take_batch();
        assert!(queue.is_empty());
        queue.put_back(batch);
        let again = queue.take_batch();
        assert_eq!(again[0].name, EventName::AppStarted);
        assert_eq!(again[1].name, EventName::ExportDone);
    }

    #[test]
    fn the_batch_follows_the_posthog_format_with_common_properties() {
        let common = props(json!({ "app_version": "0.1.0", "os": "macos" }));
        let mut e = event(EventName::ExportDone);
        e.properties.insert("seconds".into(), json!(42));
        let body = batch_body("phc_key", "install-1", &common, &[e]);
        assert_eq!(body["api_key"], "phc_key");
        let first = &body["batch"][0];
        assert_eq!(first["event"], "export_done");
        assert_eq!(first["timestamp"], "2026-11-19T10:00:00Z");
        assert_eq!(first["properties"]["distinct_id"], "install-1");
        assert_eq!(first["properties"]["os"], "macos");
        assert_eq!(first["properties"]["seconds"], 42);
    }

    #[test]
    fn signing_in_links_the_device_to_the_account() {
        let body = identify_body("phc_key", "install-1", "acc_1", "t");
        assert_eq!(body["batch"][0]["event"], "$identify");
        assert_eq!(
            body["batch"][0]["properties"]["$anon_distinct_id"],
            "install-1"
        );
        assert_eq!(body["batch"][0]["properties"]["distinct_id"], "acc_1");
    }

    #[test]
    fn unix_time_is_written_in_rfc3339() {
        assert_eq!(rfc3339(0), "1970-01-01T00:00:00Z");
        assert_eq!(rfc3339(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(rfc3339(1_795_111_667), "2026-11-19T18:07:47Z");
    }

    #[test]
    fn event_names_are_snake_case_like_the_dashboard_expects() {
        assert_eq!(
            serde_json::to_string(&EventName::AiEditDone).unwrap(),
            "\"ai_edit_done\""
        );
        assert_eq!(EventName::AiEditDone.as_str(), "ai_edit_done");
    }
}
