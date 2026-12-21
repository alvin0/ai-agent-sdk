//! Core contract schema for `agent/loop/turn/state.ts`.

use crate::public_types::*;
native_use!(
    crate::public_types::contracts::agent::r#loop::turn::final_round::FinalRoundContext as FinalRoundContextContract
);
use crate::public_types::contracts::agent::context::types::ContextToolTouch;
use crate::public_types::contracts::agent::r#loop::event_types::ExhaustedBudget;
use crate::public_types::contracts::agent::r#loop::event_types::TurnOutcome;
use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::message::value::Message;
projected_ref!(ImportedFinalRoundContext => "FinalRoundContext" from "./final-round.ts" = FinalRoundContextContract);
schema_ref!(host ToolProgress => "ToolProgress");
schema_ref!(host ProgramResultStore => "ProgramResultStore");

alias! {
    internal FinalRoundContext = ImportedFinalRoundContext;
}

query!(TypeOfCreateTurnClock = JsRef<symbols::CreateTurnClock> => "createTurnClock");

literals! {
    internal inline TurnStatePart3Argument2Value {
        Bounds => "bounds",
        ConsecutiveErrors => "consecutiveErrors",
        LastRepeat => "lastRepeat",
        SuccessfulCalls => "successfulCalls",
    }
}

literals! {
    internal inline TurnStatePart4ReasonIndexedAccessTypeKeyValue {
        Reason => "reason",
    }
}

union! {
    internal inline data TurnStatePart4ReasonUnion {
        IndexedAccessType(Index<TurnOutcome, TurnStatePart4ReasonIndexedAccessTypeKeyValue>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TurnStatePart4UsageStopUnion {
        IndexedAccessType(Index<TurnOutcome, TurnStatePart4ReasonIndexedAccessTypeKeyValue>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TurnStatePart4FinalizeUntilUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TurnStatePart4FinalizeReasonUnion {
        ExhaustedBudget(Box<ExhaustedBudget>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TurnStatePart4FinalizePromptSeqUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

literals! {
    internal inline TurnStatePart4FinalizeOriginExtractArgument2KindValue {
        BudgetExhausted => "budget-exhausted",
        Completed => "completed",
    }
}

record! {
    internal inline data TurnStatePart4FinalizeOriginExtractArgument2Shape {
        mutable kind: TurnStatePart4FinalizeOriginExtractArgument2KindValue => "kind";
    }
}

union! {
    internal inline data TurnStatePart4FinalizeOriginUnion {
        Extract(Box<Extract<Index<TurnOutcome, TurnStatePart4ReasonIndexedAccessTypeKeyValue>,
            TurnStatePart4FinalizeOriginExtractArgument2Shape>>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data TurnStatePart4ForcedMessageUnion {
        Message(Box<Message>),
        Undefined(Undefined),
    }
}

query!(TypeOfCaptureProgramGrants = JsRef<symbols::CaptureProgramGrants> => "captureProgramGrants");

union! {
    internal inline host TurnStatePart4ProgramsUnion {
        ReturnType(Box<ReturnType<TypeOfCaptureProgramGrants>>),
        Undefined(Undefined),
    }
}

union! {
    internal inline host TurnStatePart4ProgramResultsUnion {
        ProgramResultStore(Box<ProgramResultStore>),
        Undefined(Undefined),
    }
}

literals! {
    internal inline TurnStatePart4ProgramCatalogKeyValue {
        Tools => "tools",
    }
}

query!(TypeOfCreateTurnContextSections = JsRef<symbols::CreateTurnContextSections> => "createTurnContextSections");

union! {
    internal inline data TurnStatePart4TurnOperationIdUnion {
        String(String),
        Undefined(Undefined),
    }
}

record! {
    internal inline host TurnStatePart4Shape {
        mutable trace_id: String => "traceId";
        mutable started_at: String => "startedAt";
        mutable reason: TurnStatePart4ReasonUnion => "reason";
        mutable usage_stop: TurnStatePart4UsageStopUnion => "usageStop";
        mutable max_total_tokens: f64 => "maxTotalTokens";
        mutable max_steps: f64 => "maxSteps";
        mutable max_turn_duration_ms: f64 => "maxTurnDurationMs";
        mutable work_steps: JsFn<(), f64> => "workSteps";
        mutable budget_reminders: Vec<f64> => "budgetReminders";
        mutable budget_reminders_sent: f64 => "budgetRemindersSent";
        mutable over_budget_notices_sent: f64 => "overBudgetNoticesSent";
        mutable step_reminder_sent: bool => "stepReminderSent";
        mutable token_reminders_sent: f64 => "tokenRemindersSent";
        mutable append_budget_notice: JsFn<(Arg<symbols::Text, String>,), Void> => "appendBudgetNotice";
        mutable finalize_until: TurnStatePart4FinalizeUntilUnion => "finalizeUntil";
        mutable finalize_reason: TurnStatePart4FinalizeReasonUnion => "finalizeReason";
        mutable finalize_prompt_seq: TurnStatePart4FinalizePromptSeqUnion => "finalizePromptSeq";
        mutable finalize_origin: TurnStatePart4FinalizeOriginUnion => "finalizeOrigin";
        mutable forced_text: String => "forcedText";
        mutable forced_message: TurnStatePart4ForcedMessageUnion => "forcedMessage";
        mutable finalize_tools: Set<String> => "finalizeTools";
        mutable final_context: FinalRoundContext => "finalContext";
        mutable tool_calls: f64 => "toolCalls";
        mutable action_steps: Vec<String> => "actionSteps";
        mutable recovered_replan_keys: Set<String> => "recoveredReplanKeys";
        mutable callable_tools: bool => "callableTools";
        mutable dedicated_final_output: bool => "dedicatedFinalOutput";
        mutable programs: TurnStatePart4ProgramsUnion => "programs";
        mutable program_results: TurnStatePart4ProgramResultsUnion => "programResults";
        mutable program_catalog: Index<RunTurnOptions, TurnStatePart4ProgramCatalogKeyValue> => "programCatalog";
        mutable context_touches: Vec<ContextToolTouch> => "contextTouches";
        mutable context_sections: ReturnType<TypeOfCreateTurnContextSections> => "contextSections";
        mutable root_started: bool => "rootStarted";
        mutable root_ended: bool => "rootEnded";
        mutable turn_operation_ended: bool => "turnOperationEnded";
        mutable turn_operation_id: TurnStatePart4TurnOperationIdUnion => "turnOperationId";
    }
}

alias! {
    exported TurnState = And<FinalRoundContext, And<ReturnType<TypeOfCreateTurnClock>, And<Pick<ToolProgress,
        TurnStatePart3Argument2Value>, TurnStatePart4Shape>>>;
}

publish_schema! {
    emit_message {
        link(type_only [[Message]] from "../../../message/index.ts");
    }
}

publish_schema! {
    emit_context {
        link(type_only [[ContextToolTouch]] from "../../context/types.ts");
    }
}

publish_schema! {
    emit_events {
        link(type_only [[AgentEvent], [ExhaustedBudget], [TurnOutcome]] from "../types.ts");
    }
}

publish_schema! {
    emit_turn_options {
        link(type_only [[ToolProgress]] from "./tool-progress.ts");
        link(type_only [[RunTurnOptions]] from "./types.ts");
    }
}

publish_schema! {
    emit_types {
        item(FinalRoundContext);
        item(TurnState);
    }
}
