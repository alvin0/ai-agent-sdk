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
pub mod context_section;
pub mod delivery;
pub mod embedding;
pub mod embedding_usage;
pub mod evidence;
pub mod finalization;
#[cfg(feature = "wire-gemini-interactions")]
pub mod gemini;
pub mod history;
pub mod image_retention;
pub mod interop;
pub mod ledger;
pub mod lifecycle;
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

use napi::bindgen_prelude::Error;
use napi_derive::napi;

fn binding_error(error: impl std::fmt::Display) -> Error {
    Error::from_reason(error.to_string())
}

/// Return the native ABI revision for an SDK package, or zero for an absent package.
/// Bump the matching package revision in scripts/rust-build/common.mts whenever its ABI changes.
#[napi(js_name = "nativeSdkAbi")]
pub fn native_sdk_abi(package: String) -> u32 {
    match package.as_str() {
        "core" => 6,
        "protocol-responses" if cfg!(feature = "wire-responses") => 2,
        "protocol-openai-chat-completions" if cfg!(feature = "wire-openai-chat-completions") => 2,
        "protocol-anthropic-messages" if cfg!(feature = "wire-anthropic-messages") => 1,
        "protocol-gemini-interactions" if cfg!(feature = "wire-gemini-interactions") => 2,
        "a2a" if cfg!(feature = "companion-a2a") => 1,
        "mcp" if cfg!(feature = "companion-mcp") => 1,
        "sandbox" if cfg!(feature = "companion-sandbox") => 1,
        _ => 0,
    }
}
