use super::*;

external!(generic CompositionImportedRuntimeSchema<T> => RuntimeSchema from "../../agent/tool/schema.ts");

external!(data CompositionImportedStreamedAssistantTextPhase => StreamedAssistantTextPhase
    from "../../agent/loop/event-types.ts");

external!(data CompositionImportedUsageCounters => UsageCounters from "../../observation/usage.ts");

external!(data CompositionImportedTurnEndReason => TurnEndReason from "../../agent/loop/types.ts");

union! {
    internal inline host RuntimeAgentDefinitionInputExperimentalCodeMode {
        True(Bool<true>),
        ExperimentalCodeModeConfig(ExperimentalCodeModeConfig),
    }
}

literals! {
    internal inline RuntimeAgentDefinitionInputMode {
        Basic => "basic",
        Deep => "deep",
        DeepHumanInLoop => "deep-human-in-loop",
    }
}

union! {
    internal inline data RuntimeAgentDefinitionInputCompaction {
        AgentCompactionOptions(Box<AgentCompactionOptions>),
        False(Bool<false>),
    }
}

literals! {
    internal inline RuntimeAgentDefinitionInputMaxTurnsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data RuntimeAgentDefinitionInputMaxTurns {
        Number(f64),
        Auto(RuntimeAgentDefinitionInputMaxTurnsAuto),
    }
}

literals! {
    internal inline RuntimeAgentDefinitionInputMaxToolCallsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data RuntimeAgentDefinitionInputMaxToolCalls {
        Number(f64),
        Auto(RuntimeAgentDefinitionInputMaxToolCallsAuto),
    }
}

literals! {
    internal inline RuntimeAgentDefinitionInputCommentary {
        Auto => "auto",
        Concise => "concise",
        Off => "off",
    }
}

record! {
    internal inline data RuntimeAgentDefinitionInputProviderOptions {
        readonly headers: Readonly<Record<String, String>> => "headers", "Option::is_none";
        readonly body: Readonly<Record<String, Unknown>> => "body", "Option::is_none";
    }
}

record! {
    exported named host RuntimeAgentDefinitionInput {
        readonly experimental_code_mode:
            RuntimeAgentDefinitionInputExperimentalCodeMode
            => "experimentalCodeMode", "Option::is_none";
        readonly id: String => "id";
        readonly name: String => "name", "Option::is_none";
        readonly description: String => "description", "Option::is_none";
        readonly model: ModelTarget => "model";
        readonly instructions: String => "instructions";
        readonly effort: String => "effort", "Option::is_none";
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        readonly context_window: f64 => "contextWindow", "Option::is_none";
        #[doc = "Overrides the model/route/runtime-defaults tiers, same precedence as `maxTokens`."]
        readonly input_modalities: ReadonlyArray<ModelModality> => "inputModalities", "Option::is_none";
        readonly mode: RuntimeAgentDefinitionInputMode => "mode", "Option::is_none";
        readonly tools: ReadonlyArray<ToolDefinition> => "tools", "Option::is_none";
        readonly native_tools: ReadonlyArray<NativeToolSchema> => "nativeTools", "Option::is_none";
        readonly tool_choice: ToolChoice => "toolChoice", "Option::is_none";
        readonly output_format: ModelOutputFormat => "outputFormat", "Option::is_none";
        readonly tool_sources: ReadonlyArray<ToolSource> => "toolSources", "Option::is_none";
        readonly skills: ReadonlyArray<RuntimeSkillSource> => "skills", "Option::is_none";
        readonly allowed_skill_ids: ReadonlyArray<String> => "allowedSkillIds", "Option::is_none";
        readonly memory: MemoryBinding => "memory", "Option::is_none";
        #[doc = "Model-visible context this agent always recomputes before a model round."]
        #[doc = ""]
        #[doc = "Definition-level sections belong to the agent wherever it runs; mount an"]
        #[doc = "environment-dependent one (project instruction files, working-tree state)"]
        #[doc = "on the session instead."]
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections", "Option::is_none";
        #[doc = "Lifecycle hooks registered before any session-level hooks."]
        readonly lifecycle_hooks: LifecycleHooksConfig => "lifecycleHooks", "Option::is_none";
        readonly compaction: RuntimeAgentDefinitionInputCompaction => "compaction", "Option::is_none";
        #[doc = "Model steps per prompt; 'auto' removes the step ceiling, not resource limits."]
        readonly max_turns: RuntimeAgentDefinitionInputMaxTurns => "maxTurns", "Option::is_none";
        readonly max_tool_calls: RuntimeAgentDefinitionInputMaxToolCalls => "maxToolCalls", "Option::is_none";
        readonly commentary: RuntimeAgentDefinitionInputCommentary => "commentary", "Option::is_none";
        #[doc = "Extra headers/body fields for this agent's provider requests; this agent's value wins where it"]
        #[doc = "collides with the route's own."]
        readonly provider_options: RuntimeAgentDefinitionInputProviderOptions => "providerOptions", "Option::is_none";
    }
}

