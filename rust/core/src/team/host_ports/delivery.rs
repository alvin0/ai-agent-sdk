//! Admit all delivery options before asking the shared team text validator
//! to inspect an opaque id.
use super::{Fault, Value, decode, json};
use crate::team::option_rules::{count, timeout};
use serde::Deserialize;

/// In the order in which they are checked.
const COUNTS: [&str; 6] = [
    "maxMembers",
    "maxMessageBytes",
    "maxLinkedResultBytes",
    "maxMessages",
    "maxMailboxBytes",
    "maxMetadataBytes",
];
const TIMEOUTS: [&str; 5] = [
    "disposeTimeoutMs",
    "operationTimeoutMs",
    "observerTimeoutMs",
    "waitTimeoutMs",
    "minWaitTimeoutMs",
];

#[derive(Deserialize)]
struct Input<'a> {
    plain: bool,
    #[serde(borrow)]
    entries: Vec<(&'a str, &'a str, Value)>,
}

pub(super) fn options(input: &Value) -> Result<Value, Fault> {
    let Input { plain, entries } = decode(input)?;
    if !plain {
        return Ok(Value::Null);
    }
    let fields = [
        ("messageByteLimit", "maxMessageBytes"),
        ("observer", "onEvent"),
        ("agentObserver", "onAgentEvent"),
        ("observerTimeoutMs", "observerTimeoutMs"),
        ("disposeTimeoutMs", "disposeTimeoutMs"),
    ];
    let given = |name: &str| {
        let entry = entries
            .iter()
            .find(|(key, kind, _)| *key == name && !matches!(*kind, "undefined" | "null"));
        entry.map(|(_, _, value)| value)
    };
    for key in COUNTS {
        count(given(key), key)?;
    }
    for key in TIMEOUTS {
        timeout(given(key))?;
    }
    let mut delivery = Vec::new();
    let mut check_id = false;
    for (key, kind, value) in &entries {
        let (key, missing) = (*key, matches!(*kind, "undefined" | "null"));
        let valid = match key {
            "id" => {
                check_id = !missing;
                true
            }
            "onEvent" | "onAgentEvent" => missing || *kind == "function",
            "mailboxOverflow" => {
                delivery.push(key);
                missing || matches!(value.as_str(), Some("reject" | "evict-oldest"))
            }
            _ => {
                let known = COUNTS.contains(&key) || TIMEOUTS.contains(&key);
                if known && !missing && !fields.iter().any(|(_, source)| *source == key) {
                    delivery.push(key);
                }
                true
            }
        };
        if !valid {
            return Ok(Value::Null);
        }
    }
    Ok(json!({"text":check_id.then_some("id"),"label":"team id","limit":1024,
              "fields":fields,"delivery":delivery}))
}
