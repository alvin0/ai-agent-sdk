# Rust session surface and host effects before P1a

Checked against P0. The scope is the run engine and its resident team driver. Paths below are relative to rust/core/src/run_engine, rust/host/src/agent or packages/core/src in the TypeScript 65bdc1d worktree.
S = session/config.rs SessionConfig, C = protocol/config.rs Config, R = session/agent/ports.rs ModelRequest.
A field listed for more than one struct has the same meaning unless stated. Fixed means determined by the SDK. A callback, a provider lookup and a store operation are effects. Pure projection or validation needs no new host effect.

## Sources

0.1.19 agent/define/definition.ts constructor and captureCompaction, agent/define/session/{config,compactor}.ts, agent/define/session-run-definition.ts, agent/loop/turn/{config,model-round-stream,hooks}.ts, agent/hooks/types.ts, agent/history/{config,image-retention}.ts, agent/accounting/ledger-support.ts and agent/memory/{memory,compaction-config}.ts.
Rust mapping in session/agent/{definition,options,callbacks,inputs,ports,snapshot}.rs, session/{entry,worker_config}.rs, model_maintenance.rs, maintenance_rounds.rs, and host agent.rs. Times here are in milliseconds unless marked otherwise. Auto means no hard ceiling for step, call, token, elapsed or repetition limits. Recorded model defaults are historical facts only.

| Scope | Field | 0.1.19 default or origin | Rust application now | New host effect |
|---|---|---|---|---|
| S C | mode | basic | fixed basic | Deep mode needs finalization callbacks |
| S C R | provider | codex on plain definition, runtime can override | AgentBuilder.model requires route | no |
| S C R | model | gpt-5.6-luna on historical plain definition, invocation wins | definition only | no for same route, lookup across providers |
| S | project_inputs | no explicit modalities, registry projects for selected model | no input projections | no for known metadata |
| S C | max_parallel | 8 | Limits.parallel | no |
| S C | max_turns | auto | Limits.steps or max_steps | no |
| S | guard_limits | error warning 4, repeat warning 3, cycle warning 2, longest cycle 4, no hard stops | fixed | no |
| S | max_turn_duration_ms | auto | Limits.timeout via host cancellation | no |
| S C | finalize_steps | 0 | fixed | no |
| S C | finalize_tools | no explicit allow list, determined by finalizer | no | no for fixed list |
| S C | user_input | no broker, no user wait deadline set | no | question, response and cancellation |
| S C | max_tool_calls | auto | Limits.tool_calls | no |
| S | tool_budget_remind_at | 32, 16, 6 remaining calls | fixed | no |
| S | final_report_reserve_tokens | 0 | fixed | no |
| S | external_accounting | session owns its ledger, standalone turns may supply one | engine-owned only | external accounting port |
| S | max_total_tokens | auto | Limits.total_tokens | no |
| S C | max_tool_result_bytes | 4 MiB | fixed RESULT_BYTES | no |
| S C | max_tool_duration | auto, body timeout per tool, teardown 30,000 | ToolSchema.timeout only | no for pipeline timeout, use existing timer |
| S C | spill_tool_output | overflow auto, no caller store | disabled | write and read spill records |
| S C | max_tool_result_tokens | 10,000 | no override | no |
| S C | tool_budget_policy | force-final-answer on exhaustion | fixed | no |
| S C R | tools | empty, ordered catalog | static AgentBuilder.tool, managed controls | dynamic sources and program callbacks |
| S | managed_skill_tools | none unless skills resolved | no | discovery, load and resource IO |
| S | lifecycle | empty | no | scoped hook invocation |
| S | lifecycle_resumed | false on create, true on resume with lifecycle | no lifecycle | resume notice |
| S | context_sections | empty | no | resolvers for dynamic sections |
| S C | legacy_tool_errors | resolved from rendering and entry point | fixed false | no |
| S C | custom_tool_errors | no custom renderer | fixed false | render callback |
| S C | use_tool_scheduler | scheduled for a session | fixed true | no |
| S C | hooks | no user hooks, internal work depends on enabled features | before_step, after_tool_batch, on_request_error | additional hooks and checkpoints |
| S | hook_timing | hook timeout auto, teardown 30,000, lifecycle registration 60,000 | no callback-specific setting | deadline races around callback futures |
| S C | model_limits | no wall limit, idle 600,000, request and response each 32 MiB, stream count unlimited, teardown 30,000 | Limits.model_timeout and model_idle | no for limits, cleanup on drop |
| S C | approval_broker | absent | SessionBuilder.approve | no for simple broker, persistence needs IO |
| S | usage_policy | warn if missing, estimator timeout 30,000 | fixed | custom estimator for estimate mode |
| S | ledger_limits | model calls, attempts, tools, bytes individually opt-in | no | no |
| S C | tool_policy | no interceptors | single before_tool review | chained and after interceptors |
| S | memory | enabled, objective capture, 12,000 injected characters, 1,024 items, 65,536 per item, 1,048,576 stored, no seed | memory bool and MemoryStore | no for seed and limits |
| S | automatic_compaction | enabled unless false, auto true, threshold 0.8, retain 0.2, one pressure and one overflow retry | none, only manual Session.compact | Maintain with real summary provider |
| S | restored_memory | none on new session | SessionSnapshot via restore | no |
| S | caller_memory | no supplied handle | no mutable caller object, revisioned store supported | handle operations for shared memory |
| S | caller_history | no supplied handle | internal history only | shared history load, append and commit |
| S | restored_history | empty on new session | restore | no |
| S | initialized_at | opening timestamp | clock via builder | no |
| S | history_limits | 100,000 entries, 16 MiB per entry and 128 MiB total | fixed | no |
| S | images | no retention limit, configured persistence defaults to keep | no | custom placeholder callback only |
| C | structured_output | absent | forced text projection only | optional caller validation |
| C | trace_id | supplied or fresh per run | generated with Random | no |
| C | turn | engine turn counter, starts at first turn | engine-owned | no |
| C | emit_events | enabled on public event paths | Run.next or finish | no |
| C | history | current ordered projection | internal with restore, exposed history | no for internal journal |
| R | attempts | one observation per physical request, no prior bills | private AttemptLog and UsageProgress | no |
| R | system | definition instructions augmented by mode and run context | static instructions and forced prompt | dynamic suppliers only |
| R | messages | ordered active history with current input and injected memory | public Messages, input text only | attachment loading when delegated |
| R | tool_choice | inherited or absent, can be disabled by stage | only forced None | no |
| R | output_format | invocation then definition, otherwise provider default | only forced Text | no for wire format, yes for a custom validator |
| R | limits | effective per-run limits | seven Limits fields | no |
| R | cancel | caller abort joined to operation signal | Cancel, drop, runtime shutdown | no |

