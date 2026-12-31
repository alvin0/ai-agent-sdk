use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

pub(crate) fn check_recipient(same: bool) -> Result<(), Fault> {
    if same {
        return Err(Fault::new("Error", "an A2A member cannot message itself"));
    }
    Ok(())
}

pub(super) fn delivery(input: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    check_recipient(input.get("same").and_then(Value::as_bool) == Some(true))?;
    let request = host("delivery", Value::Null)?;
    let mode = match request {
        Value::Null => "quiet",
        Value::String(ref mode) if matches!(mode.as_str(), "quiet" | "wakeup") => mode,
        _ => return Err(Fault::new("TypeError", "A2A delivery must be 'quiet' or 'wakeup'")),
    };
    if input.get("kind").and_then(Value::as_str) == Some("remote") && mode == "quiet" {
        let name = host("name", Value::Null)?;
        let name = name.as_str().unwrap_or_default();
        return Err(Fault::new(
            "Error",
            format!("remote A2A member '{name}' cannot accept quiet injection; use followup_task or delivery 'wakeup'"),
        ));
    }
    Ok(json!(mode))
}
