//! Admission and request capture for managed workers.

use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Map, Value, json};
use std::collections::HashSet;

pub(super) fn resolve(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let mut resolved = Map::new();
    for field in ["name", "task", "specialty", "context", "role", "dependsOn", "writes"] {
        let value = host(field, Value::Null)?;
        if !value.is_null() {
            let value = if field == "writes" {
                let mut seen = HashSet::new();
                json!(
                    value
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter(|scope| seen.insert(*scope))
                        .collect::<Vec<_>>()
                )
            } else {
                value
            };
            resolved.insert(field.into(), value);
        }
    }
    Ok(json!(resolved))
}

pub(super) fn available(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let name = input.get("name").and_then(Value::as_str).unwrap_or_default();
    let capacity = input.get("capacity") == Some(&Value::Bool(true));
    if capacity {
        host("requested", Value::Null)?;
    }
    if host("exists", Value::Null)? == true {
        if capacity {
            host("duplicate", Value::Null)?;
        }
        return Err(Fault::new("Error", format!("managed worker '{name}' already exists")));
    }
    if capacity {
        let busy = host("busy", Value::Null)?.as_u64().unwrap_or_default();
        let max = host("limit", Value::Null)?.as_u64().unwrap_or_default();
        if busy >= max {
            host("capacity", Value::Null)?;
            let fifo = if host("queued", Value::Null)? == true {
                "; queued batch items are ahead of this spawn in FIFO order"
            } else {
                ""
            };
            return Err(Fault::new(
                "Error",
                format!("managed agent team reached its {max}-worker limit{fifo}"),
            ));
        }
    }
    Ok(Value::Null)
}

pub(super) fn role(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let name = input.as_str().unwrap_or_default();
    let roles = host("roles", Value::Null)?;
    let roles = roles.as_array().map(Vec::as_slice).unwrap_or_default();
    if roles.is_empty() {
        return Err(Fault::new(
            "Error",
            "this managed team declares no roles, so spawn_agent takes no role",
        ));
    }
    if !roles.contains(input) {
        let names = roles.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
        return Err(Fault::new(
            "Error",
            format!("unknown worker role '{name}'; declared roles are {names}"),
        ));
    }
    Ok(input.clone())
}

pub(super) fn worker_instructions(input: &Value) -> Value {
    let collaboration = input.get("collaboration") == Some(&Value::Bool(true));
    let access = if input.get("access") == Some(&Value::Bool(false)) {
        WorkerAccess::Disabled
    } else if collaboration {
        WorkerAccess::Collaborative
    } else if input.get("legacy") == Some(&Value::Bool(true)) {
        WorkerAccess::Legacy
    } else if input.get("access").and_then(Value::as_str) == Some("full") {
        WorkerAccess::Full
    } else {
        WorkerAccess::Reporting
    };
    let writes = input
        .get("writes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    json!(render_worker_instructions(
        input.get("instructions").and_then(Value::as_str).unwrap_or_default(),
        writes,
        collaboration,
        access,
    ))
}

#[derive(Clone, Copy)]
pub(super) enum WorkerAccess {
    Disabled,
    Reporting,
    Full,
    Legacy,
    Collaborative,
}

pub(super) fn render_worker_instructions<'a>(
    instructions: &str,
    writes: impl Iterator<Item = &'a str>,
    collaboration: bool,
    access: WorkerAccess,
) -> String {
    let mut result = if collaboration {
        instructions.replacen(
            super::prompt::CLOSING,
            "Coordinate with peers through the board and bounded messages.",
            1,
        )
    } else {
        instructions.to_owned()
    };
    let scopes = writes.collect::<Vec<_>>().join(", ");
    let scope = if scopes.is_empty() { "none declared" } else { &scopes };
    result.push_str(" Assigned write scope: ");
    result.push_str(scope);
    result.push('.');
    result.push_str(match access {
        WorkerAccess::Disabled => "",
        WorkerAccess::Collaborative => {
            " Publish shared findings on the task board; send_input wakes peers with bounded turn credits."
        }
        WorkerAccess::Legacy => " send_message is context, not a substitute result; it cannot target yourself.",
        WorkerAccess::Full => {
            " send_input queues worker tasks or sends context to the lead. Return your final answer to finish."
        }
        WorkerAccess::Reporting => concat!(
            " send_input sends context to the lead (or to a peer only when instructed). ",
            "Return your final answer to finish."
        ),
    });
    result
}

pub(super) fn next_name(host: &mut Effect<'_>) -> Result<Value, Fault> {
    loop {
        let name = host("next", Value::Null)?;
        if host("taken", name.clone())? != true {
            return Ok(name);
        }
    }
}

pub(super) fn held(host: &mut Effect<'_>) -> Result<Value, Fault> {
    let count = host("count", Value::Null)?.as_u64().unwrap_or_default();
    if count == 0 || host("ready", Value::Null)? == true {
        return Ok(json!(false));
    }
    host("hold", Value::Null)?;
    for index in 0..count {
        let index = json!(index);
        if host("settled", index.clone())? == true && host("working", index.clone())? == true {
            host("releaseAtIdle", index)?;
        }
    }
    Ok(json!(true))
}

pub(super) fn team_access(input: &Value) -> Value {
    let access = input.get("access").cloned().unwrap_or_else(|| json!("reporting"));
    if input.get("restricted") == Some(&Value::Bool(true)) && access == "full" {
        json!("reporting")
    } else {
        access
    }
}
