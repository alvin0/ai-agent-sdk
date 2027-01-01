use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

use super::managed_catalog::Tool;

pub(crate) const TASK_TOOLS: [Tool; 3] = [Tool::TaskCreate, Tool::TaskList, Tool::TaskUpdate];
pub(crate) const NOTICE_SOURCE: (&str, &str) = ("app", "managed-team");
pub(crate) const COMPACT_LIST: bool = true;
const MAX_IDS: u32 = 128;

pub(crate) fn unknown_member(name: &str) -> String {
    format!("unknown collaboration member '{name}'")
}

pub(crate) fn operation(tool: Tool) -> &'static str {
    match tool {
        Tool::TaskCreate => "create",
        Tool::TaskUpdate => "update",
        _ => "list",
    }
}
pub(crate) fn wake_after_injection(is_lead: bool) -> bool {
    !is_lead
}
pub(crate) fn valid_count(length: f64) -> bool {
    length <= f64::from(MAX_IDS)
}
pub(crate) fn valid_id(units: Option<f64>) -> bool {
    units.is_some_and(|count| count > 0.)
}

pub(crate) fn valid_ids(ids: &Value) -> bool {
    let Some(ids) = ids.as_array() else { return false };
    u32::try_from(ids.len()).is_ok_and(|n| valid_count(f64::from(n)))
        && ids
            .iter()
            .all(|id| valid_id(id.as_str().and_then(|id| u32::try_from(id.len()).ok()).map(f64::from)))
}

const FIELDS: &[&str] = &["id", "title", "blockedBy", "notes"];
const UPDATE_FIELDS: &[&str] = &["expectedRevision", "action", "result"];

pub(crate) fn parse(operation: &Value, host: &mut Effect<'_>) -> Result<Value, Fault> {
    let keys = host("keys", Value::Null)?;
    let has_only = |allowed: &[&str], extra: &[&str]| {
        keys.as_array().is_some_and(|keys| {
            keys.iter().all(|key| {
                key.as_str()
                    .is_some_and(|key| allowed.contains(&key) || extra.contains(&key))
            })
        })
    };
    let action = operation.as_str().unwrap_or_default();
    let allowed = match action {
        "list" => has_only(&["ids", "status"], &[]),
        "create" => has_only(FIELDS, &[]),
        _ => has_only(FIELDS, UPDATE_FIELDS),
    };
    if !keys.is_array() {
        return Err(Fault::new("TypeError", "task arguments must be an object"));
    }
    if !allowed {
        return Err(Fault::new("TypeError", "unknown task argument"));
    }
    if action == "list" {
        if host("validIds", Value::Null)? != true {
            return Err(Fault::new("TypeError", "ids must be an array of at most 128 task ids"));
        }
        let status = host("status", Value::Null)?;
        if !status.is_null() && !matches!(status.as_str(), Some("pending" | "claimed" | "completed")) {
            return Err(Fault::new("TypeError", "unknown task status"));
        }
    }
    if action == "update" {
        let action = host("action", Value::Null)?;
        let fields = match action.as_str() {
            Some("complete") => &["notes", "result"][..],
            Some("claim" | "release" | "reopen" | "annotate") => &["notes"],
            _ => &[],
        };
        if fields.is_empty() || !has_only(&["id", "expectedRevision", "action"], fields) {
            return Err(Fault::new("TypeError", "unsupported task action or fields for action"));
        }
    }
    Ok(Value::Null)
}

pub(crate) fn schemas(lead: bool) -> Value {
    let notes = "Shared task scratchpad. Replace using the latest revision; preserve others’ findings.";
    let fields = json!({
        "id": {"type": "string", "description": "Stable team-local task id, at most 128 UTF-8 bytes."},
        "title": {"type": "string", "description": "Concrete objective and completion criteria."},
        "blockedBy": {"type": "array", "items": {"type": "string"},
            "description": "Existing task ids that must complete before work can finish. Cycles are rejected."},
        "notes": {"type": "string", "description": notes},
    });
    let actions = if lead {
        json!(["claim", "release", "complete", "reopen", "annotate"])
    } else {
        json!(["claim", "release", "complete", "annotate"])
    };
    json!([
      {"name": "task_create", "budgetExempt": true,
        "description": "Create a shared pending task. All members can read its notes, dependencies and result.",
        "parameters": {"type": "object", "properties": fields, "required": ["id", "title"],
          "additionalProperties": false}},
      {"name": "task_list", "budgetExempt": true,
        "description": concat!(
          "List compact task status, revisions, owners and readiness. Filter by status or ids. ",
          "Use ids to fetch full task notes and results."
        ), "parameters": {"type": "object", "properties": {
          "ids": {"type": "array", "items": {"type": "string"}, "maxItems": MAX_IDS},
          "status": {"type": "string", "enum": ["pending", "claimed", "completed"]}},
          "additionalProperties": false}},
      {"name": "task_update", "budgetExempt": true, "description": concat!(
          "Compare-and-set a task using expectedRevision from task_list. Claim reserves even a blocked task; ",
          "work only when ready=true. Release/complete require the owner or lead; reopen is lead-only. ",
          "annotate replaces shared notes for any member. A completed task can reopen after its completed dependents. ",
          "A stale revision changes nothing: read again before retrying."
        ), "parameters": {"type": "object", "properties": {
          "id": fields.get("id"), "notes": fields.get("notes"), "expectedRevision": {"type": "integer", "minimum": 1},
          "action": {"type": "string", "enum": actions},
          "result": {"type": "string", "description": "Retained findings on complete; readable by every member."}},
          "required": ["id", "expectedRevision", "action"], "additionalProperties": false}}
    ])
}
