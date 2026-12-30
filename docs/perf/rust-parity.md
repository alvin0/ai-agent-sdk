# Rust SDK parity

<!-- Source digest ac631bcd4e4de6f876afe3dc1df8549d0bfca5e60ebce496752573c702e90905 -->

Generated from [features.json](../../rust/parity/features.json) by `node scripts/check-rust-parity.mjs --write`.
See [the completion criteria](../plans/rust-parity.md) and [remaining glue](../../rust/parity/glue.json).
Export keys name package directories and subpaths. Field keys append the owning type after a colon.
Space-separated keys share the exact list on their right. A new declaration always needs an explicit assignment.
The inventory includes native carriers, npm manifests and executables, and the private conformance testkit.
Glue module paths start at the crate’s src/js_glue directory. A class describes its main responsibility.
Partial rows may cite tests for the implemented subset. A binding row explains its JavaScript dependency.
Rust paths start at `ai_agent_sdk`. Test paths name the crate, integration target and test.

## Agents and sessions

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Define an agent and bind a session | partial | Agent, AgentBuilder, AgentBuilder::build, Agent::session, SessionBuilder, SessionBuilder::open | consumer/agent::create_and_validate, consumer/agent::run_on_tokio | Named definitions, display metadata, session identifiers and validation coverage differ. |
| Make a changed copy of a definition | missing |  |  | Rust builders cannot apply TypeScript definition overrides to an existing agent. |
| Send a message and get a reply | partial | Session, Response, Message, Role | consumer/agent::run_on_tokio, consumer/agent::parity | The Rust input accepts text. Typed heterogeneous agent input and source metadata remain open. |
| Run a single turn without retaining a session | partial | Session, Agent | consumer/agent::parity | No equivalent standalone runAgent or runTurn convenience API. |
| Stream and cancel a run | partial | Run, Run::next, Run::finish, Event, Cancel | consumer/agent::stream_is_pulled_and_can_be_abandoned, consumer/scenarios::cancel_during_text | Stream handles support cancellation. Bounded event queues, trace projections and all event variants need parity. |
| Save and resume a session | partial | SessionSnapshot, Session::snapshot, SessionBuilder::restore | consumer/snapshot::checkpoint_round_trip_uses_the_rebound_provider | Resume options and the full history, skills and team state need a shared recording. |
| Start, share and close a runtime | partial | runtime::Runtime, runtime::RuntimeBuilder, runtime::Runtime::close, runtime::CloseReport | consumer/usage_projection::observers_and_restored_history_keep_the_selected_providers_bill | Startup deadlines, default providers, resource ownership and shutdown diagnostics remain incomplete. |
| Classify failures and report safe details | partial | Error, RequestError | consumer/agent::create_and_validate | Complete error details, cause redaction and matching codes need coverage. |
| Manage deadlines and cancellation | partial | Cancel, Clock, Moment | consumer/resume::run_deadline_stops_tool, consumer/scenarios::cancel_before_dispatch | Application timers, abort races and teardown semantics need matching fixtures. |

