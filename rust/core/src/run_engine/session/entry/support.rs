//! Check the options of a session before one of its runs uses them.
use super::{Input, Node};
use crate::{
    accounting::{delivery, ledger},
    io::bridge::policy::Fault,
    tool::grant::snapshot::turn::{positive, valid_guards},
};
use serde::Deserialize;
use serde_json::Value;

/// What an earlier check of the same options found. The host keeps it with
/// the options and does not read it.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(super) enum Support {
    Known(bool),
    Refused { name: String, message: String },
}

impl Default for Support {
    fn default() -> Self {
        Self::Known(false)
    }
}

impl Support {
    pub(super) fn check(&self) -> Result<bool, Fault> {
        match self {
            Self::Known(supported) => Ok(*supported),
            Self::Refused { name, message } => Err(Fault::new(
                if name == "RangeError" {
                    "RangeError"
                } else {
                    "TypeError"
                },
                message.as_str(),
            )),
        }
    }
}

/// Options that no run can use are not supported. A value that breaks a
/// public rule is the error that its run ends with.
pub(super) fn supports(input: &Input, root: &Node) -> Result<bool, Fault> {
    let field = |key| input.resolve(root.get(key));
    if let Some(caps) = field("ledgerLimits") {
        ledger::limits(&mut |name, _| Ok(caps.get(name).cloned().unwrap_or_default()))?;
    }
    if let Some(policy) = field("usagePolicy") {
        let estimator = input.resolve(policy.get("estimator"));
        delivery::usage_policy(&mut |name, _| {
            Ok(match name {
                "estimatorPresent" => estimator
                    .and_then(|e| e.get("estimate"))
                    .is_some_and(Value::is_object)
                    .into(),
                "estimatorId" => estimator.and_then(|e| e.get("id")).cloned().unwrap_or_default(),
                _ => policy.get(name).cloned().unwrap_or_default(),
            })
        })?;
    }
    if let Some(buffer) = field("eventBufferLimits") {
        for name in ["maxEvents", "maxBytes"] {
            if !buffer.get(name).is_none_or(positive) {
                let message = format!("{name} must be a positive safe integer");
                return Err(Fault::new("RangeError", message));
            }
        }
    }
    let text = |trace: &Node, key| trace.get(key).is_none_or(Value::is_string);
    Ok(
        field("trace").is_none_or(|trace| text(trace, "traceId") && text(trace, "parentSpanId"))
            && field("runtimeLimits").is_none_or(valid_guards),
    )
}
