//! Normalize a host-owned session outcome once and preserve its retained result.
use crate::{io::bridge::policy::Fault, run_engine::wire};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, value::RawValue};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Status {
    Completed,
    Failed,
    Timeout,
    Cancelled,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Completed,
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Input {
    kind: Kind,
    text: Option<String>,
    message: Option<String>,
    status: Option<Status>,
    #[serde(default, deserialize_with = "structured")]
    structured: Option<Box<RawValue>>,
}

fn structured<'de, D: Deserializer<'de>>(input: D) -> Result<Option<Box<RawValue>>, D::Error> {
    Box::<RawValue>::deserialize(input).map(Some)
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum Terminal {
    Completed {
        text: String,
    },
    Failed {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
}

#[derive(Serialize)]
pub(super) struct HostOutcome {
    #[serde(flatten)]
    terminal: Terminal,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    structured: Option<Value>,
    #[serde(skip)]
    claimed: BTreeSet<u32>,
}

pub(super) enum HostReport {
    Missing,
    Claimed,
    Available(Value),
}

impl HostOutcome {
    pub(super) fn remote(succeeded: bool, text: Option<String>, message: Option<String>) -> Self {
        let terminal = if succeeded {
            Terminal::Completed {
                text: text.unwrap_or_default(),
            }
        } else {
            Terminal::Failed {
                text,
                message: message.unwrap_or_else(|| "Remote task failed".into()),
            }
        };
        Self {
            terminal,
            status: None,
            structured: None,
            claimed: BTreeSet::new(),
        }
    }

    pub(super) fn status(&self) -> Status {
        self.status.unwrap_or(match self.terminal {
            Terminal::Completed { .. } => Status::Completed,
            Terminal::Failed { .. } => Status::Failed,
        })
    }

    pub(super) fn checked(input: Input) -> Result<Self, wire::WireFault> {
        let Input {
            kind,
            text,
            message,
            status,
            structured,
        } = input;
        let terminal = match (kind, text, message) {
            (Kind::Completed, Some(text), None) => Terminal::Completed { text },
            (Kind::Failed, text, Some(message)) => Terminal::Failed { text, message },
            _ => return Err(wire::WireFault::Run(crate::run_engine::Fault::InvalidConfig)),
        };
        let structured = structured
            .as_ref()
            .map(|raw| serde_json::from_str(raw.get()).map_err(wire::WireFault::Input))
            .transpose()?;
        Ok(Self {
            terminal,
            status,
            structured,
            claimed: BTreeSet::new(),
        })
    }

    pub(super) fn error(&self) -> Option<&str> {
        match &self.terminal {
            Terminal::Completed { .. } => None,
            Terminal::Failed { message, .. } => Some(message),
        }
    }

    pub(super) fn page(&self, input: &Value, member: Value) -> Result<Value, Fault> {
        let terminal = serde_json::to_value(&self.terminal).map_err(|error| Fault::new("Error", error.to_string()))?;
        let mut terminal = terminal
            .as_object()
            .cloned()
            .ok_or_else(|| Fault::new("Error", "Missing host outcome"))?;
        if let Some(status) = self.status {
            terminal.insert("status".into(), serde_json::json!(status));
        }
        crate::team::result_page::render_value(input, &Value::Object(terminal), member, self.structured.as_ref())
    }

    pub(super) fn take_report(&mut self, sender: u32, member: &str, budget: f64) -> serde_json::Result<Option<Value>> {
        if self.claimed.contains(&sender) {
            return Ok(None);
        }
        let (text, error) = match &self.terminal {
            Terminal::Completed { text } => (text.as_str(), None),
            Terminal::Failed { message, text } => (text.as_deref().unwrap_or_default(), Some(message.as_str())),
        };
        let row = crate::team::settlement_queue::model_report(
            member,
            self.status(),
            (text, error, self.structured.as_ref()),
            budget,
        )?;
        self.claimed.insert(sender);
        Ok(Some(row))
    }
}

#[cfg(test)]
mod tests {
    use super::{HostOutcome, Input, wire};
    use serde_json::json;

    #[test]
    fn explicit_timeout_and_cancellation_survive_result_projection() -> Result<(), Box<dyn std::error::Error>> {
        for status in ["timeout", "cancelled"] {
            let input = wire::decode::<Input>(
                &json!({
                    "kind": "failed", "message": "stopped", "status": status, "text": "partial"
                })
                .to_string(),
            )?;
            let rendered = HostOutcome::checked(input)?.take_report(1, "worker", 1024.0)?;
            assert_eq!(
                rendered,
                Some(json!({
                    "target": "worker", "status": status, "error": "stopped", "partial_result": "partial"
                }))
            );
        }
        Ok(())
    }

    #[test]
    fn pages_are_repeatable_and_do_not_claim_a_settlement() -> Result<(), Box<dyn std::error::Error>> {
        let input = wire::decode::<Input>(
            r#"{"kind":"failed","message":"request failed","text":"partial","structured":null}"#,
        )?;
        let mut outcome = HostOutcome::checked(input)?;
        let query = json!({"field":"text","target":"worker"});
        let member = json!({"name":"worker","status":"failed"});
        assert_eq!(
            outcome.page(&query, member.clone()).map_err(|error| error.message)?,
            outcome.page(&query, member).map_err(|error| error.message)?
        );
        assert!(outcome.take_report(1, "worker", 1024.0)?.is_some());
        assert!(outcome.take_report(2, "worker", 1024.0)?.is_some());
        assert!(outcome.take_report(1, "worker", 1024.0)?.is_none());
        assert_eq!(
            serde_json::to_value(outcome)?.get("structured"),
            Some(&serde_json::Value::Null)
        );
        Ok(())
    }
}