## Context

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Append, project and trim conversation history | partial | Session::history, Message, SessionBuilder::history_limits, HistoryLimits, Session::history_entries, Session::history_surface, Session::history_generation, HistoryEntry, HistorySurfaceNode, HistorySequence, SurfaceOp, History, HistoryWrite, HistorySnapshot, History::append, History::from_snapshot, History::surface, History::messages, History::completed_prefix, SessionBuilder::open_with_history, Session::into_history, HistoryWrite::assistant, ToolResult, normalize_tool_pairing, HistoryEvent, SummaryRecord, EndRecord, HistoryWrite::new, History::restore_with_images, History::image_retention_policy, History::record_image_retention, ImageRetentionMetrics, project_history_surface, project_messages | consumer/ports::injectable_ports_and_history, consumer/history_limits::history_capacity_rejections_and_committed_surface_match_the_reference, consumer/history_transactions::atomic_replacement_and_restore_match_the_reference, consumer/history_transactions::rejected_batches_preserve_generation_and_next_sequence, consumer/history_prefix::a_partial_tool_group_stays_out_of_the_completed_prefix, consumer/attached::supplied_history_is_paired_only_for_the_model, consumer/metadata::all_checkpoint_events_survive_restore_and_separate_batches, consumer/metadata::invalid_metadata_rolls_back_the_whole_transaction, consumer/claims::event_ids_follow_journal_claim_order, consumer/metadata::admitted_timestamps_are_exact_canonical_dates, consumer/retained::configured_restore_keeps_request_and_persistence_counts_separate, consumer/retained::the_destination_byte_budget_applies_after_image_pruning, consumer/projection::sparse_projection_reuses_the_surface_replay_plan, consumer/visibility::earlier_hidden_targets_take_precedence_over_later_bad_events, consumer/selection::sparse_writes_keep_the_given_span_and_target_order, upgrade-history-limits, upgrade-history-transactions, upgrade-history-attached, upgrade-history-metadata, upgrade-history-claims, upgrade-history-retained, upgrade-history-projection, upgrade-history-visibility, upgrade-history-selection | The standalone journal and session are available. Passing a journal to direct turn and tool-only calls needs those entry points. |
| Compact session history on demand | done | Session::compact, Compacted, Compaction, AgentBuilder::compaction, SessionBuilder::compaction | consumer/snapshot::compacted_conversation_restores_the_checkpoint_and_retained_turns, consumer/compaction::manual_summary_uses_its_registered_route_and_generation_limits, consumer/compaction::summary_admission_counts_instructions_and_replay_together, consumer/compaction::runtime_override_uses_the_shorter_configured_summary_timeout, upgrade-summary-options, upgrade-compaction |  |
| Run a standalone context compactor | partial | SessionBuilder::context_compactor, ContextCompactor, ContextCompactor::compact_now, CompactionDecision, ContextCompactor::before_step, ContextCompactor::on_request_error, CompactionEvent, CompactionStep, CompactionStatus, COMPACTION_INSTRUCTION, select_compactable_prefix | consumer/standalone::pins_are_included_in_the_cost_and_summary_but_never_shadowed, consumer/standalone::an_unstarted_summary_never_mutates_the_journal, consumer/standalone::drop_and_timeout_return_the_journal_and_cancel_the_summary, consumer/standalone::a_post_hook_error_leaves_the_checkpoint_committed, consumer/pressure::pressure_cooldown_and_per_turn_overflow_retries_match_the_reference, consumer/pressure::failed_and_stalled_observers_do_not_undo_the_summary, upgrade-standalone-compactor, upgrade-standalone-pressure | Per-call changes to provider, model, output reserve, system and tools remain with request overrides. |
| Compact a session under pressure or after overflow | done | Compaction, CompactionTrigger, CompactionBackoff, AgentBuilder::compaction, SessionBuilder::compaction | consumer/maintenance::pressure_overflow_backoff_and_billing_match_the_reference, consumer/maintenance::context_overflow_without_a_declared_window_retries_on_each_protocol, consumer/maintenance::interrupted_summary_retains_billed_progress_and_releases_its_provider, consumer/maintenance::a_shortened_prefix_does_not_hide_messages_of_the_current_turn, upgrade-maintenance, upgrade-compaction |  |
| Classify a context-window error from provider text | done | is_context_window_exceeded_error, CONTEXT_WINDOW_EXCEEDED_CODE | consumer/maintenance::context_overflow_without_a_declared_window_retries_on_each_protocol, consumer/estimates::overflow_text_and_code_match_the_public_predicate, upgrade-context-estimates |  |
| Optimize retained context and milestones | missing |  |  | Expose archive, request and milestone policies and a typed optimizer. |
| Retain, page and search tool output | done | spill::MemorySpillStore, spill::MemorySpillStoreLimits, spill::SpillStore, spill::preview_for_spill | consumer/spill_store::unicode_pages_and_ecmascript_search_match_the_reference, consumer/spill_store::invalid_pattern_errors_match_the_reference, consumer/spill_store::oldest_first_eviction_and_soft_character_limit, consumer/spill_store::search_counts_utf16_units_and_keeps_the_final_empty_line, upgrade-spill-store |  |
| Store and retrieve oversized tool results | done | SessionBuilder, spill::SpillStore, spill::read_spill_tool, spill::ReadSpillTool, spill::ReadSpillTool::page_size, spill::SPILL_TOOL_NAME | consumer/spill_flow::save_retrieve_and_fallback_match_the_reference, consumer/spill_flow::reader_is_reserved_and_can_be_mounted_independently, consumer/spill_flow::the_run_deadline_releases_a_pending_search, consumer/spill_deadline::both_run_and_runtime_end_during_a_single_match, upgrade-spill-flow, upgrade-spill-store |  |
| Retain or replace old images | done | SessionBuilder::image_retention, Session::image_retention_stats, ImageRetention, ImagePersistence, ImageRetentionInfo, ImageRetentionSnapshot, Image, ImageSource, ImageDetail, Chunk::image, DEFAULT_IMAGE_RETENTION_PLACEHOLDER, MAX_IMAGE_RETENTION_KEEP_LATEST, MAX_IMAGE_RETENTION_PLACEHOLDER_CHARS | consumer/image_retention::persisted_and_projected_retention_match_across_restore, consumer/image_retention::a_window_above_the_public_maximum_is_refused_at_open, upgrade-image-retention |  |
| Estimate context and truncate text | done | estimate_context_tokens, estimate_message_tokens, estimate_embedding_tokens, estimate_text_tokens, estimate_text_block_tokens, truncate_middle_to_tokens, TruncatedText | consumer/estimates::counts_and_middle_cuts_follow_the_same_units_as_the_reference, upgrade-context-estimates |  |

