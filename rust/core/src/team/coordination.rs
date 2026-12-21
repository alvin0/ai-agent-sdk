use crate::{
    interop::WaitGraph,
    io::bridge::{PolicyEffect, PolicyResult, policy_fault, run_policy},
    js_json_utf16::units,
};
use serde_json::{Value, json};
use std::cell::RefCell;

pub fn apply(
    graph: &RefCell<WaitGraph>,
    operation: &str,
    input: &str,
    effect: impl FnMut(&str, &str) -> Result<String, String>,
) -> serde_json::Result<String> {
    run_policy(operation, input, effect, |operation, input, host| {
        command(graph, operation, input, host)
    })
}

pub fn command(
    graph: &RefCell<WaitGraph>,
    operation: &str,
    input: &Value,
    host: &mut PolicyEffect<'_>,
) -> PolicyResult {
    let sender = input.get("sender").and_then(Value::as_str).map(units);
    let values = input
        .get("targets")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let targets = values.iter().filter_map(Value::as_str).map(units).collect::<Vec<_>>();
    match operation {
        "begin" => {
            for value in values {
                host("address", value.clone())?;
                if let (Some(sender), Some(target)) = (sender.as_ref(), value.as_str())
                    && graph.borrow().would_cycle(sender, &units(target))
                {
                    return Err(json!({ "name": "AgentSdkError", "code": "TEAM_WAIT_CYCLE",
                        "message": "wait_agents would create a coordination cycle" }));
                }
            }
            if let Some(sender) = sender {
                let mut graph = graph.borrow_mut();
                for target in targets {
                    graph.hold(&sender, &target);
                }
            }
        }
        "end" => {
            if let Some(sender) = sender {
                let mut graph = graph.borrow_mut();
                for target in targets {
                    graph.release(&sender, &target);
                }
            }
        }
        "clear" => graph.borrow_mut().clear(),
        _ => return Err(policy_fault("TypeError", "Unknown team coordination operation")),
    }
    Ok(Value::Null)
}
