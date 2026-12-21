literals! {
    internal inline TurnStartEventTypeValue {
        TurnStart => "turn-start",
    }
}

record! {
    internal inline data TurnStartEventShape {
        readonly r#type: TurnStartEventTypeValue => "type";
        readonly turn: f64 => "turn";
    }
}

literals! {
    internal inline StepStartEventTypeValue {
        StepStart => "step-start",
    }
}

record! {
    internal inline data StepStartEventShape {
        readonly r#type: StepStartEventTypeValue => "type";
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
        readonly forced_final: Bool<true> => "forcedFinal", "Option::is_none";
    }
}

literals! {
    internal inline TextDeltaEventTypeValue {
        TextDelta => "text-delta",
    }
}

record! {
    internal inline data TextDeltaEventShape {
        readonly r#type: TextDeltaEventTypeValue => "type";
        readonly index: f64 => "index";
        readonly text: String => "text";
        readonly phase: StreamedAssistantTextPhase => "phase";
    }
}

literals! {
    internal inline TextEndEventTypeValue {
        TextEnd => "text-end",
    }
}

record! {
    internal inline data TextEndEventShape {
        readonly r#type: TextEndEventTypeValue => "type";
        readonly index: f64 => "index";
        readonly text: String => "text";
        readonly phase: AssistantTextPhase => "phase";
        readonly incomplete: Bool<true> => "incomplete", "Option::is_none";
    }
}

literals! {
    internal inline ReasoningDeltaEventTypeValue {
        ReasoningDelta => "reasoning-delta",
    }
}

record! {
    internal inline data ReasoningDeltaEventShape {
        readonly r#type: ReasoningDeltaEventTypeValue => "type";
        readonly index: f64 => "index";
        readonly text: String => "text";
        readonly reasoning_kind: StreamedReasoningKind => "reasoningKind";
    }
}

literals! {
    internal inline ImageDeltaEventTypeValue {
        ImageDelta => "image-delta",
    }
}

record! {
    internal inline data ImageDeltaEventShape {
        readonly r#type: ImageDeltaEventTypeValue => "type";
        readonly item_id: String => "itemId";
        readonly data: String => "data";
        readonly media_type: ImageMediaType => "mediaType";
        readonly partial_index: f64 => "partialIndex", "Option::is_none";
    }
}

literals! {
    internal inline AssistantMessageEventTypeValue {
        AssistantMessage => "assistant-message",
    }
}

record! {
    internal inline data AssistantMessageEventShape {
        readonly r#type: AssistantMessageEventTypeValue => "type";
        readonly message: Message => "message";
    }
}

literals! {
    internal inline AssistantTextEventTypeValue {
        AssistantText => "assistant-text",
    }
}

record! {
    internal inline data AssistantTextEventShape {
        readonly r#type: AssistantTextEventTypeValue => "type";
        readonly message_id: MessageId => "messageId";
        readonly text: String => "text";
        readonly phase: AssistantTextPhase => "phase";
        readonly timing: AssistantContentTiming => "timing";
        readonly tool_call_ids: ReadonlyArray<ToolCallId> => "toolCallIds";
        readonly after_tool_call_ids: ReadonlyArray<ToolCallId> => "afterToolCallIds";
    }
}

literals! {
    internal inline AssistantNativeToolEventTypeValue {
        AssistantNativeTool => "assistant-native-tool",
    }
}

record! {
    internal inline data AssistantNativeToolEventShape {
        readonly r#type: AssistantNativeToolEventTypeValue => "type";
        readonly message_id: MessageId => "messageId";
        readonly call: NativeToolCallBlock => "call";
    }
}

literals! {
    internal inline AssistantReasoningEventTypeValue {
        AssistantReasoning => "assistant-reasoning",
    }
}

record! {
    internal inline data AssistantReasoningEventShape {
        readonly r#type: AssistantReasoningEventTypeValue => "type";
        readonly message_id: MessageId => "messageId";
        readonly text: String => "text";
        readonly reasoning_kind: StreamedReasoningKind => "reasoningKind";
        readonly timing: AssistantContentTiming => "timing";
        readonly tool_call_ids: ReadonlyArray<ToolCallId> => "toolCallIds";
        readonly after_tool_call_ids: ReadonlyArray<ToolCallId> => "afterToolCallIds";
    }
}

