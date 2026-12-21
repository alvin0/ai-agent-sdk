//! Core contract schema for `agent/loop/schedule-host.ts`.

use crate::public_types::contracts::agent::accounting::contracts::RunAccountingPort;
use crate::public_types::contracts::agent::r#loop::event_types::AgentEvent;
use crate::public_types::contracts::agent::r#loop::event_types::ToolDeclineReason;
use crate::public_types::contracts::agent::r#loop::event_types::TurnHooks;
use crate::public_types::contracts::agent::tool::approval::ApprovalBroker;
use crate::public_types::contracts::agent::tool::definition::ToolCallPosition;
use crate::public_types::contracts::agent::tool::definition::ToolExecutionResult;
use crate::public_types::contracts::agent::tool::nested::ProgramGrant;
use crate::public_types::contracts::agent::tool::output_budget::types::SpillStore;
use crate::public_types::contracts::agent::tool::output_budget::types::ToolOutputOverflowPolicy;
use crate::public_types::contracts::agent::tool::pipeline_contract::ToolCallRequest;
use crate::public_types::contracts::agent::tool::pipeline_contract::ToolInterceptor;
use crate::public_types::contracts::agent::trace::types::TraceRef;
use crate::public_types::contracts::logging::types::SdkLogger;
use crate::public_types::*;
schema_ref!(host ToolCatalog => "ToolCatalog");
schema_ref!(host History => "History");
schema_ref!(host ToolErrorRendering => "ToolErrorRendering");
schema_ref!(host ProgramResultStore => "ProgramResultStore");

union! {
    internal inline data RunToolCallsOptionsPublicErrorsOnlyUnion {
        Boolean(bool),
        Undefined(Undefined),
    }
}

literals! {
    internal inline RunToolCallsOptionsCheckpointKeyValue {
        Checkpoint => "checkpoint",
    }
}

union! {
    internal inline data RunToolCallsOptionsRecoverResultUnion {
        ToolExecutionResult(Box<ToolExecutionResult>),
        Undefined(Undefined),
    }
}

record! {
    exported named host RunToolCallsOptions {
        readonly calls: ReadonlyArray<ToolCallRequest> => "calls";
        readonly catalog: ToolCatalog => "catalog";
        readonly history: History => "history";
        readonly position: ToolCallPosition => "position";
        readonly signal: AbortSignal => "signal";
        #[doc = "Limit exception details to explicitly model-facing errors at a remote boundary."]
        readonly public_errors_only: RunToolCallsOptionsPublicErrorsOnlyUnion => "publicErrorsOnly", "Option::is_none";
        readonly logger: SdkLogger => "logger", "Option::is_none";
        readonly parent_trace: TraceRef => "parentTrace";
        readonly max_parallel: f64 => "maxParallel", "Option::is_none";
        #[doc = "How many BUDGETED calls may still be dispatched this step."]
        #[doc = ""]
        #[doc = "Calls to a `budgetExempt` tool are not counted against it, so a spent"]
        #[doc = "budget never blocks the model from submitting, asking, or delegating."]
        readonly dispatch_limit: f64 => "dispatchLimit", "Option::is_none";
        #[doc = "Why calls past `dispatchLimit` are not run; shown to the model verbatim."]
        readonly decline_reason: ToolDeclineReason => "declineReason", "Option::is_none";
        #[doc = "Estimated tokens of text one result may put in front of the model."]
        readonly max_result_tokens: f64 => "maxResultTokens", "Option::is_none";
        #[doc = "What happens to output over that budget. Defaults to `auto`."]
        readonly result_overflow: ToolOutputOverflowPolicy => "resultOverflow", "Option::is_none";
        #[doc = "Where spilled output goes; `auto` spills only when this is mounted."]
        readonly spill_store: SpillStore => "spillStore", "Option::is_none";
        #[doc = "Maximum serialized bytes retained for one finalized result. Defaults to 4 MiB."]
        readonly max_result_bytes: f64 => "maxResultBytes", "Option::is_none";
        #[doc = "Error content sent back to the model; defaults to `[CODE] message`."]
        readonly tool_error_rendering: ToolErrorRendering => "toolErrorRendering", "Option::is_none";
        #[doc = "End-to-end wall-clock allowance for one call. Defaults to 10 minutes."]
        readonly max_duration_ms: f64 => "maxDurationMs", "Option::is_none";
        #[doc = "Maximum cancellation settlement wait. Defaults to 30 seconds."]
        readonly teardown_timeout_ms: f64 => "teardownTimeoutMs", "Option::is_none";
        readonly interceptors: ReadonlyArray<ToolInterceptor> => "interceptors", "Option::is_none";
        readonly approvals: ApprovalBroker => "approvals", "Option::is_none";
        readonly emit: JsFn<(Arg<symbols::Event, AgentEvent>,), Promise<Void>> => "emit", "Option::is_none";
        readonly checkpoint: Index<TurnHooks, RunToolCallsOptionsCheckpointKeyValue> => "checkpoint", "Option::is_none";
        readonly accounting: RunAccountingPort => "accounting", "Option::is_none";
        #[doc = "A same-turn result the loop may expose instead of dispatching this exact"]
        #[doc = "call again. The scheduler still records a distinct call/result pair."]
        readonly recover: JsFn<(Arg<symbols::Call, ToolCallRequest>,), RunToolCallsOptionsRecoverResultUnion>
            => "recover", "Option::is_none";
    }
}

