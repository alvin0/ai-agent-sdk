use super::*;

record! {
    exported named data RuntimeAgentRunEventContext {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly run_id: String => "runId";
        readonly trace_id: String => "traceId";
        readonly sequence: f64 => "sequence";
    }
}

exception! {
    internal PublicContentEvent = AgentRunEvent;
    conditional => r#"AgentRunEvent extends infer E
  ? E extends { type:
      'text-end'
      | 'image-delta'
      | 'assistant-message'
      | 'assistant-replacement'
      | 'compaction-start'
      | 'compaction-end'
      | 'turn-start'
      | 'step-start'
      | 'step-end'
      | 'assistant-text'
      | 'assistant-reasoning'
      | 'reasoning-delta'
      | 'hook-system-message'
    }
    ? Omit<E, 'trace'> & { readonly blockId?: string } : never
  : never"#
}

literals! {
    internal inline PublicTraceEventArgument2Type {
        SpanStart => "span-start",
        SpanEnd => "span-end",
    }
}

record! {
    internal inline data PublicTraceEventArgument2 {
        mutable r#type: PublicTraceEventArgument2Type => "type";
    }
}

alias! {
    internal PublicTraceEvent = Extract<AgentRunEvent, PublicTraceEventArgument2>;
}

literals! {
    internal inline RuntimeAgentEventCommentaryDeltaType {
        CommentaryDelta => "commentary-delta",
    }
}

record! {
    internal inline data RuntimeAgentEventCommentaryDelta {
        readonly r#type: RuntimeAgentEventCommentaryDeltaType => "type";
        readonly text: String => "text";
        readonly index: f64 => "index";
        readonly block_id: String => "blockId";
        readonly phase: CompositionImportedStreamedAssistantTextPhase => "phase";
    }
}

literals! {
    internal inline RuntimeAgentEventAssistantDeltaType {
        AssistantDelta => "assistant-delta",
    }
}

record! {
    internal inline data RuntimeAgentEventAssistantDelta {
        readonly r#type: RuntimeAgentEventAssistantDeltaType => "type";
        readonly text: String => "text";
        readonly index: f64 => "index";
        readonly block_id: String => "blockId";
        readonly phase: CompositionImportedStreamedAssistantTextPhase => "phase";
    }
}

literals! {
    internal inline RuntimeAgentEventToolCallType {
        ToolCall => "tool-call",
    }
}

record! {
    internal inline data RuntimeAgentEventToolCall {
        readonly r#type: RuntimeAgentEventToolCallType => "type";
        readonly call_id: String => "callId";
        readonly name: String => "name";
        readonly input: Unknown => "input";
    }
}

literals! {
    internal inline RuntimeAgentEventToolResultType {
        ToolResult => "tool-result",
    }
}

literals! {
    internal inline RuntimeAgentEventToolResultStatus {
        Completed => "completed",
        Failed => "failed",
        Aborted => "aborted",
        Rejected => "rejected",
        Declined => "declined",
    }
}

record! {
    internal inline data RuntimeAgentEventToolResult {
        readonly r#type: RuntimeAgentEventToolResultType => "type";
        readonly call_id: String => "callId";
        readonly name: String => "name";
        readonly status: RuntimeAgentEventToolResultStatus => "status";
        readonly output: Unknown => "output";
    }
}

literals! {
    internal inline RuntimeAgentEventAssistantNativeToolType {
        AssistantNativeTool => "assistant-native-tool",
    }
}

literals! {
    internal inline RuntimeAgentEventAssistantNativeToolStatus {
        Started => "started",
        Completed => "completed",
        Failed => "failed",
        Unknown => "unknown",
    }
}

