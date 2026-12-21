use super::{Fields, Options, invalid, positive, put};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};
use std::collections::HashMap;

const ROOT: &[&str] = &[
    "id",
    "members",
    "maxMessages",
    "maxMessageBytes",
    "operationTimeoutMs",
    "observerTimeoutMs",
    "onEvent",
    "onAgentEvent",
];
const MEMBER: &[&str] = &[
    "name",
    "agent",
    "description",
    "instructions",
    "role",
    "tools",
    "session",
];
const UNSUPPORTED: &str = "Runtime team options contain unsupported fields";

pub(in crate::composition) fn capture(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let mut port = Options { host };
    port.keys(1, ROOT, UNSUPPORTED)?;
    let id = bounded(&mut port, 1, "id", (1024, true))?;
    let members = port.read(1, "members", true)?;
    let list = port.host("array", json!([members, 8]))?;
    let list = list
        .as_array()
        .filter(|list| !list.is_empty())
        .ok_or_else(|| invalid("Runtime team requires at least one member"))?;
    let mut state = Members::default();
    let mut captured = Vec::new();
    for (index, slot) in list.iter().filter_map(Value::as_u64).enumerate() {
        captured.push(state.capture(&mut port, slot, index)?);
    }
    let members = port.slot("arrayResult", json!(captured))?;
    let mut result = Fields::new();
    put(&mut result, "id", id);
    put(&mut result, "members", members);
    callbacks(&mut port, &mut result)?;
    for key in [
        "maxMessages",
        "maxMessageBytes",
        "operationTimeoutMs",
        "observerTimeoutMs",
    ] {
        let slot = port.read(1, key, false)?;
        if slot != 0 && !positive(&port.value(slot)?, 9_007_199_254_740_991.0) {
            return Err(invalid(format!("Runtime team {key} is invalid")));
        }
        put(&mut result, key, slot);
    }
    port.record(result)
}

fn callbacks(port: &mut Options<'_, '_>, output: &mut Fields) -> Result<(), Value> {
    for (key, message) in [
        ("onEvent", "Runtime team observer is invalid"),
        ("onAgentEvent", "Runtime team agent observer is invalid"),
    ] {
        let slot = port.read(1, key, false)?;
        if slot != 0 {
            if port.kind(slot)? != "function" {
                return Err(invalid(message));
            }
            put(output, key, port.capture(key, slot, 1)?);
        }
    }
    Ok(())
}

#[derive(Default)]
struct Members {
    names: HashMap<String, usize>,
    lead: bool,
}

impl Members {
    fn capture(&mut self, port: &mut Options<'_, '_>, source: u64, index: usize) -> PolicyResult {
        port.keys(source, MEMBER, UNSUPPORTED)?;
        let slot = port.read(source, "name", true)?;
        let name = port.capture("memberName", slot, source)?;
        let raw = port.value(name)?;
        let name_text = raw.as_str().unwrap_or_default();
        if let Some(first) = self.names.insert(name_text.to_owned(), index) {
            return Err(json!({"code": "TEAM_MEMBER_CONFLICT", "first": first, "index": index}));
        }
        let role_slot = port.read(source, "role", false)?;
        let role_slot = self.role(port, role_slot, index)?;
        let description = bounded(port, source, "description", (8_192, false))?;
        let instructions = bounded(port, source, "instructions", (8_192, false))?;
        let tools = port.read(source, "tools", false)?;
        if tools != 0
            && port.kind(tools)? != "boolean"
            && !matches!(port.value(tools)?.as_str(), Some("full" | "reporting"))
        {
            return Err(invalid("Runtime team tools flag is invalid"));
        }
        let agent = port.read(source, "agent", true)?;
        let session = port.read(source, "session", false)?;
        let session = port.capture("session", session, source)?;
        let mut result = Fields::new();
        for (key, slot) in [
            ("name", name),
            ("agent", agent),
            ("role", role_slot),
            ("session", session),
            ("description", description),
            ("instructions", instructions),
            ("tools", tools),
        ] {
            put(&mut result, key, slot);
        }
        port.record(result)
    }

    fn role(&mut self, port: &mut Options<'_, '_>, slot: u64, index: usize) -> Result<u64, Value> {
        let raw = port.value(slot)?;
        let role = if raw.is_null() {
            if index == 0 { "lead" } else { "peer" }
        } else {
            raw.as_str()
                .filter(|role| matches!(*role, "lead" | "peer"))
                .ok_or_else(|| invalid("Runtime team member role is invalid"))?
        };
        if role == "lead" && std::mem::replace(&mut self.lead, true) {
            return Err(invalid("Runtime team has more than one lead"));
        }
        if raw.is_null() {
            port.slot("literal", json!(role))
        } else {
            Ok(slot)
        }
    }
}

fn bounded(port: &mut Options<'_, '_>, source: u64, key: &str, text: (usize, bool)) -> Result<u64, Value> {
    let (limit, required) = text;
    let slot = port.read(source, key, required)?;
    if (slot != 0 || required) && crate::composition::bounded_text(&port.value(slot)?, limit).is_none() {
        return Err(invalid("Invalid bounded composition text"));
    }
    Ok(slot)
}