literals! {
    internal inline ToolCallEventTypeValue {
        ToolCall => "tool-call",
    }
}

record! {
    internal inline data ToolCallEventShape {
        readonly r#type: ToolCallEventTypeValue => "type";
        readonly call: ToolCallRequest => "call";
    }
}

literals! {
    internal inline ToolResultEventTypeValue {
        ToolResult => "tool-result",
    }
}

record! {
    internal inline data ToolResultEventShape {
        readonly r#type: ToolResultEventTypeValue => "type";
        readonly call: ToolCallRequest => "call";
        readonly result: ToolExecutionResult => "result";
        readonly declined: Bool<true> => "declined", "Option::is_none";
        readonly recovered: Bool<true> => "recovered", "Option::is_none";
        readonly dispatched: Bool<false> => "dispatched", "Option::is_none";
    }
}

literals! {
    internal inline ApprovalRequestEventTypeValue {
        ApprovalRequest => "approval-request",
    }
}

record! {
    internal inline data ApprovalRequestEventShape {
        readonly r#type: ApprovalRequestEventTypeValue => "type";
        readonly request: ApprovalRequest => "request";
    }
}

literals! {
    internal inline UsageEventTypeValue {
        Usage => "usage",
    }
}

record! {
    internal inline data UsageEventShape {
        readonly r#type: UsageEventTypeValue => "type";
        readonly usage: TokenUsage => "usage";
    }
}

literals! {
    internal inline UsageProgressEventTypeValue {
        UsageProgress => "usage-progress",
    }
}

record! {
    internal inline data UsageProgressEventShape {
        readonly r#type: UsageProgressEventTypeValue => "type";
        readonly usage: ImportedUsageCounters => "usage";
        readonly attempt_id: String => "attemptId", "Option::is_none";
    }
}

literals! {
    internal inline StepEndEventTypeValue {
        StepEnd => "step-end",
    }
}

record! {
    internal inline data StepEndEventShape {
        readonly r#type: StepEndEventTypeValue => "type";
        readonly turn: f64 => "turn";
        readonly step: f64 => "step";
    }
}

literals! {
    internal inline TurnEndEventTypeValue {
        TurnEnd => "turn-end",
    }
}

record! {
    internal inline data TurnEndEventShape {
        readonly r#type: TurnEndEventTypeValue => "type";
        readonly outcome: TurnOutcome => "outcome";
    }
}

union! {
    exported named data AgentEvent {
        TraceEvent(Box<TraceEvent>),
        Maintenance(Box<Group<And<AgentMaintenanceEvent, Traced>>>),
        TurnStart(Box<Group<And<TurnStartEventShape, Traced>>>),
        StepStart(Box<Group<And<StepStartEventShape, Traced>>>),
        TextDelta(Box<Group<And<TextDeltaEventShape, Traced>>>),
        TextEnd(Box<Group<And<TextEndEventShape, Traced>>>),
        ReasoningDelta(Box<Group<And<ReasoningDeltaEventShape, Traced>>>),
        ImageDelta(Box<Group<And<ImageDeltaEventShape, Traced>>>),
        AssistantMessage(Box<Group<And<AssistantMessageEventShape, Traced>>>),
        AssistantText(Box<Group<And<AssistantTextEventShape, Traced>>>),
        AssistantNativeTool(Box<Group<And<AssistantNativeToolEventShape, Traced>>>),
        AssistantReasoning(Box<Group<And<AssistantReasoningEventShape, Traced>>>),
        ToolCall(Box<Group<And<ToolCallEventShape, Traced>>>),
        ToolResult(Box<Group<And<ToolResultEventShape, Traced>>>),
        ApprovalRequest(Box<Group<And<ApprovalRequestEventShape, Traced>>>),
        Usage(Box<Group<And<UsageEventShape, Traced>>>),
        UsageProgress(Box<Group<And<UsageProgressEventShape, Traced>>>),
        StepEnd(Box<Group<And<StepEndEventShape, Traced>>>),
        TurnEnd(Box<Group<And<TurnEndEventShape, Traced>>>),
    }
}