## Observation and recovery

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Reduce model evidence | done | EvidenceReducer, EvidenceModelLimits, EvidenceInput, EvidenceLine, EvidenceStatus, ProposedEvidence, EvidenceReduction, EvidenceRequest, EvidenceReason, diagnostic_line_numbers, reduce_evidence, IntegrationOperation, IntegrationStatus, InvalidIntegrationEvidence, OperationEvidence, IntegrationOperation::start, IntegrationOperation::terminal, OperationEvidence::outcome | consumer/evidence::an_unverified_reduction_returns_the_original_log, consumer/evidence::evidence_protocol_and_request_limits_match_the_reference, consumer/evidence::verifier_distinguishes_invalid_lines_from_failure_and_cancellation, consumer/integration::metadata_and_attempt_bounds_match_the_public_logger, upgrade-optimizer-evidence, upgrade-integration-evidence |  |
| Observe calls and traces | partial | runtime::Observer, runtime::ObservationEvent, runtime::CallSpan | consumer/usage_projection::observers_and_restored_history_keep_the_selected_providers_bill | Full tracing, resource attributes, projection and processor APIs remain open. |
| Queue, deliver and flush observations | partial | runtime::Runtime::lost_observations |  | No pluggable exporter with queue, overflow, flush and shutdown parity. |
| Export observations by HTTP | missing |  |  | No public HTTP delivery adapter. |
| Export OpenTelemetry spans | missing |  |  | No Rust OpenTelemetry bridge. |
| Write and recover a journal | missing |  |  | Journal storage, repair, cursor and recovery are unavailable from the public crate. |
| Control content capture and redaction | missing |  |  | Missing public capture policy, redaction and safe diagnostic transformations. |
| Log calls and capture diagnostics | missing |  |  | No configurable logger and diagnostic snapshots with bounded storage. |

## Request and content

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Supply a custom streaming model | partial | Model, ModelRequest, ModelStream, Chunk, Finish, ReplayState, ReplayBlock, ReasoningKind, ReasoningBlock, Message::replay_state | consumer/agent::run_on_tokio, consumer/correlation::session_identity_survives_streaming_and_restore, consumer/correlation::worker_and_lead_identities_are_distinct, consumer/replay::gemini_replays_signed_thought_before_tool_and_after_restore, consumer/replay::chat_replays_reasoning_only_in_the_current_turn, consumer/reasoning::envelope_alignment_and_streamed_reasoning_match_the_binding, consumer/finishes::direct_run_settles_normally, consumer/finishes::lead_and_worker_settle_normally, consumer/finishes::session_summary_commits, consumer/finishes::standalone_summary_commits, upgrade-history-attached, upgrade-model-replay, upgrade-model-chat-replay, upgrade-model-reasoning, upgrade-model-finishes | Full adapter configuration, preparation, middleware and stream chunk vocabulary remain open. |
| Construct and assemble message blocks | partial | Message, ContentBlock, Chunk, ReasoningBlock, ReasoningKind, ReplayState, ReplayBlock, Message::replay_state | consumer/agent::parity, consumer/attached::supplied_history_is_paired_only_for_the_model, consumer/reasoning::envelope_alignment_and_streamed_reasoning_match_the_binding, consumer/replay::gemini_replays_signed_thought_before_tool_and_after_restore, upgrade-history-attached, upgrade-model-reasoning, upgrade-model-replay | Message constructors, metadata, citations and assembly options lack complete coverage. |
| Set reasoning effort and inspect reasoning | partial | AgentBuilder::effort, ModelRequest, ReasoningKind, ReasoningBlock, runtime::http::HttpModel::resolve_model, runtime::http::Reasoning | consumer/generation::effort_limit_override_and_finish_reason_match_typescript, consumer/generation::chat_generation, consumer/generation::anthropic_generation, consumer/generation::gemini_generation, consumer/generation::named_chat_generation, consumer/generation::copilot_chat_generation, consumer/generation::invalid_generation_options_fail_before_the_model, consumer/generation::run_reserve_triggers_pressure_without_leaking_into_summaries, consumer/reasoning::envelope_alignment_and_streamed_reasoning_match_the_binding, consumer/providers::named_providers_match_typescript, upgrade-http-generation, upgrade-generation-pressure, upgrade-model-reasoning, upgrade-named-providers | Dropping effort on a per-invocation model switch requires the model override API. |
| Set a maximum output token count | done | AgentBuilder::max_tokens, Run::with_max_tokens, ModelRequest, EndReason::kind | consumer/generation::effort_limit_override_and_finish_reason_match_typescript, consumer/generation::chat_generation, consumer/generation::anthropic_generation, consumer/generation::gemini_generation, consumer/generation::named_chat_generation, consumer/generation::copilot_chat_generation, consumer/generation::invalid_generation_options_fail_before_the_model, consumer/generation::run_reserve_triggers_pressure_without_leaking_into_summaries, consumer/provider_limits::named_model_defaults_and_constraints_match_typescript, upgrade-http-generation, upgrade-generation-pressure, upgrade-http-provider-limits |  |
| Declare the session context window | done | AgentBuilder::context_window, SessionBuilder::context_window | consumer/compaction::invalid_compaction_settings_are_rejected_before_opening_the_model, consumer/maintenance::pressure_uses_the_window_and_releases_a_timed_out_summary, upgrade-caller-pressure, upgrade-maintenance |  |
| Apply provider context defaults and overrides | done | runtime::http::ContextPolicies::resolve, runtime::http::ModelContextPolicy, runtime::http::CatalogModel, runtime::http::ContextWindow, runtime::http::PricingWarning, runtime::http::ProviderConfig::resolve_model, AgentBuilder::context_window, ModelRequest | consumer/windows::resolve_technical_and_pricing_limits_without_losing_their_priority, consumer/provider_limits::named_model_defaults_and_constraints_match_typescript, upgrade-http-windows, upgrade-http-provider-limits |  |
| Force or restrict model tool selection | partial | ToolChoice |  | Wire tool choice through the public builder and invocation options. |
| Request and validate structured output | partial | OutputFormat |  | No agent or invocation schema, validation callback or typed result path. |
| Supply images and choose a projection policy | partial | ContentBlock |  | User message attachments and projection options cannot be supplied to a run. |
| Supply documents and choose a projection policy | missing |  |  | The text entry point cannot receive documents or select a fallback. |
| Declare supported input modalities | missing |  |  | Provider and agent modality controls are unavailable. |
| Configure provider-native tools | missing |  |  | Missing web search, image generation and native tool-call support on the agent. |
| Forward provider-specific request options | missing |  |  | Expose typed per-provider settings for agent and call scopes. |
| Override the model for one run | missing |  |  | No per-invocation model override. |

