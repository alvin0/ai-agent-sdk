literals! {
    internal inline BeforeStepContextPhaseValue {
        Standard => "standard",
        Process => "process",
        Final => "final",
        ForcedFinal => "forced-final",
    }
}

record! {
    #[doc = "The request number includes retries. The work step stays fixed across retries and advances"]
    #[doc = "against `maxSteps`. A finalizing request can dispatch only the mode's confirmation tools."]
    exported named host BeforeStepContext {
        readonly turn: f64 => "turn";
        #[doc = "Request number in the turn; retried requests take numbers too."]
        readonly step: f64 => "step";
        #[doc = "The work step this request is for, which is what `maxSteps` limits:"]
        #[doc = "retried requests do not advance it. Past `maxSteps` the request is the"]
        #[doc = "forced answer or the finalize window, where tools are not available for"]
        #[doc = "work, so cues tied to a step budget should not be sent there."]
        readonly work_step: f64 => "workStep", "Option::is_none";
        #[doc = "`forced-final`: the tools-off answer a budget forced; `final`: a structured-output finalizer."]
        readonly phase: BeforeStepContextPhaseValue => "phase", "Option::is_none";
        #[doc = "Set in the finalize window, where only the mode's confirmation tool runs."]
        readonly finalizing: Bool<true> => "finalizing", "Option::is_none";
        readonly messages: ReadonlyArray<Message> => "messages";
        readonly snapshot: HistorySnapshot => "snapshot";
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        method emit: JsFn<(Arg<symbols::Event, AgentMaintenanceEvent>,), Promise<Void>> => "emit";
    }
}

literals! {
    internal inline StepDecisionProceedKindValue {
        Proceed => "proceed",
    }
}

record! {
    internal inline data StepDecisionProceedShape {
        readonly kind: StepDecisionProceedKindValue => "kind";
        readonly prepend: ReadonlyArray<Message> => "prepend", "Option::is_none";
        readonly messages: ReadonlyArray<Message> => "messages", "Option::is_none";
    }
}

literals! {
    internal inline StepDecisionRejectKindValue {
        Reject => "reject",
    }
}

record! {
    internal inline data StepDecisionRejectShape {
        readonly kind: StepDecisionRejectKindValue => "kind";
        readonly reason: String => "reason";
    }
}

union! {
    #[doc = "A replacement message list projects the next model request. The history and checkpoint \
        snapshots retain the original messages."]
    exported named data StepDecision {
        Proceed(Box<StepDecisionProceedShape>),
        Reject(Box<StepDecisionRejectShape>),
    }
}

record! {
    #[doc = "Consecutive failures reset when a request succeeds. The retry count tracks grants across the entire turn."]
    exported named host RequestErrorContext {
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
        readonly failure: ModelFailure => "failure";
        #[doc = "Failed model requests in a row in this turn, this one included. A request"]
        #[doc = "that succeeds resets it, so a retry limit read from it applies per outage"]
        #[doc = "rather than to the whole turn."]
        readonly consecutive_failures: f64 => "consecutiveFailures";
        #[doc = "Retries already granted in this turn, across every outage, by whichever"]
        #[doc = "hook granted them (the session's own overflow compaction included)."]
        readonly retries: f64 => "retries";
        readonly snapshot: HistorySnapshot => "snapshot";
        readonly signal: AbortSignal => "signal";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        method emit: JsFn<(Arg<symbols::Event, AgentMaintenanceEvent>,), Promise<Void>> => "emit";
    }
}

literals! {
    internal inline CheckpointContextBeforeModelRequestKindValue {
        BeforeModelRequest => "before-model-request",
    }
}

record! {
    internal inline host CheckpointContextBeforeModelRequestShape {
        readonly kind: CheckpointContextBeforeModelRequestKindValue => "kind";
        readonly request: GenerateOptions => "request";
        readonly snapshot: HistorySnapshot => "snapshot";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly logger: SdkLogger => "logger", "Option::is_none";
    }
}

literals! {
    internal inline CheckpointContextBeforeToolDispatchKindValue {
        BeforeToolDispatch => "before-tool-dispatch",
    }
}

literals! {
    internal inline CheckpointContextBeforeToolDispatchParentCallIdKeyValue {
        CallId => "callId",
    }
}

record! {
    internal inline host CheckpointContextBeforeToolDispatchShape {
        readonly kind: CheckpointContextBeforeToolDispatchKindValue => "kind";
        readonly call: ToolCallRequest => "call";
        readonly snapshot: HistorySnapshot => "snapshot";
        readonly parent_call_id: Index<ToolCallRequest,
            CheckpointContextBeforeToolDispatchParentCallIdKeyValue> => "parentCallId", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        readonly logger: SdkLogger => "logger", "Option::is_none";
    }
}

union! {
    #[doc = "A nested tool dispatch carries its program's call ID in `parentCallId`."]
    exported named host CheckpointContext {
        BeforeModelRequest(Box<CheckpointContextBeforeModelRequestShape>),
        BeforeToolDispatch(Box<CheckpointContextBeforeToolDispatchShape>),
    }
}

record! {
    exported named host TurnEndContext {
        readonly outcome: TurnOutcome => "outcome";
        readonly snapshot: HistorySnapshot => "snapshot";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "True when the loop still has capacity to consume context appended by this hook."]
        readonly can_continue: bool => "canContinue";
    }
}

literals! {
    internal inline TurnEndDecisionYieldKindValue {
        Yield => "yield",
    }
}

record! {
    internal inline data TurnEndDecisionYieldShape {
        readonly kind: TurnEndDecisionYieldKindValue => "kind";
    }
}

