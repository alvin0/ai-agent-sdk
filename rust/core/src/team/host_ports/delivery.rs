//! Admit all delivery options before asking the shared team text validator
//! to inspect an opaque id. Unknown fields remain unsupported even if absent.
use super::{Fault, Value, decode, json};
use serde::Deserialize;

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
    let mut delivery = Vec::new();
    let mut check_id = false;
    for (key, kind, value) in entries {
        let missing = kind == "undefined";
        let valid = match key {
            "id" => {
                check_id = !missing && kind != "null";
                true
            }
            "onEvent" | "onAgentEvent" => missing || kind == "function",
            "mailboxOverflow" => missing || matches!(value.as_str(), Some("reject" | "evict-oldest")),
            "waitTimeoutMs" | "minWaitTimeoutMs" | "operationTimeoutMs" | "disposeTimeoutMs" | "observerTimeoutMs" => {
                missing || value.as_u64().is_some_and(|n| (1..=2_147_483_647).contains(&n))
            }
            "maxMessages"
            | "maxMembers"
            | "maxMetadataBytes"
            | "maxLinkedResultBytes"
            | "maxMailboxBytes"
            | "maxMessageBytes" => missing || value.as_u64().is_some_and(|n| (1..=4_294_967_295).contains(&n)),
            _ => false,
        };
        if key != "id" && !fields.iter().any(|(_, source)| *source == key) {
            delivery.push(key);
        }
        if !valid {
            return Ok(Value::Null);
        }
    }
    Ok(json!({"text":check_id.then_some("id"),"label":"team id","limit":1024,
              "fields":fields,"delivery":delivery}))
}
