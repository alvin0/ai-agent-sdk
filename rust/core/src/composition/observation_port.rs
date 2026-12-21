use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::json;

pub fn process_event(count: usize, effect: &mut PolicyEffect<'_>) -> PolicyResult {
    effect("sanitize", json!(count == 0))?;
    for index in 0..count {
        if effect("transform", json!(index))? != true {
            return Ok(json!(false));
        }
    }
    Ok(json!(true))
}

pub enum Checkpoint {
    Accepted,
    Closed,
    Rejected(&'static str),
    Deliver,
}

impl Checkpoint {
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

pub struct Receipt {
    pub status: &'static str,
    pub durable: bool,
    pub reason: Option<&'static str>,
}

pub struct Admission<'a> {
    pub status: &'a str,
    pub reason: &'a str,
    pub has_entry: bool,
}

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

pub fn delivered(required_complete: bool, boundary: bool, sealed: bool) -> Checkpoint {
    if required_complete && boundary {
        Checkpoint::Accepted
    } else if sealed {
        Checkpoint::Closed
    } else {
        Checkpoint::Rejected("exporter-unavailable")
    }
}
