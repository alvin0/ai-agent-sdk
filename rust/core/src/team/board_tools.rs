use crate::io::bridge::policy::{Effect, Fault};
use serde_json::{Value, json};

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
          "ids": {"type": "array", "items": {"type": "string"}, "maxItems": 128},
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