record! {
    exported named data ToolCallsOutcome {
        readonly results: ReadonlyArray<ToolExecutionResult> => "results";
        readonly concluded: bool => "concluded";
        readonly concluded_by: String => "concludedBy", "Option::is_none";
        readonly dispatched: f64 => "dispatched";
        #[doc = "Dispatched calls that spent budget; exempt tools are excluded."]
        readonly budgeted: f64 => "budgeted";
        #[doc = "Calls the loop refused to run, for the reason in `declineReason`."]
        readonly declined: f64 => "declined";
    }
}

literals! {
    internal inline InternalScheduleOptionsAdmissionLimitUnboundedValue {
        Unbounded => "unbounded",
    }
}

union! {
    internal inline data InternalScheduleOptionsAdmissionLimitUnion {
        Number(f64),
        Unbounded(InternalScheduleOptionsAdmissionLimitUnboundedValue),
    }
}

union! {
    internal inline data InternalScheduleOptionsDeclineResultUnion {
        ToolDeclineReason(Box<ToolDeclineReason>),
        Undefined(Undefined),
    }
}

union! {
    internal inline data InternalScheduleOptionsRestrictResultUnion {
        ToolDeclineReason(Box<ToolDeclineReason>),
        Undefined(Undefined),
    }
}

record! {
    #[doc = "Scheduler options the loop owns and does not publish."]
    exported named host InternalScheduleOptions {
        #[doc = "Track actual dispatched bodies, excluding policy, declined calls and result publication."]
        readonly on_tool_activity: JsFn<(Arg<symbols::AwaitsPerson, bool>, Arg<symbols::Active, bool>,),
            Void> => "onToolActivity", "Option::is_none";
        #[doc = "Overrides `dispatchLimit`; `unbounded` when the budget is a notice rather than a wall."]
        readonly admission_limit: InternalScheduleOptionsAdmissionLimitUnion => "admissionLimit", "Option::is_none";
        #[doc = "A call-specific guard; refusing one sibling does not reserve another's quota."]
        readonly decline: JsFn<(Arg<symbols::Call, ToolCallRequest>,),
            InternalScheduleOptionsDeclineResultUnion> => "decline", "Option::is_none";
        #[doc = "Refuses a call even when it is budget-exempt. The finalize window uses it"]
        #[doc = "so that only the tools a mode names (its submission) can run once the"]
        #[doc = "budget is spent, not every tool that is normally always reachable."]
        readonly restrict: JsFn<(Arg<symbols::Call, ToolCallRequest>,),
            InternalScheduleOptionsRestrictResultUnion> => "restrict", "Option::is_none";
        #[doc = "Program tools and what each may call. Research seam for SP-01; the public"]
        #[doc = "way to enable programs is not decided."]
        readonly program_catalog: ToolCatalog => "programCatalog", "Option::is_none";
        readonly programs: ReadonlyMap<String, ProgramGrant> => "programs", "Option::is_none";
        #[doc = "Where programs retain values; owned and closed by the caller."]
        readonly program_results: ProgramResultStore => "programResults", "Option::is_none";
    }
}

publish_schema! {
    emit_imports {
        link(type_only [[History]] from "../history/history.ts");
        link(type_only [[ApprovalBroker]] from "../tool/approval.ts");
        link(type_only [[ToolCallPosition], [ToolExecutionResult]] from "../tool/definition.ts");
        link(type_only [[SpillStore], [ToolOutputOverflowPolicy]] from "../tool/output-budget.ts");
        link(mixed [[type ToolCallRequest], [type ToolInterceptor]] from "../tool/pipeline-contract.ts");
        link(type_only [[ToolCatalog]] from "../tool/registry.ts");
        link(type_only [[AgentEvent], [ToolDeclineReason], [TurnHooks]] from "./event-types.ts");
        link(type_only [[RunAccountingPort]] from "../accounting/contracts.ts");
        link(type_only [[SdkLogger]] from "../../logging/types.ts");
        link(type_only [[TraceRef]] from "../trace/trace.ts");
        link(type_only [[ProgramGrant]] from "../tool/nested.ts");
        link(type_only [[ProgramResultStore]] from "../tool/program-results.ts");
        link(type_only [[ToolErrorRendering]] from "../tool/errors.ts");
    }
}

publish_schema! {
    emit_options {
        item(RunToolCallsOptions);
        item(ToolCallsOutcome);
        item(InternalScheduleOptions);
    }
}