record! {
    exported named host RuntimeAgentDefinition
        extends [RuntimeAgentDefinitionInput]
        flatten [base: RuntimeAgentDefinitionInput] {

    }
}

literals! {
    internal inline RuntimeAgentBindingInputBaseArgument2 {
        Model => "model",
    }
}

record! {
    internal inline data RuntimeAgentBindingInputModel {
        readonly provider: String => "provider";
        readonly id: String => "id", "Option::is_none";
    }
}

record! {
    exported named host RuntimeAgentBindingInput
        extends [Omit<RuntimeAgentDefinitionInput, RuntimeAgentBindingInputBaseArgument2>]
        flatten [base: Omit<RuntimeAgentDefinitionInput, RuntimeAgentBindingInputBaseArgument2>] {
        readonly model: RuntimeAgentBindingInputModel => "model", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAgentLimitsMaxStepsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data RuntimeAgentLimitsMaxSteps {
        Number(f64),
        Auto(RuntimeAgentLimitsMaxStepsAuto),
    }
}

literals! {
    internal inline RuntimeAgentLimitsMaxToolCallsAuto {
        Auto => "auto",
    }
}

union! {
    internal inline data RuntimeAgentLimitsMaxToolCalls {
        Number(f64),
        Auto(RuntimeAgentLimitsMaxToolCallsAuto),
    }
}

record! {
    exported named data RuntimeAgentLimits
        extends [AgentRuntimeLimits]
        flatten [base: AgentRuntimeLimits] {
        readonly max_steps: RuntimeAgentLimitsMaxSteps => "maxSteps", "Option::is_none";
        readonly max_tool_calls: RuntimeAgentLimitsMaxToolCalls => "maxToolCalls", "Option::is_none";
    }
}

union! {
    internal inline host RuntimeAgentSessionOptionsExperimentalCodeMode {
        False(Bool<false>),
        ExperimentalCodeModeScope(ExperimentalCodeModeScope),
    }
}

union! {
    internal inline host RuntimeAgentSessionOptionsMemory {
        MemoryBinding(MemoryBinding),
        False(Bool<false>),
    }
}

union! {
    internal inline data RuntimeAgentSessionOptionsCompaction {
        AgentCompactionOptions(Box<AgentCompactionOptions>),
        False(Bool<false>),
    }
}

record! {
    exported named host RuntimeAgentSessionOptions {
        readonly experimental_code_mode:
            RuntimeAgentSessionOptionsExperimentalCodeMode
            => "experimentalCodeMode", "Option::is_none";
        readonly conversation_id: String => "conversationId", "Option::is_none";
        readonly tools: ReadonlyArray<ToolDefinition> => "tools", "Option::is_none";
        readonly tool_sources: ReadonlyArray<ToolSource> => "toolSources", "Option::is_none";
        readonly skills: ReadonlyArray<RuntimeSkillSource> => "skills", "Option::is_none";
        readonly memory: RuntimeAgentSessionOptionsMemory => "memory", "Option::is_none";
        readonly skill_cwd: String => "skillCwd", "Option::is_none";
        readonly user_input: UserInputBroker => "userInput", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        #[doc = "Where oversized tool output is saved instead of being cut."]
        #[doc = ""]
        #[doc = "Mounting one makes the default `auto` overflow policy spill rather than"]
        #[doc = "truncate, and gives the model `read_tool_output` to read the rest back."]
        readonly spill_store: SpillStore => "spillStore", "Option::is_none";
        #[doc = "Experimental: program tools and the tools each may call. Off by default."]
        #[doc = "Child calls spend this turn's tool budget and never enter model history."]
        readonly experimental_programs:
            ReadonlyArray<ExperimentalProgramGrant>
            => "experimentalPrograms", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        #[doc = "Model-visible context recomputed before every model round."]
        #[doc = ""]
        #[doc = "Mount a platform package's section (project instruction files, working-tree"]
        #[doc = "state) here; the core never reads a file to build one."]
        readonly context_sections: ReadonlyArray<ContextSection> => "contextSections", "Option::is_none";
        readonly hooks: TurnHooks => "hooks", "Option::is_none";
        #[doc = "Named lifecycle hooks for this session, including sessions resumed from a snapshot."]
        readonly lifecycle_hooks: LifecycleHooksConfig => "lifecycleHooks", "Option::is_none";
        readonly usage_policy: UsagePolicy => "usagePolicy", "Option::is_none";
        #[doc = "In-memory append-only conversation history limits."]
        readonly history_limits: HistoryLimits => "historyLimits", "Option::is_none";
        #[doc = "Bound image blocks in model requests and optionally prune old bytes from session snapshots."]
        readonly image_retention: ImageRetentionOptions => "imageRetention", "Option::is_none";
        #[doc = "Defaults to `[CODE] message`; set false to preserve legacy error text."]
        readonly tool_error_rendering: ToolErrorRendering => "toolErrorRendering", "Option::is_none";
        #[doc = "Skip invalid skill candidates by default; true restores all-or-nothing discovery."]
        readonly strict_skill_candidates: bool => "strictSkillCandidates", "Option::is_none";
        #[doc = "Receives bounded diagnostics for skill candidates that discovery skips."]
        readonly on_skill_diagnostic: SkillDiagnosticObserver => "onSkillDiagnostic", "Option::is_none";
        #[doc = "Canonical per-run accounting ledger limits."]
        readonly ledger_limits: RunLedgerLimits => "ledgerLimits", "Option::is_none";
        #[doc = "Public run-event queue limits for slow or paused consumers."]
        readonly event_buffer_limits: AgentRunEventBufferLimits => "eventBufferLimits", "Option::is_none";
        readonly runtime_limits: RuntimeAgentLimits => "runtimeLimits", "Option::is_none";
        readonly compaction: RuntimeAgentSessionOptionsCompaction => "compaction", "Option::is_none";
    }
}

record! {
    internal inline data RuntimeAgentInvocationOptionsModel {
        readonly provider: String => "provider";
        readonly id: String => "id", "Option::is_none";
    }
}

record! {
    internal inline host RuntimeAgentInvocationOptionsStructuredOutput {
        readonly name: String => "name";
        readonly schema: CompositionImportedRuntimeSchema<JsonValue> => "schema";
    }
}

literals! {
    internal inline RuntimeAgentInvocationOptionsImagePolicy {
        Strict => "strict",
        Project => "project",
    }
}

literals! {
    internal inline RuntimeAgentInvocationOptionsDocumentPolicy {
        Strict => "strict",
        Project => "project",
    }
}

union! {
    internal inline host RuntimeAgentInvocationOptionsOnEventResult {
        Void(Void),
        Promise(Promise<Void>),
    }
}

record! {
    exported named host RuntimeAgentInvocationOptions {
        #[doc = "Model for THIS invocation only."]
        #[doc = ""]
        #[doc = "The agent's bound target is unchanged — `agent.model` still reports it, and"]
        #[doc = "the next call without an override uses it again — so one session can put"]
        #[doc = "successive turns on different models without becoming a different agent."]
        #[doc = "Resolved against the same configured routes as the binding, with the same"]
        #[doc = "failures (`MODEL_ROUTE_UNKNOWN`, `MODEL_DEFAULT_MISSING`), and resolved"]
        #[doc = "before the run acquires anything, so a bad target costs no I/O. Route-only"]
        #[doc = "(`{ provider }`) takes that route's configured default model."]
        #[doc = ""]
        #[doc = "The target is frozen for the run it starts: every step of that turn reaches"]
        #[doc = "the same model. There is deliberately no fallback to another model when the"]
        #[doc = "chosen one fails — the failure is raised to the caller."]
        readonly model: RuntimeAgentInvocationOptionsModel => "model", "Option::is_none";
        #[doc = "Output ceiling for this invocation only; dropped, like effort, on a model switch."]
        readonly max_tokens: f64 => "maxTokens", "Option::is_none";
        #[doc = "One schema adapter supplies the provider schema and a synchronous runtime validator."]
        readonly structured_output:
            RuntimeAgentInvocationOptionsStructuredOutput
            => "structuredOutput", "Option::is_none";
        #[doc = "strict rejects known text-only models when request history contains images; project permits lossy \
            conversion."]
        readonly image_policy: RuntimeAgentInvocationOptionsImagePolicy => "imagePolicy", "Option::is_none";
        #[doc = "strict rejects models that decline document input when history contains documents; project permits"]
        #[doc = "lossy conversion."]
        readonly document_policy: RuntimeAgentInvocationOptionsDocumentPolicy => "documentPolicy", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly additional_instructions: String => "additionalInstructions", "Option::is_none";
        #[doc = "Include raw span lifecycle events in the public stream for host tracing."]
        readonly include_trace_events: bool => "includeTraceEvents", "Option::is_none";
        readonly on_event:
            JsFn<(Arg<symbols::Event, RuntimeAgentRunEvent>,), RuntimeAgentInvocationOptionsOnEventResult>
            => "onEvent", "Option::is_none";
    }
}
