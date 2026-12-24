use super::*;

external!(host SessionImportedLifecycleHooksConfig => LifecycleHooksConfig
    from "../../internal/rust-host/agent-hook-registry.ts");

external!(data SessionImportedModelOutputFormat => ModelOutputFormat from "../../contract/index.ts");

union! {
    exported named data AgentInput {
        Text(String),
        UserMessage(UserMessage),
    }
}

literals! {
    internal inline AgentRuntimeLimitsModelTimeoutMsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsModelTimeoutMs {
        Number(f64),
        Auto(AgentRuntimeLimitsModelTimeoutMsAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsMaxToolDurationMsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsMaxToolDurationMs {
        Number(f64),
        Auto(AgentRuntimeLimitsMaxToolDurationMsAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsMaxConsecutiveToolErrorsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsMaxConsecutiveToolErrors {
        Number(f64),
        Auto(AgentRuntimeLimitsMaxConsecutiveToolErrorsAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsRepeatToolLimitAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsRepeatToolLimit {
        Number(f64),
        Auto(AgentRuntimeLimitsRepeatToolLimitAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsToolCycleLimitAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsToolCycleLimit {
        Number(f64),
        Auto(AgentRuntimeLimitsToolCycleLimitAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsOnExhausted {
        ForceFinalAnswer => "force-final-answer",
        Stop => "stop",
        Continue => "continue",
    }
}

literals! {
    internal inline AgentRuntimeLimitsMaxTotalTokensAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsMaxTotalTokens {
        Number(f64),
        Auto(AgentRuntimeLimitsMaxTotalTokensAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsMaxTurnDurationMsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsMaxTurnDurationMs {
        Number(f64),
        Auto(AgentRuntimeLimitsMaxTurnDurationMsAuto),
    }
}

literals! {
    internal inline AgentRuntimeLimitsHookTimeoutMsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data AgentRuntimeLimitsHookTimeoutMs {
        Number(f64),
        Auto(AgentRuntimeLimitsHookTimeoutMsAuto),
    }
}

record! {
    #[doc = "Deployment-neutral resource guards for normal model/tool turns in one session."]
    #[doc = ""]
    #[doc = "Count, loop and total-time limits are opt-in: omitted or 'auto' never stops a turn, so a long run is"]
    #[doc = "not cut short and its spent tokens are not wasted. Set a number to enforce one. Loop guards still"]
    #[doc = "steer the model with periodic warnings; a model call is still cut when its stream goes silent for"]
    #[doc = "`modelIdleTimeoutMs`."]
    exported named data AgentRuntimeLimits {
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        #[doc = "Opt-in total model-call deadline; none by default."]
        readonly model_timeout_ms: AgentRuntimeLimitsModelTimeoutMs => "modelTimeoutMs", "Option::is_none";
        #[doc = "Longest silence between model stream chunks before the call is cut; defaults to 10 minutes."]
        readonly model_idle_timeout_ms: f64 => "modelIdleTimeoutMs", "Option::is_none";
        readonly max_model_request_bytes: f64 => "maxModelRequestBytes", "Option::is_none";
        readonly max_model_response_bytes: f64 => "maxModelResponseBytes", "Option::is_none";
        readonly max_model_stream_events: f64 => "maxModelStreamEvents", "Option::is_none";
        readonly max_tool_result_bytes: f64 => "maxToolResultBytes", "Option::is_none";
        #[doc = "Opt-in per-call tool deadline (a tool's own timeoutMs still applies); none by default."]
        readonly max_tool_duration_ms: AgentRuntimeLimitsMaxToolDurationMs => "maxToolDurationMs", "Option::is_none";
        readonly tool_teardown_timeout_ms: f64 => "toolTeardownTimeoutMs", "Option::is_none";
        readonly max_parallel_tool_calls: f64 => "maxParallelToolCalls", "Option::is_none";
        #[doc = "Opt-in hard stop after this many consecutive failed tool calls; none by default."]
        readonly max_consecutive_tool_errors:
            AgentRuntimeLimitsMaxConsecutiveToolErrors
            => "maxConsecutiveToolErrors", "Option::is_none";
        #[doc = "Warn the model after every this-many consecutive failed tool calls; defaults to 4."]
        readonly consecutive_tool_error_warning_at: f64 => "consecutiveToolErrorWarningAt", "Option::is_none";
        #[doc = "Warn the model after every this-many identical tool calls; defaults to 3."]
        readonly repeat_tool_warning_at: f64 => "repeatToolWarningAt", "Option::is_none";
        #[doc = "Opt-in hard stop for identical tool calls; none by default."]
        readonly repeat_tool_limit: AgentRuntimeLimitsRepeatToolLimit => "repeatToolLimit", "Option::is_none";
        #[doc = "Warn the model after every this-many repetitions of a tool-call cycle; defaults to 2."]
        readonly tool_cycle_warning_at: f64 => "toolCycleWarningAt", "Option::is_none";
        #[doc = "Opt-in hard stop for repeated tool-call cycles; none by default."]
        readonly tool_cycle_limit: AgentRuntimeLimitsToolCycleLimit => "toolCycleLimit", "Option::is_none";
        readonly max_tool_cycle_length: f64 => "maxToolCycleLength", "Option::is_none";
        #[doc = "Estimated tokens of text one tool result may put in front of the model;"]
        #[doc = "defaults to 10,000."]
        readonly max_tool_result_tokens: f64 => "maxToolResultTokens", "Option::is_none";
        #[doc = "What happens to a result over that budget; defaults to `auto`."]
        #[doc = ""]
        #[doc = "`auto` spills when a spill store is mounted on the session and truncates"]
        #[doc = "when none is. `truncate` never needs a store; `spill` falls back to"]
        #[doc = "truncating rather than losing the result."]
        readonly tool_result_overflow: ToolOutputOverflowPolicy => "toolResultOverflow", "Option::is_none";
        #[doc = "What a spent tool-call budget does to the turn; defaults to"]
        #[doc = "`force-final-answer`."]
        #[doc = ""]
        #[doc = "`continue` turns the budget into a notice rather than a wall, leaving the"]
        #[doc = "turn bounded by steps, tokens, and the run-level ledger. Long research and"]
        #[doc = "team leads want it: for them the useful call is usually the last one."]
        #[doc = "Step/loop-guard exhaustion allows one tools-disabled final report, subject"]
        #[doc = "to token/run limits and cancellation."]
        readonly on_exhausted: AgentRuntimeLimitsOnExhausted => "onExhausted", "Option::is_none";
        #[doc = "Default 'auto': no aggregate token ceiling. A number sets a hard stop for"]
        #[doc = "normal rounds (including retries/finalizers), excluding compaction."]
        #[doc = "Summary calls use compaction limits; run reports still include their usage."]
        #[doc = "Mandatory usage policy applies to every call in the invocation."]
        readonly max_total_tokens: AgentRuntimeLimitsMaxTotalTokens => "maxTotalTokens", "Option::is_none";
        #[doc = "Token headroom for one tools-disabled final report; ignored with auto total tokens. Default zero."]
        readonly final_report_reserve_tokens: f64 => "finalReportReserveTokens", "Option::is_none";
        #[doc = "Exempt-only steps to confirm an answer a budget forced; deep mode defaults to 2, basic to 0."]
        readonly finalize_steps: f64 => "finalizeSteps", "Option::is_none";
        #[doc = "Opt-in limit on how long `request_user_input` waits for an answer. Falls back to a numeric"]
        #[doc = "`maxToolDurationMs`; with neither set, the run waits until the person answers or it is cancelled."]
        readonly user_input_timeout_ms: f64 => "userInputTimeoutMs", "Option::is_none";
        #[doc = "Wall-clock budget for one turn's work, excluding waits for a person. When"]
        #[doc = "it passes the turn answers from the evidence it has (reason"]
        #[doc = "`budget-exhausted` / `time`) instead of being cancelled. Default 'auto'."]
        readonly max_turn_duration_ms: AgentRuntimeLimitsMaxTurnDurationMs => "maxTurnDurationMs", "Option::is_none";
        #[doc = "Opt-in per-hook deadline; none by default."]
        readonly hook_timeout_ms: AgentRuntimeLimitsHookTimeoutMs => "hookTimeoutMs", "Option::is_none";
        readonly hook_teardown_timeout_ms: f64 => "hookTeardownTimeoutMs", "Option::is_none";
        #[doc = "Maximum settlement time for each host memory-store load or commit callback."]
        readonly memory_operation_timeout_ms: f64 => "memoryOperationTimeoutMs", "Option::is_none";
        #[doc = "Maximum time granted to each invocation event observer. Defaults to 30 seconds."]
        readonly observer_timeout_ms: f64 => "observerTimeoutMs", "Option::is_none";
    }
}

record! {
    exported named data AgentRunEventBufferLimits {
        readonly max_events: f64 => "maxEvents", "Option::is_none";
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
    }
}

union! {
    internal inline host AgentSessionOptionsExperimentalCodeMode {
        False(Bool<false>),
        ExperimentalCodeModeScope(ExperimentalCodeModeScope),
    }
}

union! {
    internal inline host AgentSessionOptionsTools {
        ToolCatalog(ToolCatalog),
        Array(ReadonlyArray<ToolDefinitionOf<Any>>),
    }
}

union! {
    internal inline host AgentSessionOptionsOnEventResult {
        Void(Void),
        Promise(Promise<Void>),
    }
}

union! {
    internal inline host AgentSessionOptionsMemory {
        AgentMemory(AgentMemory),
        AgentMemorySnapshot(AgentMemorySnapshot),
    }
}

union! {
    internal inline data AgentSessionOptionsCompaction {
        AgentCompactionOptions(Box<AgentCompactionOptions>),
        False(Bool<false>),
    }
}

record! {
    internal inline data AgentSessionOptionsTrace {
        readonly trace_id: TraceId => "traceId", "Option::is_none";
        readonly parent_span_id: SpanId => "parentSpanId", "Option::is_none";
    }
}

record! {
    exported named host AgentSessionOptions {
        readonly experimental_code_mode:
            AgentSessionOptionsExperimentalCodeMode
            => "experimentalCodeMode", "Option::is_none";
        readonly registry: ModelRegistry => "registry";
        #[doc = "Stable application-facing id; generated automatically when omitted."]
        readonly conversation_id: String => "conversationId", "Option::is_none";
        #[doc = "Resume an existing history; otherwise the session starts empty."]
        readonly history: History => "history", "Option::is_none";
        #[doc = "In-memory append-only history resource limits."]
        readonly history_limits: HistoryLimits => "historyLimits", "Option::is_none";
        #[doc = "Bound image blocks sent to the model; optional persistence removes old image bytes from snapshots."]
        readonly image_retention: ImageRetentionOptions => "imageRetention", "Option::is_none";
        #[doc = "How tool failures are rendered to the model. Defaults to `[CODE] message`; false preserves legacy \
            text."]
        readonly tool_error_rendering: ToolErrorRendering => "toolErrorRendering", "Option::is_none";
        #[doc = "Skip invalid provider candidates by default; true restores all-or-nothing discovery."]
        readonly strict_skill_candidates: bool => "strictSkillCandidates", "Option::is_none";
        #[doc = "Receives bounded diagnostics for skill candidates that discovery skips."]
        readonly on_skill_diagnostic: SkillDiagnosticObserver => "onSkillDiagnostic", "Option::is_none";
        #[doc = "Per-session model/tool resource guards; safe defaults apply when omitted."]
        readonly runtime_limits: AgentRuntimeLimits => "runtimeLimits", "Option::is_none";
        #[doc = "Application tools added to the tools declared by the agent."]
        readonly tools: AgentSessionOptionsTools => "tools", "Option::is_none";
        #[doc = "Per-session sources, filtered by the definition's skillIds when declared."]
        readonly skills: ReadonlyArray<SkillSource> => "skills", "Option::is_none";
        #[doc = "Workspace selector forwarded to cwd-sensitive skill providers."]
        readonly skill_cwd: String => "skillCwd", "Option::is_none";
        readonly user_input: UserInputBroker => "userInput", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        #[doc = "Where oversized tool output is saved instead of being cut."]
        #[doc = ""]
        #[doc = "Mounting one switches the `auto` overflow policy from truncating to"]
        #[doc = "spilling, and registers the `read_tool_output` tool so the model can read"]
        #[doc = "back what was taken out of its context."]
        readonly spill_store: SpillStore => "spillStore", "Option::is_none";
        #[doc = "Experimental: program tools and the tools each may call. Off by default."]
        #[doc = "Child calls spend this turn's tool budget and never enter model history."]
        readonly experimental_programs:
            ReadonlyArray<ExperimentalProgramGrant>
            => "experimentalPrograms", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        #[doc = "Model-visible context recomputed before every model round."]
        #[doc = ""]
        #[doc = "Each section owns one surface node and rewrites it only when its content"]
        #[doc = "changes. Sections perform no I/O of their own here: a filesystem-backed"]
        #[doc = "section is built by a platform package and mounted through this option."]
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections", "Option::is_none";
        readonly hooks: TurnHooks => "hooks", "Option::is_none";
        readonly on_event:
            JsFn<(Arg<symbols::Event, AgentRunEvent>,), AgentSessionOptionsOnEventResult>
            => "onEvent", "Option::is_none";
        readonly lifecycle_hooks: SessionImportedLifecycleHooksConfig => "lifecycleHooks", "Option::is_none";
        #[doc = "Pluggable delivery backend for canonical run/model/tool observations."]
        readonly observation: ObservationPort => "observation", "Option::is_none";
        #[doc = "Deployment metadata attached to every canonical observation event."]
        readonly observation_resource: ObservationResource => "observationResource", "Option::is_none";
        #[doc = "Missing provider-usage behavior; defaults to a warning with unknown totals."]
        readonly usage_policy: UsagePolicy => "usagePolicy", "Option::is_none";
        #[doc = "Hard resource limits for the in-memory canonical run ledger."]
        readonly ledger_limits: RunLedgerLimits => "ledgerLimits", "Option::is_none";
        #[doc = "Hard resource limits for public run events waiting on a consumer."]
        readonly event_buffer_limits: AgentRunEventBufferLimits => "eventBufferLimits", "Option::is_none";
        #[doc = "Resume explicit task memory; otherwise definition seeds are used."]
        readonly memory: AgentSessionOptionsMemory => "memory", "Option::is_none";
        #[doc = "Override the definition's compaction policy for this conversation."]
        readonly compaction: AgentSessionOptionsCompaction => "compaction", "Option::is_none";
        readonly trace: AgentSessionOptionsTrace => "trace", "Option::is_none";
        #[doc = "Join one shared local/remote agent team and optionally expose its model tools."]
        readonly team: AgentTeamMemberOptions => "team", "Option::is_none";
    }
}

literals! {
    internal inline AgentSessionTeamPortToolsForAccess {
        Full => "full",
        Reporting => "reporting",
    }
}
