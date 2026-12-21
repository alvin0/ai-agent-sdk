use crate::binding_error;
use ai_agent_sdk_core::memory;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(index: number) => number")]
    pub type MemoryEscapedLength;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &MemoryEscapedLength, receiver: &JsValue, index: u32) -> Result<u32, JsValue>;
}

#[wasm_bindgen(js_name = planMemoryRender)]
pub fn plan_memory_render(
    remaining: f64,
    rows: &[f64],
    escaped_length: &MemoryEscapedLength,
) -> Result<Box<[f64]>, JsValue> {
    memory::MemoryRenderRows::from_layout(remaining, rows)
        .map_err(|error| JsValue::from(binding_error(error)))?
        .fit(|index| escaped_length.invoke(&JsValue::UNDEFINED, index))
        .map(Vec::into_boxed_slice)
}

#[wasm_bindgen(js_name = compactionPressureBackoff)]
pub fn compaction_pressure_backoff(threshold: f64, before: f64, after: f64, non_compactable: f64) -> u32 {
    memory::compaction_pressure_backoff(threshold, before, after, non_compactable)
}

#[wasm_bindgen(js_name = planCompactionPrune)]
pub fn plan_compaction_prune(max_chars: f64, lengths: &[u32]) -> Result<Box<[f64]>, JsError> {
    memory::plan_compaction_prune(max_chars, lengths)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = planCompactionReplay)]
pub fn plan_compaction_replay(max_chars: f64, remaining: f64, leaves: &[f64]) -> Result<Box<[f64]>, JsError> {
    memory::plan_compaction_replay(max_chars, remaining, leaves)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = estimateContextCost)]
pub fn estimate_context_cost(words: &[f64]) -> Result<Box<[f64]>, JsError> {
    memory::estimate_context_cost(words)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = planHistoryToolPairing)]
pub fn plan_history_tool_pairing(words: &[u32]) -> Result<Box<[u32]>, JsError> {
    memory::plan_history_tool_pairing(words)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = resolveCompactionBudget)]
pub fn resolve_compaction_budget(present: u32, operands: &[f64]) -> Result<Box<[f64]>, JsError> {
    memory::resolve_compaction_budget_packed(present, operands)
        .map(|budget| budget.map_or_else(Vec::new, Vec::from).into_boxed_slice())
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = worthCompacting)]
pub fn worth_compacting(saved: f64, cost: f64, turns: f64, token_cost: f64) -> bool {
    memory::worth_compacting(saved, cost, turns, token_cost)
}

#[wasm_bindgen(js_name = projectHistoryReplay)]
pub fn project_history_replay(words: &[f64]) -> Result<Box<[u32]>, JsError> {
    ai_agent_sdk_core::history::replay::project_words(words.iter().copied())
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = projectHistoryIndexes)]
pub fn project_history_indexes(entry_count: u32, codes: &[u32]) -> Result<Box<[u32]>, JsError> {
    memory::project_history_indexes(entry_count, codes)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = compactablePrefixLength)]
pub fn compactable_prefix_length(estimates: &[f64], tool_blocks: &[u32], retain_tokens: f64) -> Result<u32, JsError> {
    memory::compactable_prefix_length(estimates, tool_blocks, retain_tokens).map_err(binding_error)
}

#[wasm_bindgen]
pub struct MemoryCapacity {
    inner: memory::MemoryCapacity,
}

#[wasm_bindgen]
impl MemoryCapacity {
    #[wasm_bindgen(constructor)]
    pub fn new(max_items: f64, max_item_chars: f64, max_stored_chars: f64) -> Result<Self, JsError> {
        let inner = memory::MemoryCapacity::new(max_items, max_item_chars, max_stored_chars).map_err(binding_error)?;
        Ok(Self { inner })
    }

    pub fn state(&self) -> Box<[f64]> {
        Box::new(self.inner.state())
    }

    #[wasm_bindgen(js_name = restoreState)]
    pub fn restore_state(&mut self, state: &[f64]) -> Result<(), JsError> {
        self.inner.restore_state(state).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = nextId)]
    pub fn next_id(&self) -> f64 {
        self.inner.next_id()
    }

    #[wasm_bindgen]
    pub fn check(&self, existing_chars: f64, chars: f64, restoring: bool) -> f64 {
        self.inner
            .check(existing_chars, chars, restoring)
            .unwrap_or_else(|error| error.code())
    }

    #[wasm_bindgen]
    pub fn commit(&mut self, existing: bool, resulting_chars: f64, id: &str) -> Result<f64, JsError> {
        self.inner
            .commit(existing, resulting_chars, memory::MemoryId::Explicit(id))
            .map_err(binding_error)
    }

    #[wasm_bindgen(js_name = commitGenerated)]
    pub fn commit_generated(
        &mut self,
        existing: bool,
        resulting_chars: f64,
        generated_id: f64,
    ) -> Result<f64, JsError> {
        self.inner
            .commit(existing, resulting_chars, memory::MemoryId::Generated(generated_id))
            .map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn restore(&mut self, existing_chars: f64, chars: f64, id: &str) -> f64 {
        self.inner
            .restore(existing_chars, chars, id)
            .unwrap_or_else(|error| error.code())
    }

    #[wasm_bindgen]
    pub fn forget(&mut self, chars: f64) -> Result<(), JsError> {
        self.inner.forget(chars).map_err(binding_error)
    }
}