## Budgets and accounting

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Bound execution and choose exhaustion behavior | partial | Budget, Limits, AgentBuilder::limits, SessionBuilder::limits | consumer/scenarios::forced_final_step, consumer/scenarios::call_budget | Finalize policy, reserves, stream limits and most independent deadlines remain unavailable. |
| Bound the number of model steps | partial | Limits, AgentBuilder::max_steps | consumer/scenarios::multiple_steps | Add a shared fixture for exhaustion at the configured boundary. |
| Enforce a token budget on cached requests | done | Usage, Limits | consumer/http_usage::http_usage_matches_typescript, consumer/scenarios::token_budget, upgrade-http-usage |  |
| Keep reported, partial and retried provider usage | done | Usage, AttemptUsage, Coverage, Report | consumer/http_usage::http_usage_matches_typescript, consumer/http_attempts::broken_retried_and_timed_out_bills, upgrade-http-usage, upgrade-http-attempts |  |
| Configure estimation for unreported usage | missing |  |  | The Rust API lacks a caller-supplied estimator and policy options. |
| Inspect a run report and cumulative usage | partial | Report, Session::last_report, runtime::Runtime::usage, runtime::RuntimeUsage | consumer/usage_projection::observers_and_restored_history_keep_the_selected_providers_bill | Report limits, operation counts and delivery records lack complete public coverage. |
| Detect repeated calls, cycles and consecutive errors | missing |  |  | Expose warning thresholds, loop policies and recovery decisions. |
| Inspect and validate arbitrary token counters | partial | Usage |  | Expose the standalone addition, validation, selection and coverage helpers. |

