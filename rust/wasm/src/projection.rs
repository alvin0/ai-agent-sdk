use crate::binding_error;
use ai_agent_sdk_core::{accounting, permission, protocol, repetition, tool_output};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = preToolPolicy)]
pub fn pre_tool_policy(kind: &str) -> u32 {
    permission::pre_tool_policy(kind) as u32
}

#[wasm_bindgen(js_name = approvalPolicy)]
pub fn approval_policy(answer: &str) -> u32 {
    permission::approval_policy(answer) as u32
}

#[wasm_bindgen(js_name = postToolPolicy)]
pub fn post_tool_policy(kind: &str) -> u32 {
    permission::post_tool_policy(kind) as u32
}

#[wasm_bindgen(js_name = validateUsageCounters)]
pub fn validate_usage_counters(counters: &[f64], normalize: bool) -> Box<[f64]> {
    Box::new(accounting::validate_usage_counters(counters, normalize))
}

#[wasm_bindgen(js_name = addUsageCounterSets)]
pub fn add_usage_counter_sets(counters: &[f64]) -> Box<[f64]> {
    Box::new(accounting::add_usage_counter_sets(counters))
}

#[wasm_bindgen(js_name = sumBudgetBuckets)]
pub fn sum_budget_buckets(counters: &[f64]) -> f64 {
    accounting::sum_budget_buckets(counters)
}

#[wasm_bindgen(js_name = projectStreamBlocks)]
pub fn project_stream_blocks(kinds: &[u8], projection: f64) -> Result<Box<[u8]>, JsError> {
    use protocol::blocks::{BlockProjection, project_stream_blocks};
    let projection = BlockProjection::try_from(projection).map_err(binding_error)?;
    Ok(project_stream_blocks(kinds, projection).into_boxed_slice())
}

#[wasm_bindgen(js_name = roundCommentaryEnd)]
pub fn round_commentary_end(length: usize, boundary: usize, policy: u8) -> usize {
    protocol::blocks::commentary_end(length, boundary, policy)
}

#[wasm_bindgen(js_name = toolArgumentFingerprint)]
pub fn tool_argument_fingerprint(units: &[u16]) -> String {
    repetition::tool_argument_fingerprint(units)
}

#[wasm_bindgen(js_name = jsonWriteLocation)]
pub fn json_write_location(units: &[u16], has_bom: bool, reported_offset: f64) -> Box<[f64]> {
    tool_output::json_write::diagnostic_location(units, has_bom, reported_offset).map_or_else(
        || Box::new([]) as Box<[f64]>,
        |location| Box::new(location) as Box<[f64]>,
    )
}

#[wasm_bindgen(js_name = toolTextWindow)]
pub fn tool_text_window(units: &[u16], max_tokens: f64) -> Box<[u32]> {
    tool_output::tool_text_window(units, max_tokens).map_or_else(
        || Box::new([]) as Box<[u32]>,
        |window| Box::new([window.head_end, window.tail_start]) as Box<[u32]>,
    )
}

#[wasm_bindgen(js_name = projectToolRepeats)]
pub fn project_tool_repeats(keys: &[u32], previous_count: f64) -> Box<[f64]> {
    repetition::project_tool_repeats(keys, previous_count).into_boxed_slice()
}

#[wasm_bindgen(js_name = planToolRepeatLimit)]
pub fn plan_tool_repeat_limit(keys: &[u32], previous_count: f64, limit: f64) -> Box<[u8]> {
    repetition::plan_tool_repeat_limit(keys, previous_count, limit).into_boxed_slice()
}

#[wasm_bindgen(js_name = repeatedToolSuffixCycle)]
pub fn repeated_tool_suffix_cycle(steps: &[u32], max_period: f64) -> Box<[u32]> {
    repetition::repeated_tool_suffix_cycle(steps, max_period).map_or_else(
        || Box::new([]) as Box<[u32]>,
        |cycle| Box::new([cycle.period, cycle.repetitions]) as Box<[u32]>,
    )
}

#[wasm_bindgen(js_name = foldUsageBudget)]
pub fn fold_usage_budget(current: f64, attempts: f64, logical: f64) -> f64 {
    accounting::fold_usage_budget(current, attempts, logical)
}

#[wasm_bindgen(js_name = rollupUsageBudget)]
pub fn rollup_usage_budget(rows: &[f64]) -> Box<[f64]> {
    accounting::budget::rollup_budget(rows).into_boxed_slice()
}

#[wasm_bindgen(js_name = projectUsageBudget)]
pub fn project_usage_budget(parts: &[f64], total: f64) -> f64 {
    accounting::budget::project_budget(parts, total)
}

#[wasm_bindgen(js_name = toolArgumentPlan)]
pub fn tool_argument_plan(units: &[u16]) -> Box<[u32]> {
    ai_agent_sdk_core::tool::arguments::plan(units).into_boxed_slice()
}

#[wasm_bindgen(js_name = toolJsonErrorOffset)]
pub fn tool_json_error_offset(units: &[u16]) -> u32 {
    ai_agent_sdk_core::tool::arguments::offset(tool_output::json_write::error_offset(units))
}

#[wasm_bindgen(js_name = toolEstimateTokens)]
pub fn tool_estimate_tokens(length: u32) -> u32 {
    ai_agent_sdk_core::tool::result::estimate_tokens(length)
}

#[wasm_bindgen(js_name = toolSchemaFacts)]
pub fn tool_schema_facts(facts: &[u32]) -> String {
    ai_agent_sdk_core::tool::definition::schema_receipt(facts)
}

#[wasm_bindgen(js_name = toolSpillCharacters)]
pub fn tool_spill_characters(units: &[u16]) -> u32 {
    tool_output::spill_characters(units)
}

#[wasm_bindgen(js_name = toolSpillWindow)]
pub fn tool_spill_window(units: &[u16], characters: u32, range: &[f64]) -> Result<Box<[f64]>, JsError> {
    let [offset, limit] = range else {
        return Err(binding_error("expected a tool spill range"));
    };
    Ok(Box::new(tool_output::spill_window(units, characters, *offset, *limit)))
}

#[wasm_bindgen(js_name = jsonGraph)]
pub fn json_graph(query: u32, facts: u32, depth: u32) -> u32 {
    ai_agent_sdk_core::json_graph(query, facts, depth)
}
