// The addon makes thousands of short-lived small allocations per agent step. The
// host's malloc, slow on musl above all, would otherwise be a visible share.
#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[cfg(feature = "companion-a2a")]
pub mod a2a;
pub mod agent_mode;
#[cfg(feature = "wire-anthropic-messages")]
pub mod anthropic;
pub mod assembler;
pub mod assistant_tools;
pub mod attempts;
pub mod catalog_cache;
#[cfg(feature = "wire-openai-chat-completions")]
pub mod chat;
pub mod compaction_config;
pub mod compaction_state;
mod composition;
pub mod context_section;
pub mod delivery;
pub mod embedding;
mod embedding_flow;
mod embedding_manager;
pub mod embedding_usage;
pub mod embedding_validation;
pub mod evidence;
pub mod finalization;
#[cfg(feature = "wire-gemini-interactions")]
pub mod gemini;
pub mod history;
pub mod image_retention;
pub mod interop;
mod journal;
pub mod js_glue;
pub mod ledger;
pub mod lifecycle;
mod loop_queue;
pub mod managed_team;
#[cfg(feature = "companion-mcp")]
pub mod mcp;
pub mod memory;
pub mod model_limits;
pub mod observation_keys;
pub mod output_schema;
pub mod projection;
pub mod registry_topology;
#[cfg(feature = "wire-responses")]
pub mod responses;
pub mod retry_stream;
mod run_engine;
pub use run_engine::{call_config_projection, history_admission, transport_attempt};

#[napi]
pub fn plan_team_close_default(facts: f64) -> u32 {
    ai_agent_sdk_core::run_engine::host_plan::team_close_default(facts)
}

#[napi]
pub fn deep_tool_schema() -> napi::Result<String> {
    ai_agent_sdk_core::run_engine::deep_tool_schema().map_err(binding_error)
}

#[napi]
pub fn user_input_tool_schema(interactive: bool) -> napi::Result<String> {
    ai_agent_sdk_core::run_engine::user_input_tool_schema(interactive).map_err(binding_error)
}
mod run_lifecycle;
pub mod rust_task;
#[cfg(feature = "companion-sandbox")]
pub mod sandbox;
pub mod session;
pub mod skill_activation;
pub mod skills;
pub mod synthesis;
pub mod team_policy;
pub mod team_settlement;
pub mod trace_index;
pub mod turn;
pub mod turn_config;
mod typed_array;
mod usage_event_buffer;

use napi::bindgen_prelude::Error;
use napi_derive::napi;

fn binding_error(error: impl std::fmt::Display) -> Error {
    js_glue::node::plain_error(&error.to_string())
}

/// Return the native ABI revision for an SDK package, or zero for an absent package.
/// Bump the matching package revision in scripts/rust-build/common.mts whenever its ABI changes.
#[napi(js_name = "nativeSdkAbi")]
pub fn native_sdk_abi(package: String) -> u32 {
    match package.as_str() {
        "core" => 1046,
        "protocol-responses" if cfg!(feature = "wire-responses") => 4,
        "protocol-openai-chat-completions" if cfg!(feature = "wire-openai-chat-completions") => 5,
        "protocol-anthropic-messages" if cfg!(feature = "wire-anthropic-messages") => 3,
        "protocol-gemini-interactions" if cfg!(feature = "wire-gemini-interactions") => 4,
        "a2a" if cfg!(feature = "companion-a2a") => 907,
        "mcp" if cfg!(feature = "companion-mcp") => 904,
        "sandbox" if cfg!(feature = "companion-sandbox") => 906,
        _ => 0,
    }
}

pub mod tool_registry;
mod tool_waits;