## Tools and callbacks

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Define, validate and execute tools | partial | Tool, ToolSchema, ToolContext, FunctionTool, ToolResult | consumer/agent::parity | Schema variants, direct dispatch helpers and execution modes remain incomplete. |
| Run parallel and exclusive tool groups | partial | ToolMode, Limits | consumer/scenarios::concurrent_and_exclusive | Need matching fixtures for concurrency bounds and grouped failure. |
| Limit and render tool results | partial | ToolResult, FunctionTool::max_output_tokens, ToolBudget | consumer/spill_flow::save_retrieve_and_fallback_match_the_reference, upgrade-spill-flow | Per-tool result limits and store fallback are available. Turn-wide limits, overflow overrides and error rendering remain. |
| Register dynamic tools and sources | partial | FunctionTool |  | Only static tools are public. Add catalog snapshots, filtering and sources. |
| Use an execution backend or operation store | missing |  |  | No typed backend, claim and replay surface. |
| Invoke step and batch hooks | partial | BeforeStep, StepAction | consumer/agent::callbacks_follow_the_shared_interceptor_and_broker_order, upgrade-rust-callbacks | Before-step and after-batch callbacks exist. Remaining turn hooks and timeout policy need parity. |
| Register lifecycle events and matchers | missing |  |  | Lifecycle registration, ordering, scoped matching and failure policies are absent. |
| Intercept and rewrite tool arguments | partial | ToolReview, ToolDecision | consumer/agent::callbacks_follow_the_shared_interceptor_and_broker_order, upgrade-rust-callbacks | The single review callback lacks the full chain and post-tool decisions. |
| Ask an application to allow or deny a tool | done | Approval, ApprovalAnswer | consumer/agent::callbacks_follow_the_shared_interceptor_and_broker_order, consumer/agent::missing_approver_and_invalid_rewrite_never_execute_the_body, upgrade-rust-callbacks |  |
| Remember approval decisions | missing |  |  | Missing approval state store, decision scope and persistence. |
| Ask the user a question | missing |  |  | No typed input broker, response, deadline or nested question path. |
| Execute command hooks | missing |  |  | No public command hook adapter. |
| Execute HTTP hooks | missing |  |  | No public HTTP hook adapter. |
| Load hooks from settings files | missing |  |  | Missing settings loader, diagnostics and validation options. |
| Create interactive and fixed approval brokers | partial | Approval |  | Built-in broker factories, callbacks, request identity and pending state are missing. |

## Knowledge and memory

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Capture and inject task memory | partial | MemorySnapshot, AgentBuilder::memory | consumer/snapshot::two_sessions_share_the_revision_and_the_persisted_task_memory | Only enablement is exposed. Seeds, item limits, capture and retrieval need parity. |
| Share memory through a revisioned store | partial | MemoryStore, StoreOptions, StoredMemory, MemoryWrite | consumer/snapshot::two_sessions_share_the_revision_and_the_persisted_task_memory, consumer/snapshot::expired_load_never_acquires_a_write_revision | Add store definitions, scope selection and a shared recording. |
| Resolve additional instructions and context sections | missing |  |  | Missing named context sections, dynamic resolvers, scope and per-run additions. |
| Discover project instructions from disk | missing |  |  | Missing directory traversal, byte limits and load diagnostics. |
| Define, discover and activate skills | missing |  |  | Missing public definitions, catalog, search, resources and activation options. |
| Load skills from files | missing |  |  | No public filesystem skill provider. |

## Modes and teams

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Run in deep or human-in-the-loop mode | missing |  |  | Public agent mode, final-answer control, completion markers and action fusion remain open. |
| Control intermediate commentary | missing |  |  | The Rust builder cannot configure commentary. |
| Build a team of named agents | partial | Team, TeamBuilder, team::Task, team::Worker | consumer/team::parallel_mail_and_failure, upgrade-managed-rust | A single worker template is supported. Heterogeneous definitions, identities and role configuration remain open. |
| Delegate work from the lead | partial | Team, team::Task, team::Worker | consumer/delegation::delegates_with_a_mock_model, consumer/delegation::delegates_over_loopback_http, upgrade-managed-tools | Automatic delegation works for a template. Strategies, roles and tool inheritance remain incomplete. |
| Send messages and wait for workers | partial | Team::worker, team::Delivery, team::Worker::result | consumer/team::parallel_mail_and_failure, consumer/team::lead_runs_through_a_parked_wait, upgrade-managed-rust | Missing mailbox bounds, overflow selection and public message history. |
| Close workers and cancel the lead | partial | Team::close, Team::close_worker, team::TeamError | consumer/team::lead_cancels_while_waiting, consumer/team::closes_with_outstanding_work, upgrade-managed-rust | Disposal time limits and close diagnostics need public controls. |
| Inspect per-worker and total usage | partial | Team::usage, Team::total_usage, team::MemberUsage, team::TeamUsage | consumer/delegation::delegates_over_loopback_http, consumer/team_maintenance::members_recover_under_pressure_and_after_overflow, consumer/team_maintenance::closing_joins_the_summary_stream_and_bills_progress, upgrade-managed-tools, upgrade-team-maintenance | Calls and usage include member summaries. Settlement and retained member reporting still need the full TypeScript record. |
| Coordinate work on a shared task board | missing |  |  | Missing task claims, collaborative updates and board views. |
| Share memory and notes across workers | missing |  |  | No public team memory channel. |
| Observe progress and wake order | missing |  |  | Team progress streams, snapshots and timeline callbacks are missing. |
| Link remote peers to a team | missing |  |  | No public Rust peer transport or linking API. |

