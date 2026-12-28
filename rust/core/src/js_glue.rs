//! JavaScript host orchestration shared by the Node and WebAssembly bindings.

#[cfg(feature = "companion-a2a")]
mod a2a_executor;
mod adapter_defaults;
mod agent;
mod agent_trace;
mod api_key;
mod assembler;
mod assistant_ids;
mod attempt_stream;
mod attribution;
mod auth_cli;
mod auth_credential;
mod auth_file;
mod auth_loopback;
mod auth_node;
mod auth_oauth_environment;
mod auth_provider;
mod auth_store;
mod binding;
mod block_projection;
mod bounded_call;
mod bus;
mod bus_config;
mod bus_helpers;
mod bus_logger;
mod c1c_policy;
mod call_config;
mod callback;
mod caller_store;
mod capability;
mod capability_data;
mod code_mode_mcp;
mod code_mode_tool;
mod code_mode_usage;
mod compaction_checkpoint;
mod compaction_config;
mod compaction_errors;
mod compaction_state;
mod compaction_summary;
mod compaction_windows;
mod compactor;
mod composition;
mod composition_helpers;
mod construction_error;
mod context_estimator;
mod context_observations;
mod context_optimizer;
mod context_sections;
mod core_dispatch;
mod core_leaf;
mod core_surface;
#[cfg(feature = "decision")]
mod decision;
mod deep_freeze;
mod definition_host;
mod delegate;
mod descriptor_graph;
mod diagnostic_error;
mod dispatch_preparation;
mod embedding_facade;
mod embedding_validation;
mod engine_handles;
mod event_buffer;
mod evidence_reduce;
mod executor;
mod executor_codec;
mod failover;
mod handles;
mod history_host;
mod history_journal;
mod history_metadata;
mod history_validation;
mod hook_adapters;
mod hook_command;
mod hook_decision;
mod hook_http;
mod hook_registry;
mod hook_settings;
mod host_batch;
mod host_effects;
mod host_helpers;
mod http2_default;
mod http2_fetch;
mod http2_pool;
mod http2_request;
mod http2_response;
mod identity;
mod identity_error;
mod idle_timer;
mod image_host;
mod image_retention_options;
mod indexeddb;
mod indexeddb_support;
mod instance_glue;
mod instructions_node;
mod integration_evidence;
mod internal;
mod iterable;
mod journal;
mod leaf_effect;
mod ledger;
mod ledger_support;
mod ledger_usage;
#[cfg(feature = "companion-mcp")]
mod mcp;
mod mcp_node_server;
#[cfg(feature = "companion-mcp")]
mod mcp_server;
mod mcp_stdio_client;
mod mcp_stdio_transport;
mod memory_capacity;
mod memory_host;
mod memory_render;
mod message;
mod milestones;
mod model_call;
mod model_metadata;
mod model_registry;
mod model_stream;
mod node_observation;
mod node_observation_effects;
mod node_observation_recovery;
mod numeric_capabilities;
mod observation_companions;
mod observation_context;
mod observation_exporter;
mod observation_fetch;
mod observation_fetch_transport;
mod observation_lifecycle;
mod observation_port;
mod observation_projection;
mod otel_bridge;
mod otel_bridge_spans;
mod otel_lifecycle;
mod outstanding_input;
mod platform;
mod platform_adapter;
mod primitives;
mod privacy;
mod program_waits;
mod promise;
mod provider;
mod provider_activation;
mod quickjs;
mod registry_plugin;
mod registry_prepared;
mod registry_routes;
mod reply_packet;
mod report_budget;
mod request_facts;
mod resources;
mod retry_adapter;
mod retry_policy;
mod run_effects;
mod runtime_journal;
mod runtime_selection;
#[cfg(feature = "companion-sandbox")]
mod sandbox;
mod sdk_dispatch;
mod session;
mod session_hooks;
mod session_input;
mod session_memory;
mod session_seal;
mod session_skills;
mod settlement;
mod signal_race;
mod skill_catalog;
mod skill_catalog_discovery;
mod skill_catalog_entries;
mod skill_definition;
mod skill_filesystem;
mod skill_filesystem_provider;
mod skill_provider_definition;
mod skill_provider_snapshot;
mod skill_revision;
mod skill_tools;
mod stream_admission;
mod surface_compaction;
mod sync_policy;
mod task_iterator;
mod team_notices;
mod team_signals;
mod team_slot_store;
mod terminal;
mod testkit_copilot;
mod testkit_embedding;
mod testkit_embedding_suite;
mod testkit_generation;
mod testkit_report;
mod text_units;
mod tool_admission;
mod tool_flow;
mod tool_pairing;
mod tool_schema;
mod tool_timer;
mod turn_helpers;
mod turn_hook;
mod usage;
mod weak_registry;
mod weak_slots;

#[cfg(feature = "companion-a2a")]
pub use a2a_executor::{a2a_executor_bridge, a2a_link_bridge};
pub use agent::agent_bridge;
pub use binding::{
    Entry, EntryCache, Js, JsResult, KeyMap, NameTable, Pending, SharedKey, Type, WeakCallback, name_code,
};
pub use core_dispatch::core_glue;
pub use executor::{run_owned_task, run_task};
pub use executor_codec::{decode_task_completion_header, decode_task_completions};
#[cfg(feature = "companion-mcp")]
pub use mcp::mcp_bridge;
pub use provider::provider_bridge;
#[cfg(feature = "companion-sandbox")]
pub use sandbox::sandbox_bridge;
pub use sdk_dispatch::sdk_bridge;
pub use task_iterator::iterate_owned_task;

/// The value, or the number the SDK uses when the caller leaves it out.
fn number_or<J: Js>(js: J, value: J::Value, fallback: f64) -> J::Value {
    if js.is_undefined(&value) {
        js.number(fallback)
    } else {
        value
    }
}
