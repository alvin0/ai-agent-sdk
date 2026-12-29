use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::json;

/// Sanitize each input and require every processor to preserve its envelope.
pub fn process_event(count: usize, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    effect("sanitize", json!(count == 0))?;
    for index in 0..count {
        if effect("transform", json!(index))? != true {
            return Ok(json!(false));
        }
    }
    Ok(json!(true))
}

/// Next action for an admitted event or terminal record.
pub enum Checkpoint {
    /// Receipt is available immediately.
    Accepted,
    /// The port has stopped accepting work.
    Closed,
    /// The operation failed before delivery.
    Rejected(&'static str),
    /// Await confirmation at the required boundary.
    Deliver,
}

impl Checkpoint {
    /// Return an immediate receipt or wait for delivery.
    #[must_use]
    pub fn receipt(self, terminal: bool, durable_boundary: bool) -> Option<Receipt> {
        let (status, reason) = match self {
            Self::Accepted => ("accepted", None),
            Self::Closed => (if terminal { "closed" } else { "rejected" }, Some("closed")),
            Self::Rejected(reason) => ("rejected", Some(reason)),
            Self::Deliver => return None,
        };
        Some(Receipt {
            status,
            durable: status == "accepted" && durable_boundary,
            reason,
        })
    }
}

/// Result of a capture or checkpoint.
pub struct Receipt {
    /// Stable status of the operation.
    pub status: &'static str,
    /// Whether the requested delivery boundary was reached.
    pub durable: bool,
    /// Stable reason for a rejection or a closed port.
    pub reason: Option<&'static str>,
}

/// Queue admission facts needed to plan a checkpoint.
pub struct Admission<'a> {
    /// Stable status of the operation.
    pub status: &'a str,
    /// Stable reason for a rejection or a closed port.
    pub reason: &'a str,
    /// Whether the queue retained a row to deliver.
    pub has_entry: bool,
}

/// Decide how to proceed after queue admission.
pub fn checkpoint(terminal: bool, operational: bool, admission: Admission<'_>) -> Checkpoint {
    match admission.status {
        "closed" => Checkpoint::Closed,
        "accepted" | "existing" if terminal || operational => {
            if operational {
                Checkpoint::Accepted
            } else {
                Checkpoint::Deliver
            }
        }
        "accepted" | "existing" if admission.has_entry => Checkpoint::Deliver,
        "accepted" | "existing" => Checkpoint::Rejected("exporter-unavailable"),
        _ if !terminal && admission.reason == "processor-failed" => Checkpoint::Rejected("processor-failed"),
        _ => Checkpoint::Rejected("capacity"),
    }
}

/// Classify completion of a requested delivery.
pub fn delivered(required_complete: bool, boundary: bool, sealed: bool) -> Checkpoint {
    if required_complete && boundary {
        Checkpoint::Accepted
    } else if sealed {
        Checkpoint::Closed
    } else {
        Checkpoint::Rejected("exporter-unavailable")
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct CheckpointFacts {
    terminal: bool,
    operational: bool,
    status: String,
    reason: Option<String>,
    has_entry: bool,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeliveryFacts {
    terminal: bool,
    required_complete: bool,
    reached: String,
    sealed: bool,
}

/// Select scheduling and any immediate reply from the queue facts.
pub(super) fn plan(input: &serde_json::Value) -> PolicyResult {
    let facts: CheckpointFacts = serde_json::from_value(input.clone()).map_err(|_| invalid())?;
    let action = checkpoint(
        facts.terminal,
        facts.operational,
        Admission {
            status: &facts.status,
            reason: facts.reason.as_deref().unwrap_or_default(),
            has_entry: facts.has_entry,
        },
    );
    let drain = match action {
        Checkpoint::Closed if facts.terminal => "none",
        Checkpoint::Rejected("exporter-unavailable") => "none",
        Checkpoint::Deliver | Checkpoint::Accepted if facts.terminal => "force",
        _ => "request",
    };
    Ok(json!({"drain":drain, "receipt":result(action, facts.terminal, "none")}))
}

/// Build the final checkpoint receipt from a delivery report.
pub(super) fn complete(input: &serde_json::Value) -> PolicyResult {
    let facts: DeliveryFacts = serde_json::from_value(input.clone()).map_err(|_| invalid())?;
    let action = delivered(facts.required_complete, facts.reached != "none", facts.sealed);
    result(action, facts.terminal, &facts.reached).ok_or_else(invalid)
}

fn result(action: Checkpoint, terminal: bool, boundary: &str) -> Option<serde_json::Value> {
    let receipt = action.receipt(terminal, boundary != "none")?;
    let reached = if receipt.durable { boundary } else { "none" };
    let mut value = json!({"status":receipt.status, "durable":receipt.durable, "boundary":reached});
    if let Some(reason) = receipt.reason {
        value.as_object_mut()?.insert("reason".into(), json!(reason));
    }
    Some(value)
}

fn invalid() -> serde_json::Value {
    crate::io::bridge::policy_fault("TypeError", "Invalid observation checkpoint")
}
