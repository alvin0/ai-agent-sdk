//! A restored lead retains tool disclosure, but never revives historical workers.
use super::JsonSession;
use crate::run_engine::HistoryEvent;
use std::collections::BTreeMap;

impl JsonSession {
    pub(super) fn has_successful_spawn(&self) -> bool {
        let Some(rows) = self.log.snapshot().after(0) else {
            return false;
        };
        let mut spawns = BTreeMap::new();
        for row in rows.iter() {
            match &row.event {
                HistoryEvent::ToolCall { call_id, name, .. }
                    if matches!(name.as_str(), "spawn_agent" | "spawn_agents") =>
                {
                    spawns.insert(call_id, name.as_str());
                }
                HistoryEvent::ToolResult { call_id, result, .. } if !result.is_error => match spawns.get(call_id) {
                    Some(&"spawn_agent") => return true,
                    Some(&"spawn_agents") if result.value.as_ref().is_some_and(successful_batch) => return true,
                    _ => {}
                },
                _ => {}
            }
        }
        false
    }
}

fn successful_batch(value: &serde_json::Value) -> bool {
    value
        .get("workers")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|workers| {
            workers.iter().any(|worker| {
                matches!(
                    worker.get("status").and_then(serde_json::Value::as_str),
                    Some("queued" | "running" | "completed")
                )
            })
        })
}