## Providers and transport

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Register providers and discover models | partial | runtime::Runtime, runtime::RuntimeBuilder, runtime::ModelRegistry, runtime::AdapterRegistration, runtime::ProviderInfo, runtime::Subscription | consumer/http::standalone_http_round_trip, consumer/provider_registry::atomic_replacement_and_disposal_match_typescript, consumer/provider_registry::new_sessions_see_live_providers_and_open_sessions_keep_their_model, upgrade-provider-routing | Live aliases support atomic replacement and notifications. Add plugin lifecycle, catalog discovery, refresh and limits. |
| Resolve and refresh credentials | partial | runtime::http::HttpModel, runtime::CredentialSource, runtime::Credentials, runtime::AccessToken, login::LoginFile | consumer/http::standalone_http_round_trip, consumer/credentials::refresh_and_replay_match_typescript, consumer/credentials::cancelled_waiter_and_invalidation_preserve_the_shared_exchange, consumer/credentials::joined_callers_receive_the_same_failure_then_retry_together, consumer/credentials::never_cache_or_serve_an_expired_token, consumer/login_files::another_process_cannot_commit_a_stale_refresh, upgrade-credential-source, upgrade-credential-cache, upgrade-login-files | Add environment credential schemes and provider-specific login and refresh. Revisioned file access is covered. |
| Connect a model over HTTP | partial | runtime::http::HttpModel, runtime::http::ModelProtocol | consumer/http::standalone_http_round_trip, consumer/http_usage::http_usage_matches_typescript, upgrade-http-usage | Missing connection defaults, custom headers, body overrides, dialects and transport extension points. |
| Decode bounded event streams | partial | runtime::http::SseLimits, runtime::http::HttpModel::with_stream_limits | consumer/http_attempts::broken_retried_and_timed_out_bills, upgrade-http-attempts | The independent backpressure fixture uses hidden paths. Public streaming coverage and standalone SSE parsing remain open. |
| Retry failed calls with backoff | partial | runtime::RetryPolicy, runtime::RetryModel, runtime::RetryAttempt, runtime::http::Retry, runtime::http::HttpModel::with_retry, RequestError, RetryDecision | consumer/retry_policy::retry_traces_match_typescript, consumer/http_attempts::broken_retried_and_timed_out_bills, upgrade-http-attempts, upgrade-retry-policy-model | Reusable policies and bounded reasoning prefix replay are available. Add request-level hook integration. |
| Fail over before committing output | partial | runtime::RuntimeBuilder, runtime::Runtime, runtime::FailoverPolicy, runtime::FailoverEvent | consumer/failover_policy::callbacks_and_cooldown_match_typescript, consumer/failover_replay::only_the_original_member_sees_its_replay, consumer/failover_policy::configured_groups_require_distinct_ids, consumer/failover::precommit_transport_failure, consumer/failover::visible_output_prevents_a_second_charge, consumer/failover::second_session_skips_the_cooling_model, upgrade-runtime-failover, upgrade-provider-routing | Custom predicates, cooldown and notifications are supported. Add plugin discovery and default model handling. |
| Implement a custom wire protocol | missing |  |  | No public codec interface for constructing or plugging in a new protocol. |
| Use the Responses protocol | partial | runtime::http::ModelProtocol, runtime::http::HttpModel | consumer/http_usage::http_usage_matches_typescript, upgrade-http-usage | Add independent request, event, compatibility and error coverage. |
| Use Chat Completions | partial | runtime::http::ModelProtocol, runtime::http::HttpModel | consumer/http::standalone_http_round_trip, consumer/http_usage::http_usage_matches_typescript, upgrade-http-usage | Dialect settings, multimodal options and request parity remain open. |
| Use Anthropic Messages | partial | runtime::http::ModelProtocol, runtime::http::HttpModel | consumer/http_usage::http_usage_matches_typescript, upgrade-http-usage | Missing protocol configuration and independent content and tool fixtures. |
| Use Gemini Interactions | partial | runtime::http::ModelProtocol, runtime::http::HttpModel | consumer/http_usage::http_usage_matches_typescript, upgrade-http-usage | Missing protocol configuration and independent content and tool fixtures. |
| Configure OpenAI as a named provider | partial | runtime::http::OpenAi, runtime::http::OpenAiChat, runtime::http::ProviderConfig, runtime::http::CatalogModel, runtime::http::HttpModel::catalog, runtime::http::HttpModel::resolve_model | consumer/providers::named_providers_match_typescript, consumer/providers::concurrent_refusals_do_not_replay, consumer/providers::header_and_endpoint_refusals_match_typescript, upgrade-named-providers | Add route aliases, complete dialect overrides, transforms, discovery and runtime plugin defaults. Support mixed Responses and Chat catalogs. |
| Configure Anthropic as a named provider | partial | runtime::http::Anthropic, runtime::http::ProviderConfig, runtime::http::CatalogModel, runtime::http::HttpModel::catalog, runtime::http::HttpModel::resolve_model | consumer/providers::named_providers_match_typescript, consumer/providers::concurrent_refusals_do_not_replay, upgrade-named-providers | Add route aliases, complete dialect overrides, transforms, discovery and runtime plugin defaults. |
| Configure Gemini as a named provider | partial | runtime::http::Gemini, runtime::http::ProviderConfig, runtime::http::CatalogModel, runtime::http::HttpModel::catalog, runtime::http::HttpModel::resolve_model | consumer/providers::named_providers_match_typescript, consumer/providers::concurrent_refusals_do_not_replay, upgrade-named-providers | Add route aliases, complete dialect overrides, transforms, discovery and runtime plugin defaults. |
| Configure the Typesafe provider | partial | decision::Typesafe, decision::TypesafeOptions, decision::Decision, decision::Question, decision::Answer, decision::Evaluation | consumer/typesafe::decisions_and_attempts_match_typescript, consumer/typesafe::dropping_an_evaluation_closes_the_connection, upgrade-typesafe-provider | Direct evaluation and typed evidence are available. Add decision runtime registration and retry policies. |
| Use Codex with a stored login | partial | login::LoginFile, login::CodexFile, login::CodexLogin, login::BrowserLogin, login::CodexLogin::tokens, login::CodexLogin::refresh, runtime::http::Codex, runtime::http::HttpModel::codex, login::LoginRecord, login::LoginError | consumer/login_settings::bad_settings_match_typescript, consumer/codex_provider::codex_provider_matches_typescript, consumer/codex_refresh::automatic_and_forced_refresh_match_typescript, consumer/codex_refresh::invalid_and_refused_grants_preserve_the_login, consumer/codex_refresh::only_adopt_a_competing_grant_from_the_same_login, consumer/codex_refresh::legacy_grant_receives_a_portable_login_id, consumer/codex_flows::device_login_matches_typescript, consumer/codex_flows::browser_login_matches_typescript, consumer/login_files::login_files_match_typescript, consumer/login_files::rust_rotations_are_readable_by_typescript, consumer/login_files::paths_are_selected_without_opening_a_store, consumer/login_files::invalid_grants_are_not_overwritten, consumer/login_files::another_process_cannot_commit_a_stale_refresh, upgrade-login-settings, upgrade-login-files, upgrade-codex-flows, upgrade-codex-refresh, upgrade-codex-provider | Add usage and image calls, live model discovery and media-type compatibility for official endpoints. |
| Use Copilot with a stored login | partial | login::LoginFile, login::CopilotFile, runtime::http::Copilot, runtime::http::CopilotModel, runtime::http::CopilotRouter, login::CopilotTokens, login::CopilotToken, login::CopilotLogin, login::CopilotTimer, login::LoginRecord, login::LoginError | consumer/login_settings::bad_settings_match_typescript, consumer/copilot_provider::copilot_provider_matches_typescript, consumer/copilot_tokens::exchange_and_cache_match_typescript, consumer/copilot_login::device_authorization_matches_typescript, consumer/login_files::login_files_match_typescript, consumer/login_files::rust_rotations_are_readable_by_typescript, consumer/login_files::paths_are_selected_without_opening_a_store, upgrade-login-settings, upgrade-login-files, upgrade-copilot-login, upgrade-copilot-exchange, upgrade-copilot-provider | Login, exchange and both generation protocols are available. Add remote catalog discovery and remaining dialect options. |
| Use Antigravity with a stored login | partial | login::LoginFile, login::AntigravityFile, runtime::http::Antigravity, runtime::http::HttpModel::antigravity, runtime::http::HttpModel, login::AntigravityLogin, login::AntigravityOptions, login::AntigravityIdentity, login::LoginRecord, login::LoginError | consumer/antigravity_replay::signed_replay_and_session_match_typescript, consumer/antigravity_provider::cloud_code_matches_typescript, consumer/antigravity_login::login_and_renewal_match_typescript, consumer/antigravity_login::invalid_browser_settings_match_typescript, consumer/login_files::login_files_match_typescript, consumer/login_files::rust_rotations_are_readable_by_typescript, consumer/login_files::paths_are_selected_without_opening_a_store, upgrade-login-files, upgrade-antigravity-settings, upgrade-antigravity-login, upgrade-antigravity-provider, upgrade-antigravity-replay | Cloud Code generation retains session identity and signed replay through restore. Add live model discovery. |
| Configure reusable HTTP/2 connections | partial | http2::Http2Client, http2::Http2Settings, http2::Http2Response, http2::Http2Client::send, runtime::http::HttpModel | consumer/http2::reuse_after_error_matches_typescript, consumer/http2::validate_timeouts_before_connecting, consumer/http2::named_provider_uses_the_configured_pool, upgrade-http-pool, upgrade-named-providers | Reusable pools and timeouts work. Explicit stream caps, custom roots and origin fallback caching remain open. |
| Set application identity and attribution headers | done | AppIdentity, AppIdentity::user_agent, AppIdentity::attribution_headers | consumer/identity::application_headers_match_typescript, upgrade-http-pool |  |

