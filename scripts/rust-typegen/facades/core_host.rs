use super::{Binding, DefaultValue, Generic, Module, Parameter, Registry, Signature, Type, link, named};
use crate::render::{Item, MemberFormat, Syntax, literal};
#[path = "core_host_shape.rs"]
mod shape;
use shape::*;

#[path = "core_host_context_hooks.rs"]
mod context_hooks;
use context_hooks::*;
#[path = "core_host_hook_lifecycle.rs"]
mod hook_lifecycle;
use hook_lifecycle::*;
#[path = "core_host_session_setup.rs"]
mod session_setup;
use session_setup::*;
#[path = "core_host_session_init.rs"]
mod session_init;
use session_init::*;
#[path = "core_host_session_options.rs"]
mod session_options;
use session_options::*;
#[path = "core_host_session_binding.rs"]
mod session_binding;
use session_binding::*;
#[path = "core_host_session_skills.rs"]
mod session_skills;
use session_skills::*;
#[path = "core_host_bus_compaction.rs"]
mod bus_compaction;
use bus_compaction::*;
#[path = "core_host_composition_round.rs"]
mod composition_round;
use composition_round::*;
#[path = "core_host_history_iterator.rs"]
mod history_iterator;
use history_iterator::*;
#[path = "core_host_json_memory.rs"]
mod json_memory;
use json_memory::*;
#[path = "core_host_message_waits.rs"]
mod message_waits;
use message_waits::*;
#[path = "core_host_skills_turn.rs"]
mod skills_turn;
use skills_turn::*;
#[path = "core_host_definition_bindings.rs"]
mod definition_bindings;
use definition_bindings::*;
#[path = "core_host_checkpoint_profile_bindings.rs"]
mod checkpoint_profile_bindings;
use checkpoint_profile_bindings::*;
#[path = "core_host_usage_lease_bindings.rs"]
mod usage_lease_bindings;
use usage_lease_bindings::*;
#[path = "core_host_model_session_bindings.rs"]
mod model_session_bindings;
use model_session_bindings::*;
#[path = "core_host_text_bindings.rs"]
mod text_bindings;
use text_bindings::*;
#[path = "core_host_session_support.rs"]
mod session_support;
use session_support::*;

#[path = "core_host_session_memory.rs"]
mod session_memory;
use session_memory::*;
#[path = "core_host_hook_scope.rs"]
mod hook_scope;
use hook_scope::*;

#[path = "core_host_tasks.rs"]
mod tasks;

#[path = "core_host_runtime.rs"]
mod runtime;

#[path = "core_host_class_shape.rs"]
mod class_shape;
use class_shape::{DriverClass, DriverMethod, ReceiverClass};
#[path = "core_host_session_handles.rs"]
mod session_handles;
use session_handles::rust_host_agent_session_input_state;
#[path = "core_host_ledger_handle.rs"]
mod ledger_handle;
use ledger_handle::rust_host_ledger_host;
#[path = "core_host_milestones.rs"]
mod milestones;
use milestones::rust_host_milestones;

#[path = "core_host_capture_hooks.rs"]
mod capture_hooks;
use capture_hooks::rust_host_agent_definition;
#[path = "core_host_delivery_hooks.rs"]
mod delivery_hooks;
use delivery_hooks::rust_host_composition_delivery;

#[path = "core_host_lazy_bridge.rs"]
mod lazy_bridge;

