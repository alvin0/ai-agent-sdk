//! Core contract schema for `agent/loop/turn/dispatch-preparation.ts`.

use crate::public_types::contracts::agent::r#loop::event_types::ExhaustedBudget;
use crate::public_types::contracts::agent::r#loop::event_types::ToolDeclineReason;
use crate::public_types::contracts::agent::r#loop::turn::types::RunTurnOptions;
use crate::public_types::contracts::agent::r#loop::types::ResolvedTurnBounds;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::*;
schema_ref!(host ToolProgress => "ToolProgress");

literals! {
    internal inline ContextLastRepeatKeyValue {
        LastRepeat => "lastRepeat",
    }
}

literals! {
    internal inline ContextSuccessfulCallsKeyValue {
        SuccessfulCalls => "successfulCalls",
    }
}

union! {
    internal inline data ContextFinalizeUntilUnion {
        Number(f64),
        Undefined(Undefined),
    }
}

union! {
    internal inline data ContextFinalizeReasonUnion {
        ExhaustedBudget(Box<ExhaustedBudget>),
        Undefined(Undefined),
    }
}

record! {
    internal inline host ContextShape {
        mutable options: RunTurnOptions => "options";
        mutable bounds: ResolvedTurnBounds => "bounds";
        mutable tool_calls: f64 => "toolCalls";
        mutable last_repeat: Index<ToolProgress, ContextLastRepeatKeyValue> => "lastRepeat";
        mutable successful_calls: Index<ToolProgress, ContextSuccessfulCallsKeyValue> => "successfulCalls";
        mutable action_steps: Vec<String> => "actionSteps";
        mutable model_call_reports: Vec<ModelCallReport> => "modelCallReports";
        mutable max_total_tokens: f64 => "maxTotalTokens";
        mutable finalize_until: ContextFinalizeUntilUnion => "finalizeUntil";
        mutable finalize_reason: ContextFinalizeReasonUnion => "finalizeReason";
        mutable time_spent: JsFn<(), f64> => "timeSpent";
        mutable max_turn_duration_ms: f64 => "maxTurnDurationMs";
    }
}

alias! {
    internal Context = ContextShape;
}

union! {
    internal inline data PlanRemainingUnion {
        Number(f64),
        Null(Null),
    }
}

record! {
    internal inline data PlanProjectedCycleObject1Shape {
        mutable period: f64 => "period";
        mutable repetitions: f64 => "repetitions";
    }
}

union! {
    internal inline data PlanProjectedCycleUnion {
        Object1(Box<PlanProjectedCycleObject1Shape>),
        Null(Null),
    }
}

union! {
    internal inline data PlanBudgetTokensUnion {
        Number(f64),
        Null(Null),
    }
}

union! {
    internal inline data PlanDispatchLimitUnion {
        Number(f64),
        Null(Null),
    }
}

union! {
    internal inline data PlanAdmissionLimitUnion {
        Number(f64),
        Null(Null),
    }
}

record! {
    internal inline data PlanShape {
        mutable remaining: PlanRemainingUnion => "remaining";
        mutable repeated_limit_before_dispatch: bool => "repeatedLimitBeforeDispatch";
        mutable action_pattern: String => "actionPattern";
        mutable projected_cycle: PlanProjectedCycleUnion => "projectedCycle";
        mutable cycle_limit_before_dispatch: bool => "cycleLimitBeforeDispatch";
        mutable budget_tokens: PlanBudgetTokensUnion => "budgetTokens";
        mutable token_limit_before_dispatch: bool => "tokenLimitBeforeDispatch";
        mutable guard_declined: bool => "guardDeclined";
        mutable dispatch_limit: PlanDispatchLimitUnion => "dispatchLimit";
        mutable admission_limit: PlanAdmissionLimitUnion => "admissionLimit";
        mutable unbounded_admission: bool => "unboundedAdmission";
        mutable restrict_finalization: bool => "restrictFinalization";
        mutable decline_repeated: bool => "declineRepeated";
        mutable decline_reason: ToolDeclineReason => "declineReason";
        mutable budget_is_a_wall: bool => "budgetIsAWall";
        mutable repeated_ids: Vec<String> => "repeatedIds";
        mutable budgeted_calls: f64 => "budgetedCalls";
        mutable recovery: bool => "recovery";
    }
}

alias! {
    internal Plan = PlanShape;
}

publish_schema! {
    emit {
        link(type_only [[ModelCallReport]] from "../../../observation/index.ts");
        link(type_only [[ExhaustedBudget], [ResolvedTurnBounds], [ToolDeclineReason]] from "../types.ts");
        link(type_only [[RunTurnOptions], [RoundResult]] from "./types.ts");
        link(type_only [[ToolProgress]] from "./tool-progress.ts");
        section();
        item(Context);
        item(Plan);
    }
}