## Embeddings

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Embed one or many inputs | partial | embedding::EmbeddingModel, embedding::EmbeddingProvider, embedding::Embedding, embedding::EmbeddingMany | consumer/embedding_billing::cache_invalidation_and_usage_match_typescript, consumer/embedding_billing::cache_hits_prepare_credentials_without_sending_or_billing, upgrade-embedding-billing | Add mixed-part inputs, custom token estimation and adapter plugin registration. |
| Cache embedding results | done | embedding::EmbeddingCache, embedding::CacheEntry, embedding::EmbeddingProfile, embedding::EmbeddingBuilder | consumer/embedding_billing::cache_hits_prepare_credentials_without_sending_or_billing, consumer/embedding_billing::cache_invalidation_and_usage_match_typescript, upgrade-embedding-billing |  |
| Bill embedding batches | done | embedding::Usage, embedding::Counters, embedding::Counters::validate, embedding::UsageValidation, embedding::Coverage, embedding::CounterKey | consumer/embedding_billing::cache_hits_prepare_credentials_without_sending_or_billing, consumer/embedding_billing::cache_invalidation_and_usage_match_typescript, consumer/embedding_billing::counter_presence_and_validation_match_typescript, upgrade-embedding-billing |  |
| Call an embedding provider over HTTP | partial | embedding::HttpEmbedding, embedding::EmbeddingEndpoint, embedding::EmbeddingSpec, embedding::HttpReply | consumer/embedding_http::batches_match_the_typescript_adapters, consumer/embedding_http::runtime_reorders_http_vectors_and_accounts_once, consumer/embedding_billing::cache_hits_prepare_credentials_without_sending_or_billing, upgrade-embedding-http, upgrade-embedding-billing | OpenAI and Gemini support direct batches and engine dispatch. Add catalog discovery, plugin routing and request logs. |

