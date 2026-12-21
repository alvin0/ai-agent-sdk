use super::*;

record! {
    exported named host ManagedAgentTeamOptions {
        #[doc="Enable managed channel and thread tools independently of task collaboration."]
        readonly message_board:ManagedMessageBoardOptions=>"messageBoard","Option::is_none";
        #[doc="Enable a bounded, shared memory distinct from member session memory."]
        readonly memory:ManagedTeamMemoryOptions=>"memory","Option::is_none";
        readonly lifecycle_hooks:
            Index<AgentSessionOptions, ManagedAgentTeamOptionsLifecycleHooksKey>
            => "lifecycleHooks", "Option::is_none";
        readonly registry: ModelRegistry => "registry";
        readonly lead: DefinedAgent => "lead";
        readonly lead_name: String => "leadName", "Option::is_none";
        readonly lead_description: String => "leadDescription", "Option::is_none";
        readonly team: ManagedAgentTeamOptionsTeam => "team", "Option::is_none";
        readonly max_workers: f64 => "maxWorkers", "Option::is_none";
        #[doc = "Runtime-owned user progress; enabled by default with bounded fail-safe scheduling."]
        readonly progress_updates: ManagedAgentTeamOptionsProgressUpdates => "progressUpdates", "Option::is_none";
        #[doc = "FIFO batch backlog; queued items hold no worker slot. Defaults to 2 * maxWorkers; zero disables it."]
        readonly max_queued: f64 => "maxQueued", "Option::is_none";
        #[doc = "Lean model tools by default; legacy preserves earlier tool names and schemas."]
        readonly model_tool_surface: ManagedAgentTeamOptionsModelToolSurface => "modelToolSurface", "Option::is_none";
        #[doc = "Plain lean leads expose only spawn_agent until a successful spawn. Default true."]
        #[doc = "False restores the previous eager schemas/descriptions and full lead guidance."]
        #[doc = "Existing members or successful spawn history also reveal controls."]
        #[doc = "Legacy and collaboration always expose their full catalog."]
        readonly progressive_tool_disclosure: bool => "progressiveToolDisclosure", "Option::is_none";
        #[doc = "Bounded accepted model follow-ups. Defaults to 64."]
        readonly max_pending_inputs: f64 => "maxPendingInputs", "Option::is_none";
        #[doc = "Opt-in shared task board and bounded peer wakes."]
        readonly collaboration: ManagedAgentTeamOptionsCollaboration => "collaboration", "Option::is_none";
        #[doc = "Defaults to proactive. Explicit delegates only when the user or host instructions ask for delegation."]
        readonly delegation_mode: ManagedAgentDelegationMode => "delegationMode", "Option::is_none";
        #[doc = "Host-supplied nesting depth of this lead, starting at zero. Defaults to zero."]
        readonly depth: f64 => "depth", "Option::is_none";
        #[doc = "Maximum delegation depth. Defaults to one (lead plus workers); zero disables spawning."]
        #[doc = "Hosts composing nested teams must pass the child depth. Opaque host tools remain host-owned."]
        readonly max_depth: f64 => "maxDepth", "Option::is_none";
        #[doc = "Inherit application tools only for generated workers without explicit tools/template/factory. \
            Default true."]
        #[doc = "False also clears cloned lead code mode, nativeTools, skills and skillIds. Explicit worker grants \
            remain available."]
        #[doc = "Guarded lead tools require the same interceptors, approval broker and tool lifecycle gates on the \
            worker."]
        readonly inherit_lead_tools: bool => "inheritLeadTools", "Option::is_none";
        #[doc = "Host tool names that must not be inherited (e.g. deploy, commit). Team/control and user-input tools"]
        #[doc = "are always excluded from inheritance, including tools marked awaitsPerson. Default empty."]
        readonly lead_only_tools: ReadonlyArray<String> => "leadOnlyTools", "Option::is_none";
        #[doc = "Automatically hold/continue the lead for pending work and wake it for reports."]
        #[doc = "Defaults to true for this convenience helper. Set false for host-driven turns;"]
        #[doc = "reports remain delivered quietly and all lifecycle APIs stay available."]
        readonly auto_lead_coordination: bool => "autoLeadCoordination", "Option::is_none";
        #[doc = "Team tools exposed to workers; defaults to reporting. Full also enables peer coordination."]
        readonly worker_team_tools: ManagedAgentTeamOptionsWorkerTeamTools => "workerTeamTools", "Option::is_none";
        #[doc = "Treat a clean completion with empty text as failure. Defaults to false (tool-only work is valid)."]
        readonly require_worker_text: bool => "requireWorkerText", "Option::is_none";
        #[doc = "Maximum UTF-8 worker task bytes. Defaults to 64 KiB."]
        readonly max_task_bytes: f64 => "maxTaskBytes", "Option::is_none";
        #[doc = "Maximum UTF-8 specialty bytes. Defaults to 8 KiB."]
        readonly max_specialty_bytes: f64 => "maxSpecialtyBytes", "Option::is_none";
        #[doc = "Context a `spawn_agent` call starts a worker from when it does not say."]
        #[doc = "Defaults to `'fresh'`."]
        #[doc = ""]
        #[doc = "`'fresh'` is the default because forking is not free: the worker pays for"]
        #[doc = "the lead's whole conversation in input tokens on every round it runs, and"]
        #[doc = "a worker whose task genuinely stands alone gains nothing for it. A host"]
        #[doc = "that knows its workers always operate on the lead's workspace — and so"]
        #[doc = "would otherwise watch each of them rediscover it — should set `'fork'`"]
        #[doc = "here rather than hope the lead remembers to ask."]
        readonly default_spawn_context: ManagedAgentSpawnContext => "defaultSpawnContext", "Option::is_none";
        #[doc = "Worker kinds the lead may choose from, with what each is for."]
        #[doc = ""]
        #[doc = "Declaring them replaces free-text `specialty` with an enum, and puts each"]
        #[doc = "role's `whenToUse` in the spawn schema — the one place the lead is certain"]
        #[doc = "to read before choosing. Leave it unset and `specialty` behaves as before."]
        readonly roles: ReadonlyArray<ManagedAgentRole> => "roles", "Option::is_none";
        #[doc = "What to do when a spawn declares `writes` overlapping a worker that would"]
        #[doc = "run at the same time. Defaults to `'reject'`."]
        #[doc = ""]
        #[doc = "Rejecting is the default because the alternative is silent data loss: both"]
        #[doc = "workers write the file and the later write wins. The refusal names the"]
        #[doc = "conflicting worker and the overlap, so the lead's available fix — add it"]
        #[doc = "to `dependsOn`, or narrow the scope — is visible in the error itself."]
        #[doc = "`'warn'` records it on the worker instead and lets it run; `'off'` skips"]
        #[doc = "the check."]
        readonly write_scope_policy: WriteScopeConflictPolicy => "writeScopePolicy", "Option::is_none";
        #[doc = "Cap on how much of a dependency's result is handed to its dependents."]
        #[doc = "Defaults to 8 KiB per dependency; at least 4 bytes. Full results remain readable by scoped tool."]
        readonly max_dependency_report_bytes: f64 => "maxDependencyReportBytes", "Option::is_none";
        #[doc = "Settled workers retained for follow-ups and result paging. Above this bound, accepting a spawn \
            removes"]
        #[doc = "the oldest idle workers whose current result the lead already received; their results stay readable"]
        #[doc = "from the closed-member archive. Host-driven workers whose results the lead never took are kept."]
        #[doc = "Defaults to 256."]
        readonly max_retained_workers: f64 => "maxRetainedWorkers", "Option::is_none";
        #[doc = "Opt-in active run deadline, excluding queued dependencies and setup. None by default."]
        readonly worker_timeout_ms: f64 => "workerTimeoutMs", "Option::is_none";
        #[doc = "Maximum wait per worker event observer callback. Defaults to 1 second."]
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
        #[doc = "How long closing one worker waits for it to stop."]
        #[doc = "Defaults to {@link DEFAULT_WORKER_CLOSE_TIMEOUT_MS}."]
        #[doc = ""]
        #[doc = "After that its slot is freed regardless. A worker that ignores its"]
        #[doc = "cancellation must not be able to hold the harness at its cap forever."]
        readonly close_timeout_ms: f64 => "closeTimeoutMs", "Option::is_none";
        #[doc = "Allow model-invoked close_agent to cancel unfinished work (default true)."]
        #[doc = "Host closeWorker, disposal and user cancellation are always available."]
        readonly allow_model_worker_cancellation: bool => "allowModelWorkerCancellation", "Option::is_none";
        #[doc = "Opt-in limit on how long `spawn_agent` may take to get a worker running. None by default."]
        #[doc = ""]
        #[doc = "Only the setup: the worker's own deadline is `workerTimeoutMs`, and how"]
        #[doc = "long the lead may WAIT for it is the team's `waitTimeoutMs` — pass it"]
        #[doc = "through `team: { waitTimeoutMs }` when building the harness."]
        readonly spawn_timeout_ms: f64 => "spawnTimeoutMs", "Option::is_none";
        #[doc = "Defaults to cloning the lead definition under the generated worker id."]
        readonly worker_template: DefinedAgent => "workerTemplate", "Option::is_none";
        readonly worker_factory:
            JsFn<(Arg<symbols::Request,
            ResolvedManagedAgentSpawnRequest>,),
            ManagedAgentTeamOptionsWorkerFactoryResult>
            => "workerFactory", "Option::is_none";
        readonly lead_session_options:
            And<DetachedSessionOptions, ManagedAgentTeamOptionsLeadSessionOptionsPart2>
            => "leadSessionOptions", "Option::is_none";
        #[doc = "Generated workers inherit eligible lead definition and session host tools by default."]
        #[doc = "Supplying tools replaces that application toolset (including definition tools); [] opts out."]
        #[doc = "Templates/factories use only their own tools when no override is supplied. Team tools are configured \
            separately."]
        readonly worker_session_options: WorkerSessionOptions => "workerSessionOptions", "Option::is_none";
        #[doc = "Per-worker runtime dependencies for least-privilege tools and workspace policy."]
        #[doc = "Only defined values override workerSessionOptions; undefined preserves the base option."]
        readonly worker_session_options_factory:
            JsFn<(Arg<symbols::Request,
            ResolvedManagedAgentSpawnRequest>,),
            ManagedAgentTeamOptionsWorkerSessionOptionsFactoryResult>
            => "workerSessionOptionsFactory", "Option::is_none";
        #[doc = "Observe every generated worker's model, tool, trace, and compaction events."]
        readonly on_worker_event:
            JsFn<(Arg<symbols::Worker,
            String>,
            Arg<symbols::Event,
            AgentRunEvent>),
            ManagedAgentTeamOptionsOnWorkerEventResult>
            => "onWorkerEvent", "Option::is_none";
    }
}

