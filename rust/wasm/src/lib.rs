#![forbid(unsafe_code)]

#[cfg(any(
    feature = "sdk-runtime",
    feature = "companion-a2a",
    feature = "companion-mcp",
    feature = "companion-sandbox"
))]
mod js_glue;

#[cfg(feature = "companion-a2a")]
mod a2a;
#[cfg(feature = "sdk-runtime")]
mod agent_mode;
#[cfg(feature = "wire-anthropic-messages")]
mod anthropic;
#[cfg(feature = "sdk-runtime")]
mod assembler;
#[cfg(feature = "sdk-runtime")]
mod assistant_tools;
#[cfg(feature = "sdk-runtime")]
mod attempts;
#[cfg(feature = "sdk-runtime")]
mod catalog_cache;
#[cfg(feature = "wire-openai-chat-completions")]
mod chat;
#[cfg(feature = "sdk-runtime")]
mod compaction_config;
#[cfg(feature = "sdk-runtime")]
mod compaction_state;
#[cfg(feature = "sdk-runtime")]
mod composition;
#[cfg(feature = "sdk-runtime")]
mod context_section;
#[cfg(feature = "sdk-runtime")]
mod delivery;
#[cfg(feature = "sdk-runtime")]
mod embedding;
#[cfg(feature = "sdk-runtime")]
mod embedding_flow;
#[cfg(feature = "sdk-runtime")]
mod embedding_manager;
#[cfg(feature = "sdk-runtime")]
mod embedding_usage;
#[cfg(feature = "sdk-runtime")]
mod embedding_validation;
#[cfg(feature = "sdk-runtime")]
mod evidence;
#[cfg(feature = "sdk-runtime")]
mod finalization;
#[cfg(feature = "wire-gemini-interactions")]
mod gemini;
#[cfg(feature = "sdk-runtime")]
mod heap;
#[cfg(feature = "sdk-runtime")]
mod history;
#[cfg(feature = "sdk-runtime")]
mod image_retention;
#[cfg(feature = "sdk-runtime")]
mod interop;
#[cfg(feature = "sdk-runtime")]
mod journal;
#[cfg(feature = "sdk-runtime")]
mod ledger;
#[cfg(feature = "sdk-runtime")]
mod lifecycle;
#[cfg(feature = "sdk-runtime")]
mod loop_queue;
#[cfg(feature = "sdk-runtime")]
mod managed_team;
#[cfg(feature = "companion-mcp")]
mod mcp;
#[cfg(feature = "sdk-runtime")]
mod memory;
#[cfg(feature = "sdk-runtime")]
mod model_limits;
#[cfg(feature = "sdk-runtime")]
mod observation_keys;
#[cfg(feature = "sdk-runtime")]
mod output_schema;
#[cfg(feature = "sdk-runtime")]
mod projection;
#[cfg(feature = "sdk-runtime")]
mod registry_topology;
#[cfg(feature = "wire-responses")]
mod responses;
#[cfg(feature = "sdk-runtime")]
mod retry_stream;
#[cfg(feature = "sdk-runtime")]
mod run_engine;

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = planTeamCloseDefault)]
pub fn plan_team_close_default(facts: f64) -> u32 {
    ai_agent_sdk_core::run_engine::host_plan::team_close_default(facts)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = deepToolSchema)]
pub fn deep_tool_schema() -> Result<String, JsError> {
    ai_agent_sdk_core::run_engine::deep_tool_schema().map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen::prelude::wasm_bindgen(js_name = userInputToolSchema)]
pub fn user_input_tool_schema(interactive: bool) -> Result<String, JsError> {
    ai_agent_sdk_core::run_engine::user_input_tool_schema(interactive).map_err(binding_error)
}
#[cfg(feature = "sdk-runtime")]
mod run_lifecycle;
#[cfg(any(feature = "companion-a2a", feature = "companion-mcp", feature = "sdk-runtime"))]
mod rust_task;
#[cfg(feature = "companion-sandbox")]
mod sandbox;
#[cfg(feature = "sdk-runtime")]
mod session;
#[cfg(feature = "sdk-runtime")]
mod skill_activation;
#[cfg(feature = "sdk-runtime")]
mod skills;
#[cfg(feature = "sdk-runtime")]
mod synthesis;
#[cfg(feature = "sdk-runtime")]
mod team_policy;
#[cfg(feature = "sdk-runtime")]
mod team_settlement;
#[cfg(feature = "sdk-runtime")]
mod trace_index;
#[cfg(feature = "sdk-runtime")]
mod turn;
#[cfg(feature = "sdk-runtime")]
mod turn_config;
#[cfg(feature = "sdk-runtime")]
mod usage_event_buffer;

#[cfg(any(feature = "companion-a2a", feature = "companion-mcp", feature = "sdk-runtime"))]
use wasm_bindgen::JsError;

#[cfg(any(feature = "companion-a2a", feature = "companion-mcp", feature = "sdk-runtime"))]
fn binding_error(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}

#[cfg(feature = "sdk-runtime")]
mod tool_registry;
#[cfg(feature = "sdk-runtime")]
mod tool_waits;
