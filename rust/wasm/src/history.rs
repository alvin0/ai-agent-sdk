use ai_agent_sdk_core::history::{
    HistoryIndex as Index, validate_history_end_fields as validate_end, validate_history_metadata as validate,
    validate_history_prune_fields as validate_prune, validate_history_tool_fields as validate_tool,
};
use wasm_bindgen::prelude::{JsError, JsValue, wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct HistoryIndex {
    inner: Index,
}

#[wasm_bindgen]
impl HistoryIndex {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn fork(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }

    #[wasm_bindgen(js_name = compactionGuard)]
    pub fn compaction_guard(&self, id: &[u16], action: u32) -> u32 {
        self.inner.compaction_guard(id, action)
    }

    #[wasm_bindgen(js_name = recordCompaction)]
    pub fn record_compaction(&mut self, id: &[u16], action: u32) {
        self.inner.record_compaction(id, action);
    }

    #[wasm_bindgen(js_name = compactionOutcome)]
    pub fn compaction_outcome(&self, id: &[u16], flags: u32) -> u32 {
        self.inner.compaction_outcome(id, flags)
    }

    #[wasm_bindgen(js_name = compactionStep)]
    pub fn compaction_step(&mut self, handle: u32, operation: u32, flags: u32) -> u32 {
        self.inner.compaction_step(handle, operation, flags)
    }

    #[wasm_bindgen(js_name = recordMessageTriple)]
    pub fn record_message_triple(&mut self, first: u32, second: u32, third: u32) {
        self.inner.record_messages(&[first, second, third]);
    }

    #[wasm_bindgen(js_name = firstInvisible)]
    pub fn first_invisible(&self, targets: &[u32], skip_zero: bool) -> f64 {
        self.inner.first_invisible(targets, skip_zero)
    }

    #[wasm_bindgen(js_name = hasVisibleInRange)]
    pub fn has_visible_in_range(&self, from: u32, to: u32) -> bool {
        self.inner.has_visible_in_range(from, to)
    }

    #[wasm_bindgen(js_name = removeRange)]
    pub fn remove_range(&mut self, from: u32, to: u32) {
        self.inner.remove_range(from, to);
    }

    #[wasm_bindgen(js_name = removeTargets)]
    pub fn remove_targets(&mut self, targets: &[u32]) {
        self.inner.remove_targets(targets);
    }

    #[wasm_bindgen(js_name = recordMessage)]
    pub fn record_message(&mut self, seq: u32) {
        self.inner.record_message(seq);
    }

    #[wasm_bindgen(js_name = recordMessages)]
    pub fn record_messages(&mut self, seqs: &[u32]) {
        self.inner.record_messages(seqs);
    }

    #[wasm_bindgen(js_name = recordUserInputRange)]
    pub fn record_user_input_range(
        &mut self,
        start: u32,
        sources: &str,
        cutoff: u32,
    ) -> Result<bool, wasm_bindgen::JsError> {
        self.inner
            .record_user_input_range(start, sources.as_bytes(), cutoff)
            .ok_or_else(|| wasm_bindgen::JsError::new("invalid history input range"))
    }

    #[wasm_bindgen(js_name = taskChangedSince)]
    pub fn task_changed_since(&self, seq: u32) -> bool {
        self.inner.task_changed_since(seq)
    }

    #[wasm_bindgen(js_name = recordTerminalInputRange)]
    pub fn record_terminal_input_range(
        &mut self,
        start: u32,
        sources: &str,
        complete_prefix: bool,
    ) -> Result<u32, wasm_bindgen::JsError> {
        self.inner
            .record_terminal_input_range(start, sources.as_bytes(), complete_prefix)
            .ok_or_else(|| wasm_bindgen::JsError::new("invalid history input range"))
    }

    #[wasm_bindgen(js_name = terminalInputState)]
    pub fn terminal_input_state(&self, complete_prefix: bool) -> u32 {
        self.inner.terminal_input_state(complete_prefix)
    }
}

#[wasm_bindgen(js_name = validateHistoryMetadata)]
pub fn validate_history_metadata(phase: u32, facts: &[f64]) -> Result<u32, wasm_bindgen::JsError> {
    validate(phase, facts).map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
}

#[wasm_bindgen(js_name = validateHistoryToolFields)]
pub fn validate_history_tool_fields(phase: u32, flags: u32, value: f64) -> Result<u32, wasm_bindgen::JsError> {
    validate_tool(phase, flags, value).map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
}

#[wasm_bindgen(js_name = validateHistoryPruneFields)]
pub fn validate_history_prune_fields(original: f64, seq: f64, before: f64, after: f64) -> u32 {
    validate_prune(original, seq, before, after)
}

#[wasm_bindgen(js_name = validateHistoryEndFields)]
pub fn validate_history_end_fields(threshold: f64, non_compactable: f64, backoff: f64, cooldown: f64) -> u32 {
    validate_end(threshold, non_compactable, backoff, cooldown)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(kind: string, payload: string) => string")]
    pub type AgentPolicyEffect;

    #[wasm_bindgen(method, catch, js_name = call)]
    pub(crate) fn invoke(
        effect: &AgentPolicyEffect,
        receiver: &JsValue,
        kind: &str,
        payload: &str,
    ) -> Result<String, JsValue>;
}

#[wasm_bindgen(js_name = agentPolicy)]
pub fn agent_policy(operation: &str, input: &str, effect: &AgentPolicyEffect) -> Result<String, JsError> {
    ai_agent_sdk_core::agent_policy::binding(operation, input, |kind, payload| {
        effect
            .invoke(&JsValue::NULL, kind, &payload)
            .map_err(|_| "Synchronous Core host effect failed".to_owned())
    })
    .map_err(|error| JsError::new(&error.to_string()))
}

#[wasm_bindgen(js_name = leafPolicy)]
pub fn leaf_policy(operation: &str, input: &str, effect: &AgentPolicyEffect) -> Result<String, JsError> {
    ai_agent_sdk_core::leaf::binding(operation, input, |kind, payload| {
        effect
            .invoke(&JsValue::NULL, kind, &payload)
            .map_err(|_| "Synchronous Core host effect failed".to_owned())
    })
    .map_err(|error| JsError::new(&error.to_string()))
}

#[wasm_bindgen(js_name = historyCheckBytes)]
pub fn history_check_bytes(sizes: &[f64], total: f64, max_entry_bytes: f64, max_bytes: f64) -> Box<[f64]> {
    ai_agent_sdk_core::history::storage::check_bytes(sizes, total, max_entry_bytes, max_bytes)
        .to_vec()
        .into_boxed_slice()
}
