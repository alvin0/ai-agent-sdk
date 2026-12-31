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
    kind: Option<Kind>,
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
enum Tagged {
    Completed {
        text: Value,
    },
    Failed {
        message: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<Value>,
    },
}

#[derive(Serialize)]
#[serde(untagged)]
enum Terminal {
    Tagged(Tagged),
    Untagged { text: Value },
}

#[derive(Serialize)]
pub(super) struct HostOutcome {
    #[serde(flatten)]
    terminal: Terminal,
    #[serde(skip_serializing_if = "Option::is_none")]
    status: Option<Status>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) structured: Option<Value>,
    #[serde(skip)]
    claimed: BTreeSet<u32>,
}

pub(super) enum HostReport {
    Missing,
    Claimed,
    Available(Value),
}

impl HostOutcome {
    pub(super) fn remote(succeeded: bool, text: Option<Value>, message: Option<String>) -> Self {
        let terminal = if succeeded {
            Tagged::Completed {
                text: text.unwrap_or_else(|| Value::String(String::new())),
            }
        } else {
            Tagged::Failed {
                text,
                message: message.unwrap_or_else(|| crate::team::linked::TASK_FAILED.into()),
            }
        };
        Self {
            terminal: Terminal::Tagged(terminal),
            status: None,
            structured: None,
            claimed: BTreeSet::new(),
        }
    }

    pub(super) fn linked(&self) -> Option<super::team_sessions::resident::LinkedAgentOutcome> {
        use super::team_sessions::resident::LinkedAgentOutcome;
        match &self.terminal {
            Terminal::Tagged(Tagged::Completed { text }) => Some(LinkedAgentOutcome::Completed {
                text: text.as_str()?.into(),
            }),
            Terminal::Tagged(Tagged::Failed { text, message }) => Some(LinkedAgentOutcome::Failed {
                text: text.as_ref().and_then(Value::as_str).map(str::to_owned),
                message: message.clone(),
            }),
            Terminal::Untagged { .. } => None,
        }
    }

    pub(super) fn status(&self) -> Status {
        self.status.unwrap_or(match self.terminal {
            Terminal::Untagged { .. } | Terminal::Tagged(Tagged::Completed { .. }) => Status::Completed,
            Terminal::Tagged(Tagged::Failed { .. }) => Status::Failed,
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
            (None, Some(text), None) => Terminal::Untagged { text: text.into() },
            (Some(Kind::Completed), Some(text), None) => Terminal::Tagged(Tagged::Completed { text: text.into() }),
            (Some(Kind::Failed), text, Some(message)) => Terminal::Tagged(Tagged::Failed {
                text: text.map(Value::String),
                message,
            }),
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
            Terminal::Untagged { .. } | Terminal::Tagged(Tagged::Completed { .. }) => None,
            Terminal::Tagged(Tagged::Failed { message, .. }) => Some(message),
        }
    }

    pub(super) fn page(&self, input: &Value, member: Value) -> Result<Value, Fault> {
        let terminal = serde_json::to_value(&self.terminal).map_err(|error| Fault::new("Error", error.to_string()))?;
        let mut terminal = terminal
            .as_object()
            .cloned()
            .ok_or_else(|| Fault::new("Error", "Missing host outcome"))?;
        if terminal
            .get("text")
            .is_some_and(|value| !value.is_string() && !value.is_null())
        {
            return Err(Fault::new("TypeError", "Remote result text must be a string"));
        }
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
            Terminal::Untagged { text } | Terminal::Tagged(Tagged::Completed { text }) => (Some(text), None),
            Terminal::Tagged(Tagged::Failed { message, text }) => (text.as_ref(), Some(message.as_str())),
        };
        let mut row = crate::team::settlement_queue::wait_row(
            member,
            self.status(),
            (
                text.and_then(Value::as_str).unwrap_or_default(),
                error,
                self.structured.as_ref(),
            ),
            budget,
        )?;
        if let Some(value) = text.filter(|v| !v.is_string())
            && let Some(slot) = row.get_mut("text")
        {
            *slot = value.clone();
        }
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
                    "worker": "worker", "status": status, "text": "partial", "error": "stopped"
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
