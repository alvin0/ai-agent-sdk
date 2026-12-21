literals! {
    #[doc = "The time budget counts work time. When it runs out, the loop answers from the evidence collected so far."]
    exported named ExhaustedBudget {
        Steps => "steps",
        ToolCalls => "tool-calls",
        ConsecutiveToolErrors => "consecutive-tool-errors",
        RepeatedToolCall => "repeated-tool-call",
        ToolCallCycle => "tool-call-cycle",
        Tokens => "tokens",
        Time => "time",
    }
}

literals! {
    internal inline ToolDeclineReasonUsageRequiredValue {
        UsageRequired => "usage-required",
    }
}

union! {
    #[doc = "Why a call the model asked for was not run."]
    #[doc = ""]
    #[doc = "A declined call is not a failed call: nothing broke, the loop simply refused"]
    #[doc = "to spend more on exploration. The distinction matters to the model, which"]
    #[doc = "answers a failure by retrying and a refusal by finishing."]
    exported named data ToolDeclineReason {
        ExhaustedBudget(Box<ExhaustedBudget>),
        UsageRequired(ToolDeclineReasonUsageRequiredValue),
    }
}

literals! {
    internal inline TurnEndReasonCompletedKindValue {
        Completed => "completed",
    }
}

record! {
    internal inline data TurnEndReasonCompletedShape {
        readonly kind: TurnEndReasonCompletedKindValue => "kind";
    }
}

literals! {
    internal inline TurnEndReasonConcludedByToolKindValue {
        ConcludedByTool => "concluded-by-tool",
    }
}

record! {
    internal inline data TurnEndReasonConcludedByToolShape {
        readonly kind: TurnEndReasonConcludedByToolKindValue => "kind";
        readonly tool_name: String => "toolName";
    }
}

literals! {
    internal inline TurnEndReasonBudgetExhaustedKindValue {
        BudgetExhausted => "budget-exhausted",
    }
}

literals! {
    internal inline TurnEndReasonBudgetExhaustedTriggerValue {
        ReportReserve => "report-reserve",
    }
}

record! {
    internal inline data TurnEndReasonBudgetExhaustedShape {
        readonly kind: TurnEndReasonBudgetExhaustedKindValue => "kind";
        readonly budget: ExhaustedBudget => "budget";
        readonly forced_final_answer: bool => "forcedFinalAnswer";
        readonly trigger: TurnEndReasonBudgetExhaustedTriggerValue => "trigger", "Option::is_none";
    }
}

literals! {
    internal inline TurnEndReasonMaxTokensKindValue {
        MaxTokens => "max-tokens",
    }
}

record! {
    internal inline data TurnEndReasonMaxTokensShape {
        readonly kind: TurnEndReasonMaxTokensKindValue => "kind";
    }
}

literals! {
    internal inline TurnEndReasonUsageUnavailableKindValue {
        UsageUnavailable => "usage-unavailable",
    }
}

record! {
    internal inline data TurnEndReasonUsageUnavailableShape {
        readonly kind: TurnEndReasonUsageUnavailableKindValue => "kind";
        readonly model_call_id: String => "modelCallId";
    }
}

literals! {
    internal inline TurnEndReasonAbortedKindValue {
        Aborted => "aborted",
    }
}

record! {
    internal inline data TurnEndReasonAbortedShape {
        readonly kind: TurnEndReasonAbortedKindValue => "kind";
    }
}

literals! {
    internal inline TurnEndReasonErrorKindValue {
        Error => "error",
    }
}

record! {
    internal inline data TurnEndReasonErrorShape {
        readonly kind: TurnEndReasonErrorKindValue => "kind";
        readonly failure: ModelFailure => "failure";
    }
}

union! {
    exported named data TurnEndReason {
        Completed(Box<TurnEndReasonCompletedShape>),
        ConcludedByTool(Box<TurnEndReasonConcludedByToolShape>),
        BudgetExhausted(Box<TurnEndReasonBudgetExhaustedShape>),
        MaxTokens(Box<TurnEndReasonMaxTokensShape>),
        UsageUnavailable(Box<TurnEndReasonUsageUnavailableShape>),
        Aborted(Box<TurnEndReasonAbortedShape>),
        Error(Box<TurnEndReasonErrorShape>),
    }
}

record! {
    #[doc = "A yielded turn paused for external work. Its usage report includes every logical model call."]
    exported named data TurnOutcome {
        #[doc = "The host yielded this turn for external work; it is not a final answer."]
        readonly yielded: Bool<true> => "yielded", "Option::is_none";
        readonly reason: TurnEndReason => "reason";
        readonly text: String => "text";
        readonly steps: f64 => "steps";
        #[doc = "Exact legacy aggregate; absent whenever any possibly-billed call lacks authoritative usage."]
        readonly usage: TokenUsage => "usage", "Option::is_none";
        #[doc = "Canonical coverage-aware usage for every logical model call in this turn."]
        readonly usage_report: RunUsageReport => "usageReport";
        readonly tool_calls: f64 => "toolCalls";
        readonly trace_id: String => "traceId";
    }
}

record! {
    internal named data Traced {
        readonly trace: TraceRef => "trace";
    }
}

literals! {
    exported named AssistantContentTiming {
        Standalone => "standalone",
        BeforeTools => "before-tools",
        AfterTools => "after-tools",
        BetweenTools => "between-tools",
    }
}

literals! {
    internal inline StreamedAssistantTextPhaseUnknownValue {
        Unknown => "unknown",
    }
}

union! {
    exported named data StreamedAssistantTextPhase {
        AssistantTextPhase(Box<AssistantTextPhase>),
        Unknown(StreamedAssistantTextPhaseUnknownValue),
    }
}

union! {
    #[doc = "A reasoning delta's source; `unknown` when the provider did not say, never a guess."]
    exported named data StreamedReasoningKind {
        ReasoningKind(Box<ReasoningKind>),
        Unknown(StreamedAssistantTextPhaseUnknownValue),
    }
}

literals! {
    exported named CompactionTrigger {
        Pressure => "pressure",
        ContextOverflow => "context-overflow",
        Manual => "manual",
    }
}