record! {
    internal inline data RuntimeAgentEventAssistantNativeTool {
        readonly r#type: RuntimeAgentEventAssistantNativeToolType => "type";
        readonly call_id: String => "callId";
        readonly provider: String => "provider";
        readonly name: String => "name";
        readonly status: RuntimeAgentEventAssistantNativeToolStatus => "status";
        readonly input: JsonValue => "input", "Option::is_none";
        readonly output: JsonValue => "output", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAgentEventApprovalRequestType {
        ApprovalRequest => "approval-request",
    }
}

record! {
    internal inline data RuntimeAgentEventApprovalRequest {
        readonly r#type: RuntimeAgentEventApprovalRequestType => "type";
        readonly request: ApprovalRequest => "request";
    }
}

literals! {
    internal inline RuntimeAgentEventUserInputRequestType {
        UserInputRequest => "user-input-request",
    }
}

record! {
    internal inline data RuntimeAgentEventUserInputRequest {
        readonly r#type: RuntimeAgentEventUserInputRequestType => "type";
        readonly request: UserInputRequest => "request";
    }
}

literals! {
    internal inline RuntimeAgentEventUserInputResponseType {
        UserInputResponse => "user-input-response",
    }
}

record! {
    internal inline data RuntimeAgentEventUserInputResponse {
        readonly r#type: RuntimeAgentEventUserInputResponseType => "type";
        readonly request_id: String => "requestId";
        readonly response: UserInputDecision => "response";
    }
}

literals! {
    internal inline RuntimeAgentEventUsageType {
        Usage => "usage",
    }
}

literals! {
    internal inline RuntimeAgentEventUsageUsageKey {
        Usage => "usage",
    }
}

record! {
    internal inline data RuntimeAgentEventUsage {
        readonly r#type: RuntimeAgentEventUsageType => "type";
        readonly usage: Index<RuntimeRunReport, RuntimeAgentEventUsageUsageKey> => "usage";
        readonly report: RuntimeRunReport => "report";
    }
}

literals! {
    internal inline RuntimeAgentEventUsageProgressType {
        UsageProgress => "usage-progress",
    }
}

record! {
    internal inline data RuntimeAgentEventUsageProgress {
        readonly r#type: RuntimeAgentEventUsageProgressType => "type";
        readonly usage: CompositionImportedUsageCounters => "usage";
        readonly attempt_id: String => "attemptId", "Option::is_none";
    }
}

literals! {
    internal inline RuntimeAgentEventErrorType {
        Error => "error",
    }
}

literals! {
    internal inline RuntimeAgentEventErrorErrorSourceKey {
        Errors => "errors",
    }
}

record! {
    internal inline data RuntimeAgentEventError {
        readonly r#type: RuntimeAgentEventErrorType => "type";
        readonly error: Index<Index<RuntimeRunReport, RuntimeAgentEventErrorErrorSourceKey>, f64> => "error";
        readonly report: RuntimeRunReport => "report";
    }
}

union! {
    internal inline data RuntimeAgentEventPayload
        fallback [External(DataRef<(PublicContentEvent, PublicTraceEvent)>)
            as Either<PublicContentEvent, PublicTraceEvent>] {
        CommentaryDelta(RuntimeAgentEventCommentaryDelta),
        AssistantDelta(RuntimeAgentEventAssistantDelta),
        ToolCall(RuntimeAgentEventToolCall),
        ToolResult(RuntimeAgentEventToolResult),
        AssistantNativeTool(RuntimeAgentEventAssistantNativeTool),
        ApprovalRequest(RuntimeAgentEventApprovalRequest),
        UserInputRequest(RuntimeAgentEventUserInputRequest),
        UserInputResponse(RuntimeAgentEventUserInputResponse),
        Usage(RuntimeAgentEventUsage),
        UsageProgress(RuntimeAgentEventUsageProgress),
        Error(RuntimeAgentEventError),
    }
}

alias! {
    exported RuntimeAgentRunEvent = And<RuntimeAgentRunEventContext, RuntimeAgentEventPayload>;
}

literals! {
    internal inline RuntimeAgentResponseStopReasonKey {
        Kind => "kind",
    }
}

literals! {
    internal inline RuntimeAgentResponseUsageKey {
        Usage => "usage",
    }
}

record! {
    exported named data RuntimeAgentResponse {
        #[doc = "Objective completion, independent of report.status (execution status)."]
        readonly completed: bool => "completed";
        #[doc = "Terminal control-flow reason; deep mode can stop without an accepted"]
        #[doc = "submission. Not a success signal: a deep run that confirmed a forced answer"]
        #[doc = "is `completed` with `budget-exhausted` here. Use `completed` for success."]
        readonly stop_reason:
            Index<CompositionImportedTurnEndReason, RuntimeAgentResponseStopReasonKey>
            => "stopReason";
        #[doc = "The full terminal reason behind `stopReason`: which budget ran out, whether"]
        #[doc = "a final answer was forced, or which tool concluded the turn. Hosts need it"]
        #[doc = "to tell a person (or an operator) why a run stopped short."]
        readonly end_reason: CompositionImportedTurnEndReason => "endReason";
        readonly run_id: String => "runId";
        readonly trace_id: String => "traceId";
        readonly text: String => "text";
        readonly output: JsonValue => "output", "Option::is_none";
        readonly message: Message => "message", "Option::is_none";
        #[doc = "Full usage provenance; use `getUsageTotals(response.usage)` for stable normalized counters."]
        readonly usage: Index<RuntimeRunReport, RuntimeAgentResponseUsageKey> => "usage";
        readonly report: RuntimeRunReport => "report";
    }
}

record! {
    exported named host RuntimeAgentRunHandle
        extends [AsyncIterable<RuntimeAgentRunEvent>] {
        readonly run_id: String => "runId";
        #[doc = "Settles after run cleanup; the session can be reused unless it or its runtime is closed."]
        readonly result: Promise<RuntimeAgentResponse> => "result";
        readonly report: Promise<RuntimeRunReport> => "report";
        method abort: JsFn<(OptArg<symbols::Reason, Unknown>,), Void> => "abort";
    }
}

record! {
    exported named data RuntimeAgentSessionSnapshot
        extends [AgentSessionSnapshot]
        flatten [base: AgentSessionSnapshot] {
        readonly memory_binding_id: String => "memoryBindingId", "Option::is_none";
    }
}
