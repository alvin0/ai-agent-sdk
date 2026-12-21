{
    #[path = "core_agent"]
    mod core_agent {
        use super::Registry;
        #[path = "../core_agent_shapes.rs"]
        mod shapes;

        macro_rules! ts_link {
            ($out:ident, $kind:ident [$([$($binding:tt)+]),*] $(from $path:literal)?) => {
                schema_export!(link $out $kind [$([$($binding)+]),*] $(from $path)?);
            };
        }

        mod contracts;
        mod forward_team_rust_progress_channel;
        mod forward_team_managed_report_text;
        mod forward_skill_catalog_equality;
        mod forward_loop_turn_config;
        mod forward_loop_request_retry;
        mod compactor_handle;
        mod event_buffer_handle;
        mod binding_pipeline_bindings;
        mod binding_team_wake;
        mod binding_team_remote;
        mod binding_team_message;
        mod binding_rust_model_surface_host;
        mod binding_rust_capability_host;
        mod binding_managed_options;
        mod binding_snapshot;
        mod binding_run_agent_input;
        mod binding_model_round_result_bindings;
        mod binding_model_round_request_bindings;
        mod capability_tables;
        mod forward_surface_compaction;
        mod forward_validation_content;
        mod forward_terminal;
        mod forward_support_errors;
        mod delegate_shape;
        mod receiver_shape;
        mod receiver_managed_settlements_host;
        mod receiver_managed_collaboration_host;
        mod receiver_agent_team;
        mod receiver_team_work;
        mod receiver_team_roster;
        mod receiver_managed;
        mod handles;
        mod skill_catalog;
        mod history_contracts;
        mod history_handle;
        mod turn_setup;
        mod values;
        mod entry_a2a;
        mod entry_context;
        mod entry_define;
        mod entry_history;
        mod entry_hooks;
        mod hook_contract;
        mod captured_values;
        mod entry_root;
        mod entry_loop_1;
        mod entry_loop_3;
        mod entry_loop_4;
        mod entry_loop_5;
        mod entry_loop_6;
        mod entry_loop_7;
        mod entry_loop_8;
        mod entry_loop_9;
        mod entry_memory;
        mod entry_mode;
        mod entry_skill;
        mod entry_team_1;
        mod entry_team_2;
        mod entry_tool_1;
        mod entry_tool_2;
        mod entry_trace;

        macro_rules! agent_registry {
            ($($path:literal => $emit:path),+ $(,)?) => {
                &[$((concat!("packages/core/src/agent/", $path), $emit)),+]
            };
        }

        pub(super) const OUTPUTS: Registry = agent_registry![
            "a2a/index.ts" => entry_a2a::a2a_index,
            "context/index.ts" => entry_context::context_index,
            "define/index.ts" => entry_define::define_index,
            "define/output-format.ts" => entry_define::define_output_format,
            "define/session-init.ts" => entry_define::define_session_init,
            "define/session-run-definition.ts" => entry_define::define_session_run_definition,
            "define/session/common.ts" => entry_define::define_session_common,
            "define/session/config.ts" => entry_define::define_session_config,
            "define/session/input-state.ts" => entry_define::define_session_input_state,
            "define/session/model-config.ts" => entry_define::define_session_model_config,
            "define/session/run-seal.ts" => entry_define::define_session_run_seal,
            "define/session/runtime-binding.ts" => entry_define::define_session_runtime_binding,
            "define/session/runtime-memory.ts" => entry_define::define_session_runtime_memory,
            "define/session/skills.ts" => entry_define::define_session_skills,
            "define/session/types.ts" => entry_define::define_session_types,
            "define/session/validation.ts" => entry_define::define_session_validation,
            "history/index.ts" => entry_history::history_index,
            "history/normalize-metadata.ts" => entry_history::history_normalize_metadata,
            "history/normalize.ts" => entry_history::history_normalize,
            "history/validation-events.ts" => entry_history::history_validation_events,
            "history/validation-primitives.ts" => entry_history::history_validation_primitives,
            "hooks/types.ts" => hook_contract::emit,
            "hooks/adapters.ts" => entry_hooks::hooks_adapters,
            "hooks/registry.ts" => entry_hooks::hooks_registry,
            "hooks/run.ts" => entry_hooks::hooks_run,
            "index.ts" => entry_root::index,
            "loop/events.ts" => entry_loop_1::loop_events,
            "loop/index.ts" => entry_loop_1::loop_index,
            "loop/program-support.ts" => entry_loop_1::loop_program_support,
            "loop/program.ts" => entry_loop_1::loop_program,
            "loop/queue.ts" => entry_loop_1::loop_queue,
            "loop/run-turn.ts" => entry_loop_1::loop_run_turn,
            "loop/schedule-output.ts" => entry_loop_1::loop_schedule_output,
            "loop/schedule.ts" => entry_loop_1::loop_schedule,
            "loop/tool-call-support.ts" => entry_loop_1::loop_tool_call_support,
            "loop/turn/budget-reminders.ts" => entry_loop_1::loop_turn_budget_reminders,
            "loop/turn/content.ts" => entry_loop_9::loop_turn_content,
            "loop/turn/context.ts" => entry_loop_7::loop_turn_context,
            "loop/turn/dispatch-scheduler.ts" => entry_loop_8::loop_turn_dispatch_scheduler,
            "loop/turn/exhaustion.ts" => entry_loop_8::loop_turn_exhaustion,
            "loop/turn/finalized-answer.ts" => entry_loop_7::loop_turn_finalized_answer,
            "loop/turn/finalize-window.ts" => entry_loop_3::loop_turn_finalize_window,
            "loop/turn/model-round-result.ts" => entry_loop_4::loop_turn_model_round_result,
            "loop/turn/model-round-stream.ts" => entry_loop_4::loop_turn_model_round_stream,
            "loop/turn/repeat-recovery.ts" => entry_loop_4::loop_turn_repeat_recovery,
            "loop/turn/round-commit.ts" => entry_loop_7::loop_turn_round_commit,
            "loop/turn/round-decision.ts" => entry_loop_5::loop_turn_round_decision,
            "loop/turn/terminal-answer.ts" => entry_loop_9::loop_turn_terminal_answer,
            "loop/turn/tool-budget-reminders.ts" => entry_loop_5::loop_turn_tool_budget_reminders,
            "loop/turn/tool-progress.ts" => entry_loop_8::loop_turn_tool_progress,
            "loop/turn/tool-warnings.ts" => entry_loop_7::loop_turn_tool_warnings,
            "loop/turn/work-step.ts" => entry_loop_6::loop_turn_work_step,
            "memory/compaction-prefix.ts" => entry_memory::memory_compaction_prefix,
            "memory/context-optimizer.ts" => entry_memory::memory_context_optimizer,
            "memory/index.ts" => entry_memory::memory_index,
            "memory/memory-capacity.ts" => entry_memory::memory_memory_capacity,
            "memory/memory-config-policy.ts" => entry_memory::memory_memory_config_policy,
            "mode/run-agent-answer.ts" => entry_mode::mode_run_agent_answer,
            "mode/run-agent-support.ts" => entry_mode::mode_run_agent_support,
            "mode/run-agent.ts" => entry_mode::mode_run_agent,
            "skill/catalog-discovery.ts" => entry_skill::skill_catalog_discovery,
            "skill/definition-policy.ts" => entry_skill::skill_definition_policy,
            "skill/validation-export.ts" => entry_skill::skill_validation_export,
            "team/managed-batch-spawn.ts" => entry_team_1::team_managed_batch_spawn,
            "team/managed-close-host.ts" => entry_team_1::team_managed_close_host,
            "team/managed-close.ts" => entry_team_1::team_managed_close,
            "team/managed-collaboration.ts" => entry_team_1::team_managed_collaboration,
            "team/managed-join.ts" => entry_team_1::team_managed_join,
            "team/managed-model-tools.ts" => entry_team_1::team_managed_model_tools,
            "team/managed-scheduling.ts" => entry_team_1::team_managed_scheduling,
            "team/managed-settlements.ts" => entry_team_1::team_managed_settlements,
            "team/managed-support.ts" => entry_team_1::team_managed_support,
            "team/managed-worker.ts" => entry_team_1::team_managed_worker,
            "team/managed-write-scopes.ts" => entry_team_2::team_managed_write_scopes,
            "team/team-policy.ts" => entry_team_2::team_team_policy,
            "team/team-result-tool.ts" => entry_team_2::team_team_result_tool,
            "team/team-wait-operation.ts" => entry_team_2::team_team_wait_operation,
            "tool/action-fusion.ts" => entry_tool_1::tool_action_fusion,
            "tool/capture.ts" => entry_tool_1::tool_capture,
            "tool/index.ts" => entry_tool_1::tool_index,
            "tool/json-error-offset.ts" => entry_tool_1::tool_json_error_offset,
            "tool/output-budget.ts" => entry_tool_1::tool_output_budget,
            "tool/pipeline-authorization.ts" => entry_tool_2::tool_pipeline_authorization,
            "tool/pipeline-execution.ts" => entry_tool_2::tool_pipeline_execution,
            "tool/pipeline.ts" => entry_tool_2::tool_pipeline,
            "trace/index.ts" => entry_trace::trace_index,
            "accounting/ledger.ts" => handles::ledger,
            "team/managed-collaboration-host.ts" => receiver_managed_collaboration_host::emit,
            "team/managed-settlements-host.ts" => receiver_managed_settlements_host::emit,
            "team/team.ts" => receiver_agent_team::emit,
            "team/managed-model-input.ts" => handles::model_input,
            "team/managed.ts" => receiver_managed::emit,
            "team/team-roster.ts" => receiver_team_roster::emit,
            "team/team-work.ts" => receiver_team_work::emit,
            "accounting/delivery/support-errors.ts" => forward_support_errors::emit,
            "accounting/delivery/terminal.ts" => forward_terminal::emit,
            "history/validation-content.ts" => forward_validation_content::emit,
            "memory/surface-compaction.ts" => forward_surface_compaction::emit,
            "loop/turn/model-round-request-bindings.ts" => binding_model_round_request_bindings::emit,
            "loop/turn/model-round-result-bindings.ts" => binding_model_round_result_bindings::emit,
            "mode/run-agent-input.ts" => binding_run_agent_input::emit,
            "skill/provider/snapshot.ts" => binding_snapshot::emit,
            "team/managed-options.ts" => binding_managed_options::emit,
            "team/rust-capability-host.ts" => binding_rust_capability_host::emit,
            "team/rust-model-surface-host.ts" => binding_rust_model_surface_host::emit,
            "team/team-message.ts" => binding_team_message::emit,
            "team/team-remote.ts" => binding_team_remote::emit,
            "team/team-wake.ts" => binding_team_wake::emit,
            "tool/pipeline-bindings.ts" => binding_pipeline_bindings::emit,
            "loop/request-retry.ts" => forward_loop_request_retry::emit,
            "loop/turn/config.ts" => forward_loop_turn_config::emit,
            "skill/catalog-equality.ts" => forward_skill_catalog_equality::emit,
            "team/managed-report-text.ts" => forward_team_managed_report_text::emit,
            "team/rust-progress-channel.ts" => forward_team_rust_progress_channel::emit,
            "accounting/config.ts" => values::accounting,
            "accounting/event-buffer.ts" => event_buffer_handle::emit,
            "memory/compaction-policy.ts" => captured_values::compaction,
            "memory/compaction.ts" => compactor_handle::emit,
            "tool/output-budget/memory-store.ts" => captured_values::spill_store,
            "accounting/index.ts" => contracts::accounting,
            "accounting/ledger-policy.ts" => contracts::ledger_policy,
            "history/history.ts" => history_handle::emit,
            "history/image-retention-storage.ts" => history_contracts::image_storage,
            "loop/control-text.ts" => values::control_text,
            "loop/schedule-host.ts" => contracts::schedule,
            "trace/trace.ts" => history_contracts::trace,
            "loop/turn/state.ts" => turn_setup::emit_state,
            "loop/turn/model-round-request.ts" => turn_setup::emit_request,
            "loop/turn/types.ts" => contracts::turn_types,
            "mode/control-tools.ts" => values::control_tools,
            "mode/index.ts" => contracts::mode,
            "skill/catalog.ts" => skill_catalog::emit,
            "skill/index.ts" => contracts::skill,
            "tool/config.ts" => values::tool_config,
            "tool/pipeline-contract.ts" => contracts::tool_pipeline,
        ];
    }
    core_agent::OUTPUTS
}