literals! {
    internal inline TurnEndDecisionContinueKindValue {
        Continue => "continue",
    }
}

record! {
    internal inline data TurnEndDecisionContinueShape {
        readonly kind: TurnEndDecisionContinueKindValue => "kind";
        readonly messages: ReadonlyArray<UserMessage> => "messages";
    }
}

union! {
    #[doc = "Continuation adds application-sourced messages within the remaining turn budget."]
    exported named data TurnEndDecision {
        Yield(Box<TurnEndDecisionYieldShape>),
        Continue(Box<TurnEndDecisionContinueShape>),
    }
}

record! {
    internal inline data TurnHooksAfterToolBatchCallsItemShape {
        readonly tool_name: String => "toolName";
        readonly tool_call_id: ToolCallId => "toolCallId";
        readonly is_error: bool => "isError";
    }
}

union! {
    internal inline host TurnHooksAfterToolBatchResultUnion {
        Void(Void),
        Promise(Promise<Void>),
    }
}

union! {
    internal inline data TurnHooksBeforeCompletionResultPromiseValueUnion {
        Void(Void),
        TurnEndDecision(Box<TurnEndDecision>),
    }
}

union! {
    internal inline host TurnHooksBeforeCompletionResultUnion {
        Promise(Promise<TurnHooksBeforeCompletionResultPromiseValueUnion>),
        Void(Void),
        TurnEndDecision(Box<TurnEndDecision>),
    }
}

record! {
    internal inline data TurnHooksOnTerminalRecoveryCtxEvidenceItemShape {
        readonly tool_name: String => "toolName";
        readonly text: String => "text";
    }
}

record! {
    internal inline data TurnHooksOnTerminalRecoveryCtxShape {
        readonly reason: TurnEndReason => "reason";
        readonly text: String => "text";
        readonly default_text: String => "defaultText";
        readonly evidence: ReadonlyArray<TurnHooksOnTerminalRecoveryCtxEvidenceItemShape> => "evidence";
    }
}

union! {
    internal inline host TurnHooksBeforeStepResultUnion {
        Promise(Promise<StepDecision>),
        StepDecision(Box<StepDecision>),
    }
}

literals! {
    internal inline TurnHooksOnRequestErrorResultPromiseValueValue {
        Retry => "retry",
        Fail => "fail",
    }
}

literals! {
    internal inline TurnHooksOnRequestErrorResultRetryValue {
        Retry => "retry",
    }
}

literals! {
    internal inline TurnHooksOnRequestErrorResultFailValue {
        Fail => "fail",
    }
}

union! {
    internal inline host TurnHooksOnRequestErrorResultUnion {
        Promise(Promise<TurnHooksOnRequestErrorResultPromiseValueValue>),
        Retry(TurnHooksOnRequestErrorResultRetryValue),
        Fail(TurnHooksOnRequestErrorResultFailValue),
    }
}

union! {
    internal inline host TurnHooksCheckpointResultUnion {
        Promise(Promise<Void>),
        Void(Void),
    }
}

union! {
    internal inline data TurnHooksOnTurnEndResultPromiseValueUnion {
        Void(Void),
        TurnEndDecision(Box<TurnEndDecision>),
    }
}

union! {
    internal inline host TurnHooksOnTurnEndResultUnion {
        Promise(Promise<TurnHooksOnTurnEndResultPromiseValueUnion>),
        Void(Void),
        TurnEndDecision(Box<TurnEndDecision>),
    }
}

record! {
    exported named host TurnHooks {
        readonly after_tool_batch: JsFn<(Arg<symbols::Calls,
            ReadonlyArray<TurnHooksAfterToolBatchCallsItemShape>>, Arg<symbols::Signal, AbortSignal>,),
            TurnHooksAfterToolBatchResultUnion> => "afterToolBatch", "Option::is_none";
        #[doc = "Application completion gate, called only for a voluntary model stop while"]
        #[doc = "capacity remains, before empty-answer terminal recovery and onTurnEnd."]
        #[doc = "Return app context to continue within this run, including a commentary-only stop."]
        readonly before_completion: JsFn<(Arg<symbols::Ctx, TurnEndContext>,),
            TurnHooksBeforeCompletionResultUnion> => "beforeCompletion", "Option::is_none";
        #[doc = "Enables terminal recovery for a user-facing turn and synchronously formats"]
        #[doc = "its provider-free report. A thrown or empty formatter uses the default."]
        #[doc = "Machine/structured consumers without this policy retain failure semantics."]
        readonly on_terminal_recovery: JsFn<(Arg<symbols::Ctx, TurnHooksOnTerminalRecoveryCtxShape>,),
            String> => "onTerminalRecovery", "Option::is_none";
        readonly before_step: JsFn<(Arg<symbols::Ctx, BeforeStepContext>,), TurnHooksBeforeStepResultUnion>
            => "beforeStep", "Option::is_none";
        readonly on_request_error: JsFn<(Arg<symbols::Ctx, RequestErrorContext>,),
            TurnHooksOnRequestErrorResultUnion> => "onRequestError", "Option::is_none";
        #[doc = "A turn-end hook can yield or continue while capacity remains."]
        readonly checkpoint: JsFn<(Arg<symbols::Ctx, CheckpointContext>,), TurnHooksCheckpointResultUnion> =>
            "checkpoint", "Option::is_none";
        readonly on_turn_end: JsFn<(Arg<symbols::Ctx, TurnEndContext>,), TurnHooksOnTurnEndResultUnion> =>
            "onTurnEnd", "Option::is_none";
    }
}
