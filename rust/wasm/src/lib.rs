#![forbid(unsafe_code)]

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
mod context_section;
#[cfg(feature = "sdk-runtime")]
mod delivery;
#[cfg(feature = "sdk-runtime")]
mod embedding;
#[cfg(feature = "sdk-runtime")]
mod embedding_usage;
#[cfg(feature = "sdk-runtime")]
mod evidence;
#[cfg(feature = "sdk-runtime")]
mod finalization;
#[cfg(feature = "wire-gemini-interactions")]
mod gemini;
#[cfg(feature = "sdk-runtime")]
mod history;
#[cfg(feature = "sdk-runtime")]
mod image_retention;
#[cfg(feature = "sdk-runtime")]
mod interop;
#[cfg(feature = "sdk-runtime")]
mod ledger;
#[cfg(feature = "sdk-runtime")]
mod lifecycle;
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

#[cfg(any(
    feature = "companion-mcp",
    feature = "companion-sandbox",
    feature = "sdk-runtime",
    feature = "wire-anthropic-messages",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
use wasm_bindgen::JsError;

#[cfg(any(
    feature = "companion-mcp",
    feature = "companion-sandbox",
    feature = "sdk-runtime",
    feature = "wire-anthropic-messages",
    feature = "wire-openai-chat-completions",
    feature = "wire-responses"
))]
fn binding_error(error: impl std::fmt::Display) -> JsError {
    JsError::new(&error.to_string())
}
