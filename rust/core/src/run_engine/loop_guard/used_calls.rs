//! A result belongs to one call id. A call that repeats an id of the session is not run.
use crate::{
    model::Message,
    run_engine::{AgentRun, Step},
};
use std::{collections::HashSet, sync::Arc};

impl AgentRun {
    pub(in crate::run_engine) fn used_call(&self, id: &str) -> bool {
        self.loop_guard.hidden_calls.contains(id) || self.history.iter().rev().any(|message| calls(message, id))
    }

    /// The calls that a compaction removed from the messages of the model.
    pub(in crate::run_engine) fn hide_calls(&mut self, ids: HashSet<String>) {
        self.loop_guard.hidden_calls = ids;
    }

    pub(in crate::run_engine) fn warn_duplicate_calls(&mut self, step: &mut Step, ids: &[String]) {
        if !ids.is_empty() {
            let notice = crate::agent_loop::round::duplicate_call_notice(ids.iter().map(String::as_str));
            self.append_advice(step, "tool-loop-duplicate-guard", &notice);
        }
    }
}

fn calls(message: &Arc<Message>, id: &str) -> bool {
    message.role == "assistant"
        && message.content.iter().any(|block| {
            block.kind == "tool-call" && block.fields.get("id").and_then(serde_json::Value::as_str) == Some(id)
        })
}