R also lacks fields entirely for effort, token cap, context window, provider-specific options, native tools and invocation overrides. Omitted values generally inherit model or route metadata. Additional request projection is required in both custom and HTTP model paths.
HookConfig fields are after_tool_batch, before_step and on_request_error (wired), checkpoint, caller_snapshot, before_completion, on_turn_end and terminal_recovery (unwired). All opt in or are derived from capabilities. Tool callbacks carry name, classify_concurrency, budget_exempt, completion_exempt, awaits_person, timeout and max_output_tokens. Names, classification and timeout are wired. The three opt-in flags default false and the per-tool token override is absent.

## Effect dispatch

Matched protocol/effects.rs to host work.rs, tools.rs, callbacks.rs, retry.rs, store.rs, run.rs, team/driver.rs and session/agent/callbacks.rs. Unknown effects ultimately fall through to unsupported session effect. The typed route prevents most unsupported requests from being issued.

| Effect | Rust agent today |
|---|---|
| LifecycleAdmission | No lifecycle callback chain. |
| MemoryStore | Yes. runtime_memory::Request Load and Commit with revision, cancellation and deadline. |
| PrepareToolSources, CaptureModelCatalog | No dynamic tool sources or catalog capture. The host binds static resources. |
| ResolveModelInput, RejectModelInput | No adapter preparation or callback rejection port. |
| ResolveProgramContexts, ResolveContext | No program or user context resolvers. |
| Maintain | No. model_maintenance already issues pressure and context-overflow triggers. compact.rs handles manual only. |
| Model, Pull, CloseModel | Yes. open model stream, timed read, drop and acknowledge. |
| CheckpointModel, DispatchModel | No held request and caller checkpoint handshake. Model dispatches directly. |
| PrepareTool, StartTool, SettleTools, ExecuteTool | Yes. classify, register, launch, wait by slot or run an individual tool. |
| ToolPolicy | Partial. one Invoke, Broker or AwaitBroker per effect. See nested actions below. |
| ToolAfter | No after-interceptor chain. |
| UserInput, UserInputWait | No person-facing request port. |
| RenderToolError, SpillToolOutput | No caller renderer or spill IO. |
| ToolPolicyAbort, CheckpointTool | No explicit policy abort or caller checkpoint. Pending futures are dropped. |
| ValidateOutput | No schema validation callback. |
| FinalPrompt, FinalConfirmed | No deep finalizer. |
| BeforeStep, RequestError | Yes. Returns a typed StepAction or RetryDecision. |
| TerminalRecovery, TerminalHook | No completion, recovery or turn-end hooks. |
| Listen | No separate JavaScript consumer acknowledgment. Rust streams already suspend on the application pull. |
| AfterToolBatch | Yes when invoke is true. No lifecycle-only notification. |
| Execute | No executor for the unscheduled aggregate route. Typed sessions always use scheduled tools. |

