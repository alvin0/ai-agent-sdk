//! Portable agent lifecycle and policies. A host provides tools, model streams,
//! storage and I/O. The same crate is used directly by Rust hosts and by both
//! JavaScript bindings.
//!
//! ```
//! use ai_agent_sdk_core::run_engine::agent::{Definition, Moment, Session};
//!
//! let agent = Definition {
//!     id: "helper".into(), provider: "mock".into(), model: "m-1".into(),
//!     ..Definition::default()
//! };
//! let now = Moment { at: "2026-01-01T00:00:00Z".into(), elapsed_ms: 0.0 };
//! let session = Session::open(&agent, now)?;
//! assert!(session.history().is_empty());
//! # Ok::<(), ai_agent_sdk_core::run_engine::agent::Error>(())
//! ```

#![forbid(unsafe_code)]

#[cfg(feature = "companion-a2a")]
pub mod a2a;
pub mod accounting;
pub mod agent_definition;
pub mod agent_loop;
pub mod agent_mode;
pub mod agent_policy;
pub mod attempts;
pub mod catalog_cache;
pub mod code_mode;
pub mod compaction_config;
pub mod composition;
pub mod context_section;
#[cfg(feature = "decision")]
pub mod decision;
pub mod delivery;
pub mod embedding;
mod entry_snapshot;
pub mod execution;
pub mod history;
pub mod host;
pub mod http;
pub mod image_retention;
pub mod interop;
pub mod io;
mod js_json;
pub use js_json::graph::json_graph;
mod js_json_utf16;
mod js_text;
pub mod leaf;
pub mod lifecycle;
#[cfg(feature = "companion-mcp")]
pub mod mcp;
pub mod memory;
pub mod mode;
pub mod model;
pub mod model_limits;
pub mod node;
pub mod observability;
pub mod observation;
pub mod observation_keys;
pub mod permission;
pub mod protocol;
pub mod protocol_ids;
pub mod public_types;
pub mod registry_topology;
pub mod repetition;
pub mod retry_stream;
pub mod routing;
pub mod run_engine;
pub mod runtime;
#[cfg(feature = "companion-sandbox")]
pub mod sandbox;
pub mod scheduling;
pub mod session;
pub mod skill;
pub mod skill_activation;
pub mod skills;
pub mod team;
pub mod testkit;
pub mod tool;
pub mod tool_output;
pub mod trace_index;
pub mod turn_config;
#[cfg(any(
    feature = "decision",
    feature = "wire-responses",
    feature = "wire-openai-chat-completions",
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions"
))]
pub mod wire;

pub mod provider_anthropic;
pub mod provider_antigravity;
pub mod provider_codex;
pub mod provider_copilot;
mod provider_family;
pub mod provider_gemini;
pub mod provider_http;
pub mod provider_openai;
mod service_reply;

#[cfg(all(feature = "js-glue", not(sdk_has_js_glue)))]
compile_error!("The js-glue feature is only available in the ai-agent-sdk source repository.");

#[cfg(all(feature = "js-glue", sdk_has_js_glue))]
pub mod js_glue;