union! {
    internal inline host WorkerRuntimeCloseTask {
        Promise(Promise<ManagedAgentWorkerStatus>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeDeadline {
        AbortSignal(AbortSignal),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeStart {
        Callback(JsFn<(), Void>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeResult {
        ManagedAgentWorkerResult(ManagedAgentWorkerResult),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeError {
        Text(String),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeEvidenceResult {
        ManagedAgentWorkerResult(ManagedAgentWorkerResult),
        Undefined(Undefined),
    }
}

union! {
    internal inline host WorkerRuntimeEvidenceError {
        Text(String),
        Undefined(Undefined),
    }
}

record! {
    internal inline host WorkerRuntimeEvidence {
        mutable status: ManagedAgentWorkerStatus => "status";
        mutable result: WorkerRuntimeEvidenceResult => "result";
        mutable error: WorkerRuntimeEvidenceError => "error";
    }
}

record! {
    exported named host WorkerRuntime {
        readonly request: ResolvedManagedAgentSpawnRequest => "request";
        readonly session: AgentSession => "session";
        #[doc = "Exact commissioned workers, independent of address reuse or roster removal."]
        mutable dependencies: ReadonlyArray<WorkerRuntime> => "dependencies";
        mutable starting: bool => "starting";
        mutable settled_complete: bool => "settledComplete";
        mutable close_task: WorkerRuntimeCloseTask => "closeTask";
        mutable status: ManagedAgentWorkerStatus => "status";
        #[doc = "Whether the lead's own turn created this worker."]
        #[doc = ""]
        #[doc = "It decides who is owed the completion report. A worker the MODEL spawned"]
        #[doc = "belongs to a conversation that is waiting for a synthesis, so its report"]
        #[doc = "wakes an idle lead. A worker the HOST spawned belongs to the host, which is"]
        #[doc = "driving the lead itself; waking it there would start a turn the caller did"]
        #[doc = "not ask for."]
        readonly lead_driven: bool => "leadDriven";
        #[doc = "Cancels this worker's run."]
        #[doc = ""]
        #[doc = "Owned here rather than by the team: `AgentTeam.cancel` only aborts a"]
        #[doc = "team-scheduled wake, not a run a host started itself, so without this a"]
        #[doc = "detached worker would survive both `close_agent` and `dispose`."]
        readonly controller: AbortController => "controller";
        #[doc = "Set the moment a close begins, before anything is aborted."]
        #[doc = ""]
        #[doc = "`status` cannot carry this: it only becomes `'closed'` after the run has"]
        #[doc = "settled, so the abort's own rejection arrives while the worker still looks"]
        #[doc = "like a running one — and gets reported to the lead as a FAILURE it did not"]
        #[doc = "cause and cannot act on."]
        mutable closing: bool => "closing";
        #[doc = "This worker's own deadline, so a run that ended can say WHY."]
        #[doc = ""]
        #[doc = "An expired deadline surfaces as an ordinary abort — indistinguishable from"]
        #[doc = "a close, or from a cancelled parent — unless the signal that expired is"]
        #[doc = "kept and asked. Codex reports a status the parent can branch on; this is"]
        #[doc = "what makes one reportable here."]
        mutable deadline: WorkerRuntimeDeadline => "deadline";
        #[doc = "Resolves when the run has ended and been recorded. Never rejects."]
        mutable settled: Promise<Void> => "settled";
        #[doc = "Releases a worker held back by `dependsOn`; undefined once it has started."]
        #[doc = ""]
        #[doc = "The team holds the matching promise, so `wait_agents` and `list_agents`"]
        #[doc = "report a held worker as `pending` rather than as one that has finished."]
        mutable start: WorkerRuntimeStart => "start";
        #[doc = "Resolves {@link settled}; called exactly once, whatever ended the worker."]
        mutable mark_settled: JsFn<(), Void> => "markSettled";
        #[doc = "A redirected held task retains its producer identity until replacement settles."]
        mutable input_owns_settlement: bool => "inputOwnsSettlement", "Option::is_none";
        mutable warnings: ReadonlyArray<String> => "warnings";
        mutable result: WorkerRuntimeResult => "result";
        mutable error: WorkerRuntimeError => "error";
        readonly evidence: WorkerRuntimeEvidence => "evidence";
    }
}
