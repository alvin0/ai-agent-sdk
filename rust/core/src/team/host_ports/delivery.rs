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

/// The options that the host reads from the caller. It ignores all others.
pub(super) fn names() -> Vec<&'static str> {
    [
        [
            "id",
            "parentTeamId",
            "depth",
            "onEvent",
            "onAgentEvent",
            "mailboxOverflow",
        ]
        .as_slice(),
        &COUNTS,
        &TIMEOUTS,
    ]
    .concat()
}

#[derive(Deserialize)]
struct Input<'a> {
    object: bool,
    #[serde(borrow)]
    entries: Vec<(&'a str, &'a str, Value)>,
}

const FIELD_MAP: [(&str, &str); 5] = [
    ("messageByteLimit", "maxMessageBytes"),
    ("observer", "onEvent"),
    ("agentObserver", "onAgentEvent"),
    ("observerTimeoutMs", "observerTimeoutMs"),
    ("disposeTimeoutMs", "disposeTimeoutMs"),
];

pub(super) fn options(input: &Value) -> Result<Value, Fault> {
    let Input { object, entries } = decode(input)?;
    if !object {
        return Ok(Value::Null);
    }
    let fields = FIELD_MAP;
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
                if !missing {
                    delivery.push(key);
                }
                if !missing && !matches!(value.as_str(), Some("reject" | "evict-oldest")) {
                    return Err(Fault::new(
                        "TypeError",
                        "mailboxOverflow must be reject or evict-oldest",
                    ));
                }
                true
            }
            _ => {
                let known = COUNTS.contains(&key) || TIMEOUTS.contains(&key) || matches!(key, "depth" | "parentTeamId");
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
    Ok(
        json!({"text":check_id.then_some("id"),"label":crate::team::defaults::ID_LABEL,
              "limit":crate::team::defaults::ID_LIMIT,
              "fields":fields,"delivery":delivery}),
    )
}