## Host requests below and beside the effect enum

| Family and variants | Native coverage |
|---|---|
| tool_policy Hook, ParseHook, Invoke, Resolve, Permission, Broker, ConfirmPermission, Explain, AwaitBroker, NotifyDenial | Invoke for a single before callback, Broker and AwaitBroker only. Dispatch, Declined, LifecycleStopped, Withdrawn, Fatal, InvalidArguments, Failure are final outcomes interpreted inside the engine. |
| authorization Before, HookPermission, Permission, Confirm, Reason, Broker, NotifyDenied, Allowed, Declined, Withdrawn, InvalidApproval | Basic review and approval return through ToolPolicy. Lifecycle, explanation, deferred permission and denial notices absent. Outcomes are core decisions. |
| continuation Invoke, Terminal, Resolve, Complete | Single review and broker only. No around or nested continuation executor. |
| hook_port/broker Envelope, Store, Checkpoint, Admission, Notice, Question, Child, Late, Open, Admit, Resolve, Response, Persist | Binding-facing commands. No independent broker lifecycle, questions, late callback or persistence adapter. |
| program/child ExecutePlain, Prepare, Authorize, Checkpoint, Execute, Ask, Answer, Review | No program executor. Top-level tool execution is separate. |
| usage_policy Preserve, Require, Estimate | Core handles counter preservation, no user estimator. |
| observation/events Open, End, Retained, Capture | Typed span observations and retained usage only. No binding exporter queue or caller capture callbacks. |
| compaction Pull, CloseSummary, EstimateUsage, Failed, Done, Cancelled | Manual path polls and drops a stream with its own deadline. Automatic path, user estimate, log delivery and hooks missing. |
| lifecycle_hooks SessionStart, SessionEnd, UserPromptSubmit, PreToolUse, PermissionRequest, PermissionDenied, PostToolUse, PostToolUseFailure, PostToolBatch, Stop, StopFailure, PreCompact, PostCompact, SubagentStart, SubagentStop, TaskCreated, TaskCompleted, InstructionsLoaded, PreModelSwitch, PostModelSwitch, Notification | No corresponding scoped registration dispatcher. A before-tool review or a batch hook is not the lifecycle chain. |
| host_plan LookupAdapter, ReadContext, LookupTransport, Launch. Plans Commit, Cleanup, Late, Adapter, Transport, AdapterOrTransport. Model routes Adapter, Transport, Registry | Binding decisions. Rust directly dispatches a registered model. No catalog read. |
| host_executor HostAction Effect, Finish, Throw and WireAction CallUser, Fetch, Emit, Build, Await, Finish, Throw | Generic carriers for JavaScript. Rust uses a typed stream, tool futures, events and errors. No wire command interpreter needed. |
| session/host_access Profile, Configure, Compaction, Operation, Worker, Drive, Pull, Stop, Open, HistoryFailure, Observer, Release, Snapshot, Availability, Denial, Errors | Inbound binding commands. Rust calls the resident session for open, run, abort, snapshot, restore, observe and drop. Mutable JS handles and exception construction stay in the binding. |
| history_view Report, Configure, Record | No mutable caller History or image callback. |
| team/drive Port, Send, Redirect, Free, Remove, Claim → Proceed, Keep, Abort, Timer, Interrupt, Release, Error | Rust driver runs resident workers, sends mail, handles interruption, releases permits and waits. No JS redirection or external peer ports. |
| team/host_ports Delivery, SetupFailure, Control, Cancelled, Setups, Wait, Deadline, Interrupt | Discard, Deliver, Cancelled, CancelSetup, Closed, Store, Change, Execute, Abort, RecordAbort, Setups, Delivery, Complete, Select, Throw, Interrupted and TimedOut are JS owner actions. Rust uses resident task futures and the team coordinator instead. |
| team_sessions Start, Resume, Abort, WaitTimer, CloseReceipt, RedirectReceipt, FailStart, Stale, Detach, Refused | Local start/resume/abort/wait and close covered by team driver. Public member redirection and linked transport absent. |
| team progress Stop, Schedule → Arm, Deliver, Stop | No Rust progress host. |

## P1a seam

Use the current pending Maintain effect ID, active run, summary planner and publication frames. The native host drives a second model stream while the main request is held. The engine owns pressure, failure and overflow receipts. The host must not synthesize retries, backoff, ledger records or replacement messages.
