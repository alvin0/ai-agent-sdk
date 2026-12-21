use super::host::{field, items, text};
use ai_agent_sdk::core::{io::bridge::policy::Fault, leaf};
use serde_json::{Value, json};

pub(super) fn backoff(commands: &Value) -> Result<Value, Fault> {
    let mut state = json!({ "failures": 0, "resumeAt": 0 });
    let mut trace = Vec::new();
    for command in items(commands) {
        let action = command.get(0).map_or("", text);
        let apply = |action, state: &Value| {
            leaf::dispatch(
                "drainBackoff",
                &json!({ "action": action, "state": state }),
                &mut |_, _| Ok(command.get(1).cloned().unwrap_or_default()),
            )
        };
        if matches!(action, "fail" | "succeed") {
            state = apply(action, &state)?;
        }
        trace.push(json!({
            "failures": field(&state, "failures"),
            "paused": apply("paused", &state)?,
            "resumesAt": apply("resumesAt", &state)?,
        }));
    }
    Ok(json!(trace))
}

pub(super) fn idle(commands: &Value) -> Result<Value, Fault> {
    let mut state = json!({});
    let mut pending = Value::Null;
    let mut count = 0;
    let mut trace = Vec::new();
    for command in items(commands) {
        let action = command.get(0).map_or("", text);
        if action == "fire" {
            pending = Value::Null;
        }
        let reply = leaf::dispatch(
            "idleTimer",
            &json!({
                "action": action, "state": state, "timeout": 100, "pending": !pending.is_null(),
            }),
            &mut |_, _| Ok(command.get(1).cloned().unwrap_or_default()),
        )?;
        count += u32::from(field(&reply, "notify") == &Value::Bool(true));
        if field(&reply, "clear") == &Value::Bool(true) {
            pending = Value::Null;
        }
        if let Some(delay) = reply.get("delay").filter(|delay| !delay.is_null()) {
            pending = delay.clone();
        }
        state = field(&reply, "state").clone();
        trace.push(json!([count, pending]));
    }
    Ok(json!(trace))
}
