//! Core contract schema for `agent/loop/types.ts`.

use crate::public_types::contracts::agent::tool::output_budget::types::ToolOutputOverflowPolicy;
use crate::public_types::*;

literals! {
    internal inline TurnBoundsMaxStepsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data TurnBoundsMaxStepsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsMaxToolCallsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

literals! {
    internal inline TurnBoundsOnExhaustedValue {
        ForceFinalAnswer => "force-final-answer",
        Stop => "stop",
        Continue => "continue",
    }
}

union! {
    internal inline data TurnBoundsMaxConsecutiveToolErrorsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsRepeatToolLimitUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsToolCycleLimitUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsMaxTotalTokensUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsMaxTurnDurationMsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data TurnBoundsMaxToolDurationMsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

record! {
    exported named data TurnBounds {
        #[doc = "Model steps before finalization. Default 'auto': no step ceiling; set a number to opt in."]
        readonly max_steps: TurnBoundsMaxStepsUnion => "maxSteps";
        #[doc = "Tool calls per turn. Default 'auto': unlimited and no budget reminders; set a number to opt in."]
        readonly max_tool_calls: TurnBoundsMaxToolCallsUnion => "maxToolCalls";
        #[doc = "Remaining-call counts at which the turn tells the model how much is left."]
        #[doc = ""]
        #[doc = "One reminder per threshold crossed, so a turn that keeps spending keeps"]
        #[doc = "being told — the shape Codex uses for its token budget. A single warning"]
        #[doc = "is not enough: warned once at a quarter left and still exploring at two,"]
        #[doc = "a model hits the wall with no notice and the turn ends in a failed tool"]
        #[doc = "call instead of an answer."]
        #[doc = ""]
        #[doc = "Thresholds outside `1..maxToolCalls - 1` are ignored, so a list written"]
        #[doc = "for a larger budget stays valid. Empty disables the reminders."]
        readonly tool_budget_remind_at: ReadonlyArray<f64> => "toolBudgetRemindAt";
        #[doc = "What a spent budget does to the turn."]
        #[doc = ""]
        #[doc = "- `force-final-answer` (default) — stop dispatching and take one last model"]
        #[doc = "  round for the answer."]
        #[doc = "- `stop` — end the turn where it stands."]
        #[doc = "- `continue` — the tool-call budget stops being a wall and becomes a"]
        #[doc = "  notice: calls keep running, and the turn is bounded by `maxSteps`,"]
        #[doc = "  `maxTotalTokens`, and the run-level ledger limits instead. This is the"]
        #[doc = "  shape both reference harnesses use — neither fails a tool call to"]
        #[doc = "  enforce a budget — and it is the right choice for long research or team"]
        #[doc = "  work, where the useful call is often the last one. Step and loop-guard"]
        #[doc = "  exhaustion still allows one tools-disabled summary. Token and run-level"]
        #[doc = "  limits, or cancellation, never grant an extra model call."]
        readonly on_exhausted: TurnBoundsOnExhaustedValue => "onExhausted";
        #[doc = "Consecutive failed tool steps before the turn stops. Default 'auto': never stops; a reminder is sent \
            at"]
        #[doc = "`consecutiveToolErrorWarningAt`."]
        readonly max_consecutive_tool_errors: TurnBoundsMaxConsecutiveToolErrorsUnion => "maxConsecutiveToolErrors";
        #[doc = "Consecutive failed tool steps before a corrective reminder. Default 4."]
        readonly consecutive_tool_error_warning_at: f64 => "consecutiveToolErrorWarningAt";
        #[doc = "Consecutive identical calls before a corrective reminder."]
        readonly repeat_tool_warning_at: f64 => "repeatToolWarningAt";
        #[doc = "Consecutive identical calls before declining further repetition. Default 'auto': warn only."]
        readonly repeat_tool_limit: TurnBoundsRepeatToolLimitUnion => "repeatToolLimit";
        #[doc = "Repeated step-pattern cycles before a corrective reminder is injected."]
        readonly tool_cycle_warning_at: f64 => "toolCycleWarningAt";
        #[doc = "Repeated step-pattern cycles before further calls in the cycle are declined. Default 'auto': \
            warn only."]
        readonly tool_cycle_limit: TurnBoundsToolCycleLimitUnion => "toolCycleLimit";
        #[doc = "Longest repeating sequence of tool-call steps inspected for cycles."]
        readonly max_tool_cycle_length: f64 => "maxToolCycleLength";
        #[doc = "Maximum aggregate model tokens per turn. Default 'auto' imposes no total-token ceiling."]
        readonly max_total_tokens: TurnBoundsMaxTotalTokensUnion => "maxTotalTokens";
        #[doc = "Stop tool work this many tokens before the hard total to reserve a report."]
        #[doc = "Ignored with maxTotalTokens: 'auto'. Zero disables the reserve."]
        readonly final_report_reserve_tokens: f64 => "finalReportReserveTokens";
        #[doc = "Extra steps a turn may take after its budget forced a final answer, used"]
        #[doc = "only when the caller supplies `RunTurnOptions.finalize` (deep mode does,"]
        #[doc = "defaulting this to 2). In them only the tools it names run, so a run that"]
        #[doc = "answered on its last step can still confirm that answer instead of ending"]
        #[doc = "unconfirmed. Zero (the default) ends the turn at the forced answer."]
        readonly finalize_steps: f64 => "finalizeSteps";
        #[doc = "Wall-clock budget for the turn's work, excluding time spent waiting for a"]
        #[doc = "person. When it passes, the turn stops working and answers from what it"]
        #[doc = "has, like any other spent budget, rather than being cancelled with"]
        #[doc = "nothing. A model round already in flight is not interrupted. Default"]
        #[doc = "'auto' imposes no time budget."]
        readonly max_turn_duration_ms: TurnBoundsMaxTurnDurationMsUnion => "maxTurnDurationMs";
        readonly max_parallel: f64 => "maxParallel";
        #[doc = "Maximum serialized bytes retained for one finalized tool result."]
        readonly max_tool_result_bytes: f64 => "maxToolResultBytes";
        #[doc = "Estimated tokens of text ONE tool result may put in front of the model."]
        #[doc = ""]
        #[doc = "Defaults to 10,000, the same allowance Codex gives a shell call. The byte"]
        #[doc = "cap above is a storage bound measured in megabytes; this is the context"]
        #[doc = "bound, and it is the one that decides whether a turn survives a `cat` of a"]
        #[doc = "generated file. A tool may lower its own share with"]
        #[doc = "`ToolDefinition.maxOutputTokens`."]
        readonly max_tool_result_tokens: f64 => "maxToolResultTokens";
        #[doc = "What happens to a result over that budget. Defaults to `auto`."]
        #[doc = ""]
        #[doc = "`auto` spills when a store is mounted and truncates when none is, so the"]
        #[doc = "cheap path works everywhere and the lossless one turns itself on the"]
        #[doc = "moment it can."]
        readonly tool_result_overflow: ToolOutputOverflowPolicy => "toolResultOverflow";
        #[doc = "End-to-end wall-clock allowance for one tool call. Default 'auto': no deadline; set a number to \
            opt in."]
        readonly max_tool_duration_ms: TurnBoundsMaxToolDurationMsUnion => "maxToolDurationMs";
        #[doc = "Maximum wait after canceling an uncooperative in-process tool."]
        readonly tool_teardown_timeout_ms: f64 => "toolTeardownTimeoutMs";
    }
}

literals! {
    #[doc = "Limits that accept 'auto' resolve to Infinity, so count comparisons never trip."]
    internal named UnlimitedBound {
        MaxToolCalls => "maxToolCalls",
        MaxConsecutiveToolErrors => "maxConsecutiveToolErrors",
        RepeatToolLimit => "repeatToolLimit",
        ToolCycleLimit => "toolCycleLimit",
        MaxToolDurationMs => "maxToolDurationMs",
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxStepsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxToolCallsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxConsecutiveToolErrorsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataRepeatToolLimitUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataToolCycleLimitUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxTotalTokensUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxTurnDurationMsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

union! {
    internal inline data ResolvedTurnBoundsDataMaxToolDurationMsUnion {
        Number(f64),
        Auto(TurnBoundsMaxStepsAutoValue),
    }
}

record! {
    internal inline data ResolvedTurnBoundsData {
        #[doc = "Model steps before finalization. Default 'auto': no step ceiling; set a number to opt in."]
        readonly max_steps: ResolvedTurnBoundsDataMaxStepsUnion => "maxSteps";
        #[doc = "Tool calls per turn. Default 'auto': unlimited and no budget reminders; set a number to opt in."]
        readonly max_tool_calls: f64 => "maxToolCalls";
        #[doc = "Remaining-call counts at which the turn tells the model how much is left."]
        #[doc = ""]
        #[doc = "One reminder per threshold crossed, so a turn that keeps spending keeps"]
        #[doc = "being told — the shape Codex uses for its token budget. A single warning"]
        #[doc = "is not enough: warned once at a quarter left and still exploring at two,"]
        #[doc = "a model hits the wall with no notice and the turn ends in a failed tool"]
        #[doc = "call instead of an answer."]
        #[doc = ""]
        #[doc = "Thresholds outside `1..maxToolCalls - 1` are ignored, so a list written"]
        #[doc = "for a larger budget stays valid. Empty disables the reminders."]
        readonly tool_budget_remind_at: ReadonlyArray<f64> => "toolBudgetRemindAt";
        #[doc = "What a spent budget does to the turn."]
        #[doc = ""]
        #[doc = "- `force-final-answer` (default) — stop dispatching and take one last model"]
        #[doc = "  round for the answer."]
        #[doc = "- `stop` — end the turn where it stands."]
        #[doc = "- `continue` — the tool-call budget stops being a wall and becomes a"]
        #[doc = "  notice: calls keep running, and the turn is bounded by `maxSteps`,"]
        #[doc = "  `maxTotalTokens`, and the run-level ledger limits instead. This is the"]
        #[doc = "  shape both reference harnesses use — neither fails a tool call to"]
        #[doc = "  enforce a budget — and it is the right choice for long research or team"]
        #[doc = "  work, where the useful call is often the last one. Step and loop-guard"]
        #[doc = "  exhaustion still allows one tools-disabled summary. Token and run-level"]
        #[doc = "  limits, or cancellation, never grant an extra model call."]
        readonly on_exhausted: TurnBoundsOnExhaustedValue => "onExhausted";
        #[doc = "Consecutive failed tool steps before the turn stops. Default 'auto': never stops; a reminder is \
            sent at"]
        #[doc = "`consecutiveToolErrorWarningAt`."]
        readonly max_consecutive_tool_errors: f64 => "maxConsecutiveToolErrors";
        #[doc = "Consecutive failed tool steps before a corrective reminder. Default 4."]
        readonly consecutive_tool_error_warning_at: f64 => "consecutiveToolErrorWarningAt";
        #[doc = "Consecutive identical calls before a corrective reminder."]
        readonly repeat_tool_warning_at: f64 => "repeatToolWarningAt";
        #[doc = "Consecutive identical calls before declining further repetition. Default 'auto': warn only."]
        readonly repeat_tool_limit: f64 => "repeatToolLimit";
        #[doc = "Repeated step-pattern cycles before a corrective reminder is injected."]
        readonly tool_cycle_warning_at: f64 => "toolCycleWarningAt";
        #[doc = "Repeated step-pattern cycles before further calls in the cycle are declined. Default 'auto': \
            warn only."]
        readonly tool_cycle_limit: f64 => "toolCycleLimit";
        #[doc = "Longest repeating sequence of tool-call steps inspected for cycles."]
        readonly max_tool_cycle_length: f64 => "maxToolCycleLength";
        #[doc = "Maximum aggregate model tokens per turn. Default 'auto' imposes no total-token ceiling."]
        readonly max_total_tokens: ResolvedTurnBoundsDataMaxTotalTokensUnion => "maxTotalTokens";
        #[doc = "Stop tool work this many tokens before the hard total to reserve a report."]
        #[doc = "Ignored with maxTotalTokens: 'auto'. Zero disables the reserve."]
        readonly final_report_reserve_tokens: f64 => "finalReportReserveTokens";
        #[doc = "Extra steps a turn may take after its budget forced a final answer, used"]
        #[doc = "only when the caller supplies `RunTurnOptions.finalize` (deep mode does,"]
        #[doc = "defaulting this to 2). In them only the tools it names run, so a run that"]
        #[doc = "answered on its last step can still confirm that answer instead of ending"]
        #[doc = "unconfirmed. Zero (the default) ends the turn at the forced answer."]
        readonly finalize_steps: f64 => "finalizeSteps";
        #[doc = "Wall-clock budget for the turn's work, excluding time spent waiting for a"]
        #[doc = "person. When it passes, the turn stops working and answers from what it"]
        #[doc = "has, like any other spent budget, rather than being cancelled with"]
        #[doc = "nothing. A model round already in flight is not interrupted. Default"]
        #[doc = "'auto' imposes no time budget."]
        readonly max_turn_duration_ms: ResolvedTurnBoundsDataMaxTurnDurationMsUnion => "maxTurnDurationMs";
        readonly max_parallel: f64 => "maxParallel";
        #[doc = "Maximum serialized bytes retained for one finalized tool result."]
        readonly max_tool_result_bytes: f64 => "maxToolResultBytes";
        #[doc = "Estimated tokens of text ONE tool result may put in front of the model."]
        #[doc = ""]
        #[doc = "Defaults to 10,000, the same allowance Codex gives a shell call. The byte"]
        #[doc = "cap above is a storage bound measured in megabytes; this is the context"]
        #[doc = "bound, and it is the one that decides whether a turn survives a `cat` of a"]
        #[doc = "generated file. A tool may lower its own share with"]
        #[doc = "`ToolDefinition.maxOutputTokens`."]
        readonly max_tool_result_tokens: f64 => "maxToolResultTokens";
        #[doc = "What happens to a result over that budget. Defaults to `auto`."]
        #[doc = ""]
        #[doc = "`auto` spills when a store is mounted and truncates when none is, so the"]
        #[doc = "cheap path works everywhere and the lossless one turns itself on the"]
        #[doc = "moment it can."]
        readonly tool_result_overflow: ToolOutputOverflowPolicy => "toolResultOverflow";
        #[doc = "End-to-end wall-clock allowance for one tool call. Default 'auto': no deadline; set a number to \
            opt in."]
        readonly max_tool_duration_ms: f64 => "maxToolDurationMs";
        #[doc = "Maximum wait after canceling an uncooperative in-process tool."]
        readonly tool_teardown_timeout_ms: f64 => "toolTeardownTimeoutMs";
    }
}

alias! {
    exported ResolvedTurnBounds = ResolvedTurnBoundsData as And<Omit<TurnBounds, UnlimitedBound>,
        Mapped<symbols::K, UnlimitedBound, f64, true>>;
}

publish_schema! {
    emit {
        link(type_only [[ToolOutputOverflowPolicy]] from "../tool/output-budget.ts");
        link(type_only [[AgentEvent], [AgentMaintenanceEvent], [AssistantContentTiming], [BeforeStepContext],
            [CheckpointContext], [CompactionBackoffReason], [CompactionTrigger], [ExhaustedBudget],
            [RequestErrorContext], [StepDecision], [ToolDeclineReason], [StreamedAssistantTextPhase],
            [StreamedReasoningKind], [TurnEndContext], [TurnEndDecision], [TurnEndReason], [TurnHooks],
            [TurnOutcome]] from "./event-types.ts");
        item(TurnBounds);
        item(UnlimitedBound);
        item(ResolvedTurnBounds);
        link(type_export [[AgentEvent], [AgentMaintenanceEvent], [AssistantContentTiming],
            [BeforeStepContext], [CheckpointContext], [CompactionBackoffReason], [CompactionTrigger],
            [ExhaustedBudget], [RequestErrorContext], [StepDecision], [StreamedAssistantTextPhase],
            [StreamedReasoningKind], [ToolDeclineReason], [TurnEndContext], [TurnEndDecision],
            [TurnEndReason], [TurnHooks], [TurnOutcome]]);
    }
}