pub(super) const OUTPUTS: Registry = &[
    (
        "packages/core/src/internal/rust-host/agent-session-common.ts",
        rust_host_agent_session_common,
    ),
    (
        "packages/core/src/internal/rust-host/agent-hook-run.ts",
        rust_host_agent_hook_run,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-compaction.ts",
        rust_host_agent_session_compaction,
    ),
    (
        "packages/core/src/internal/rust-host/decision.ts",
        lazy_bridge::decision,
    ),
    (
        "packages/core/src/internal/rust-host/provider-http.ts",
        lazy_bridge::provider_http,
    ),
    (
        "packages/core/src/internal/rust-host/agent-definition.ts",
        rust_host_agent_definition,
    ),
    (
        "packages/core/src/internal/rust-host/composition-delivery.ts",
        rust_host_composition_delivery,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-input-state.ts",
        rust_host_agent_session_input_state,
    ),
    (
        "packages/core/src/internal/rust-host/ledger-host.ts",
        rust_host_ledger_host,
    ),
    (
        "packages/core/src/internal/rust-host/milestones.ts",
        rust_host_milestones,
    ),
    (
        "packages/core/src/internal/rust-host/http-adapter.ts",
        tasks::http_adapter,
    ),
    (
        "packages/core/src/internal/rust-host/agent-definition-task.ts",
        tasks::definition_task,
    ),
    (
        "packages/core/src/internal/rust-host/agent-hooks.ts",
        rust_host_agent_hooks,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-memory.ts",
        rust_host_agent_session_memory,
    ),
    (
        "packages/core/src/internal/rust-runtime/index.ts",
        runtime::runtime_index,
    ),
    ("packages/core/src/internal/rust-host/host.ts", runtime::host_effects),
    (
        "packages/core/src/internal/rust-host/agent-context.ts",
        rust_host_agent_context,
    ),
    (
        "packages/core/src/internal/rust-host/agent-hook-adapters.ts",
        rust_host_agent_hook_adapters,
    ),
    (
        "packages/core/src/internal/rust-host/agent-hook-lifecycle.ts",
        rust_host_agent_hook_lifecycle,
    ),
    (
        "packages/core/src/internal/rust-host/agent-run-options.ts",
        rust_host_agent_run_options,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-hooks.ts",
        rust_host_agent_session_hooks,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-init.ts",
        rust_host_agent_session_init,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-options.ts",
        rust_host_agent_session_options,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-run-seal.ts",
        rust_host_agent_session_run_seal,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-runtime-binding.ts",
        rust_host_agent_session_runtime_binding,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-runtime-compaction.ts",
        rust_host_agent_session_runtime_compaction,
    ),
    (
        "packages/core/src/internal/rust-host/agent-session-skills.ts",
        rust_host_agent_session_skills,
    ),
    (
        "packages/core/src/internal/rust-host/agent-trace.ts",
        rust_host_agent_trace,
    ),
    (
        "packages/core/src/internal/rust-host/bus-config.ts",
        rust_host_bus_config,
    ),
    (
        "packages/core/src/internal/rust-host/compaction-host.ts",
        rust_host_compaction_host,
    ),
    (
        "packages/core/src/internal/rust-host/composition-values.ts",
        rust_host_composition_values,
    ),
    (
        "packages/core/src/internal/rust-host/final-round.ts",
        rust_host_final_round,
    ),
    ("packages/core/src/internal/rust-host/index.ts", rust_host_index),
    (
        "packages/core/src/internal/rust-host/memory-records.ts",
        rust_host_memory_records,
    ),
    ("packages/core/src/internal/rust-host/message.ts", rust_host_message),
    (
        "packages/core/src/internal/rust-host/program-waits.ts",
        rust_host_program_waits,
    ),
    (
        "packages/core/src/internal/rust-host/skill-catalog.ts",
        rust_host_skill_catalog,
    ),
    ("packages/core/src/internal/rust-host/turn-hook.ts", rust_host_turn_hook),
    (
        "packages/core/src/internal/rust-runtime/agent-config.ts",
        rust_runtime_agent_config,
    ),
    (
        "packages/core/src/internal/rust-runtime/agent-definition.ts",
        rust_runtime_agent_definition,
    ),
    (
        "packages/core/src/internal/rust-runtime/delivery-checkpoint.ts",
        rust_runtime_delivery_checkpoint,
    ),
    (
        "packages/core/src/internal/rust-runtime/embedding-profile.ts",
        rust_runtime_embedding_profile,
    ),
    (
        "packages/core/src/internal/rust-runtime/embedding-usage.ts",
        rust_runtime_embedding_usage,
    ),
    (
        "packages/core/src/internal/rust-runtime/lease-state.ts",
        rust_runtime_lease_state,
    ),
    (
        "packages/core/src/internal/rust-runtime/model-policy.ts",
        rust_runtime_model_policy,
    ),
    (
        "packages/core/src/internal/rust-runtime/session.ts",
        rust_runtime_session,
    ),
    (
        "packages/core/src/internal/rust-runtime/text-policy.ts",
        rust_runtime_text_policy,
    ),
];
