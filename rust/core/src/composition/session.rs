use crate::io::bridge::policy::Fault;
use serde_json::Value;

pub fn admit_runtime_session(input: &Value) -> Result<(), Fault> {
    let flag = |key| input.get(key) == Some(&Value::Bool(true));
    let operation = input.get("operation").and_then(Value::as_str).unwrap_or_default();
    let fault = match operation {
        "open" if flag("closing") => Fault::new("SESSION_CLOSED", "Runtime agent session is closed"),
        "owner" if flag("aborted") => Fault::new("TEAM_CLOSED", "Runtime team session is closed"),
        "idle" if flag("aborted") => Fault::new("RUNTIME_OPERATION_ABORTED", "Runtime idle wait was aborted"),
        "start" if flag("active") => Fault::new("Error", "Cannot start while a runtime session is active"),
        "reset" if flag("active") => Fault::new("Error", "Cannot reset while a runtime session is active"),
        "close" if flag("owned") => Fault::new(
            "TEAM_AGENT_OWNERSHIP_INVALID",
            "The team owns its member session lifetimes. Close the team instead.",
        ),
        "close" if flag("active") => Fault::new("Error", "Cannot close while a runtime session is active"),
        _ => return Ok(()),
    };
    Err(fault)
}