## Protocols

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Connect to an MCP server over HTTP | missing |  |  | Internal protocol support needs a typed public client and independent HTTP tests. |
| Use MCP over standard input and output | missing |  |  | No public subprocess transport. |
| Serve MCP tools and notifications | missing |  |  | Missing public MCP server and transport-neutral handler. |
| Authenticate MCP calls and renew access | missing |  |  | Missing bearer and OAuth callbacks, session handling and public options. |
| Connect an A2A peer and send work | missing |  |  | Client, remote discovery and agent linking require public Rust APIs. |
| Serve A2A tasks and agent cards | missing |  |  | Missing public server, execution event bus and task storage. |

## Execution and extensions

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Apply confinement, file and network policy | missing |  |  | Sandbox features exist internally without an independent typed public contract. |
| Choose a sandbox backend and run locally | missing |  |  | Expose backend discovery, platform selection, execution and supervision. |
| Approve a sandbox escalation | missing |  |  | Missing scoped grants, consumption and escalation checks. |
| Execute code and nested programs | missing |  |  | No public execution bridge, nested tool host, grants or limits. |
| Run code with QuickJS | missing |  |  | Missing equivalent local executor and supervision API. |
| Evaluate constrained decisions | missing |  |  | No typed decision provider, evaluation, gate or score validation. |
| Test a provider implementation | missing |  |  | No public provider-author conformance runner. |

## JavaScript host

| Capability | State | Rust API | Tests and comparisons | Open |
|---|---|---|---|---|
| Load native modules and package metadata | binding |  |  | Module resolution, binary carriers, package manifests and SDK version constants describe the npm binding. |
| Preserve JavaScript values and identity | binding |  |  | JavaScript brands, object freezing and host promise identity apply to objects of the binding. |
| Store observations in IndexedDB | binding |  |  | IndexedDB is a browser-host database. Durable non-browser storage belongs to journal recovery. |
| Attach Node process listeners | binding |  |  | Node process hooks belong to the JavaScript host. Rust runtime shutdown is tracked separately. |
