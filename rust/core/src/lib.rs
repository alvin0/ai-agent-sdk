//! Portable agent lifecycle and policies. A host provides tools, model streams,
//! storage and I/O. The same crate is used directly by Rust hosts and by both
//! JavaScript bindings.

#![forbid(unsafe_code)]

#[cfg(feature = "companion-a2a")]
pub mod a2a;
pub mod accounting;
pub mod agent_mode;
pub mod attempts;
pub mod catalog_cache;
pub mod compaction_config;
pub mod context_section;
pub mod delivery;
pub mod embedding;
pub mod execution;
pub mod history;
pub mod host;
pub mod image_retention;
pub mod interop;
mod js_text;
pub mod lifecycle;
#[cfg(feature = "companion-mcp")]
pub mod mcp;
pub mod memory;
pub mod model_limits;
pub mod observation_keys;
pub mod permission;
pub mod protocol;
pub mod registry_topology;
pub mod repetition;
pub mod retry_stream;
pub mod routing;
#[cfg(feature = "companion-sandbox")]
pub mod sandbox;
pub mod scheduling;
pub mod session;
pub mod skill_activation;
pub mod skills;
pub mod tool_output;
pub mod trace_index;
pub mod turn_config;
#[cfg(any(
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub mod wire;
