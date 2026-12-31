//! Metadata for compatibility controls. Runtime actions use the owned coordinator.
use super::{Tool, WaitLimits};
use crate::team::{
    arguments::message_schema,
    member_support::wait_description,
    surface_model::{legacy, result_page},
};
use serde_json::{Value, json};

pub(super) fn spawn(roles: Value) -> Value {
    legacy::spawn_metadata(roles)
}

pub(super) fn close(protected: bool) -> Value {
    legacy::close(protected)
}

fn roster() -> Value {
    json!({
        "name": "list_agents",
        "description": concat!("List local and remote addressable agents, their protocols, ",
            "supported delivery modes, and status."),
        "parameters": { "type": "object", "properties": {}, "additionalProperties": false },
    })
}

fn message(followup: bool, tool: Tool) -> Value {
    let (description, input) = if followup {
        (
            concat!(
                "Send active work to a local agent or interoperable remote A2A peer ",
                "and return acceptance immediately for local work. Remote calls return their transport result. ",
                "Use wait_agents to join local work; it returns new settled results."
            ),
            "Follow-up instruction the target must process.",
        )
    } else {
        (
            concat!(
                "Send quiet context to another local agent from list_agents, other than yourself.",
                " This does not start a task or return its final result. Remote A2A peers require followup_task."
            ),
            "Message to add to the target context.",
        )
    };
    json!({ "name": tool.name(), "description": description, "parameters": message_schema(&json!(input)) })
}

/// The members of a collaborating team wake each other with a message.
pub(super) fn shared_message(pair_limit: u64) -> Value {
    let description = format!(
        concat!(
            "Send attributed context to a collaboration member. Idle recipients start a new turn; ",
            "busy recipients read it at their next step. Returns acceptance only. ",
            "At most {} message-triggered turn credits per pair for this team lifetime.",
        ),
        pair_limit
    );
    let input = json!("Actionable findings or request; avoid acknowledgement loops.");
    json!({ "name": Tool::Message.name(), "description": description, "parameters": message_schema(&input) })
}

pub(crate) fn worker(limits: WaitLimits, full: bool) -> Vec<(Tool, Value)> {
    let mut tools = vec![
        (Tool::List, roster()),
        (Tool::Result, result_page::metadata(None)),
        (Tool::Message, message(false, Tool::Message)),
    ];
    if full {
        tools.extend([
            (Tool::Followup, message(true, Tool::Followup)),
            (Tool::Wait, wait(limits)),
        ]);
    }
    tools
}

fn wait(WaitLimits { minimum, timeout }: WaitLimits) -> Value {
    let maximum = timeout.map(|value| value.to_string());
    let timeout_description = wait_description(maximum.as_deref(), &minimum.to_string());
    json!({
        "name": "wait_agents",
        "description": concat!(
            "Join all selected agents until they settle or the timeout expires. Prefer long waits. ",
            "Returns compact new results directly, without repeating settlement notices. ",
            "Returns early with interrupted=true when the user sends you something while you wait, ",
            "so read that before waiting again."
        ),
        "parameters": {
            "type": "object",
            "properties": {
                "targets": {
                    "type": "array",
                    "items": {"type":"string"},
                    "minItems": 1,
                    "description": "Exact agent names returned by list_agents."
                },
                "timeoutMs": { "type":"number", "description": timeout_description }
            },
            "required": ["targets"],
            "additionalProperties": false,
        },
    })
}
