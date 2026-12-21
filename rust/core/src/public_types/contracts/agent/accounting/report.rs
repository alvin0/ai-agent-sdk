//! Core contract schema for `agent/accounting/report.ts`.

use crate::public_types::contracts::contract::generate_options::GenerateOptions;
use crate::public_types::contracts::observation::context::TraceId;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::contracts::observation::port::ObservationDeliverySummary;
use crate::public_types::contracts::observation::report::ModelCallReport;
use crate::public_types::contracts::observation::usage::UsageCounters;
use crate::public_types::contracts::support_safe::error::UsageCoverageSummary;
use crate::public_types::*;

record! {
    exported named data RunUsageReport {
        readonly reported: UsageCounters => "reported";
        readonly estimated: UsageCounters => "estimated", "Option::is_none";
        #[doc = "Per-call reported/estimated contributions, summed before provenance is lost."]
        #[doc = "A budget estimate/known subtotal, never a billing total; missing usage remains unknown."]
        readonly budget_tokens: f64 => "budgetTokens", "Option::is_none";
        readonly coverage: UsageCoverageSummary => "coverage";
        readonly authoritative: bool => "authoritative";
    }
}

record! {
    exported named data RunOperationCounts {
        readonly total: f64 => "total";
        readonly success: f64 => "success";
        readonly error: f64 => "error";
        readonly aborted: f64 => "aborted";
        readonly rejected: f64 => "rejected";
        readonly unknown: f64 => "unknown";
    }
}

literals! {
    exported named TrackedOperationKind {
        Turn => "turn",
        ModelCall => "model-call",
        ProviderAttempt => "provider-attempt",
        Tool => "tool",
        Compaction => "compaction",
        Hook => "hook",
        UserInput => "user-input",
        Skill => "skill",
        Memory => "memory",
        Credential => "credential",
        Integration => "integration",
    }
}

record! {
    #[doc = "Internal ledger result before the terminal record receives its delivery summary."]
    exported named data LegacyRunReport {
        readonly run_id: String => "runId";
        readonly trace_id: TraceId => "traceId";
        readonly started_at: String => "startedAt";
        readonly ended_at: String => "endedAt";
        readonly duration_ms: f64 => "durationMs";
        readonly status: OperationStatus => "status";
        readonly usage: RunUsageReport => "usage";
        readonly model_calls: ReadonlyArray<ModelCallReport> => "modelCalls";
        readonly operation_counts: Readonly<Record<TrackedOperationKind, RunOperationCounts>> => "operationCounts";
        readonly errors: ReadonlyArray<SafeErrorRecord> => "errors";
        readonly delivery: ObservationDeliverySummary => "delivery";
    }
}

literals! {
    internal inline UsagePolicyOnMissingValue {
        Warn => "warn",
        Estimate => "estimate",
        Fail => "fail",
    }
}

record! {
    exported named host UsagePolicy {
        readonly on_missing: UsagePolicyOnMissingValue => "onMissing", "Option::is_none";
        readonly estimator: UsageEstimator => "estimator", "Option::is_none";
        #[doc = "Separate post-response deadline, defaults to 30,000ms. Cancellation wins."]
        readonly estimate_timeout_ms: f64 => "estimateTimeoutMs", "Option::is_none";
    }
}

union! {
    internal inline host UsageEstimatorEstimateResultUnion {
        UsageCounters(Box<UsageCounters>),
        Promise(Promise<UsageCounters>),
    }
}

record! {
    exported named host UsageEstimator {
        readonly id: String => "id";
        readonly estimate: JsFn<(Arg<symbols::Input, UsageEstimationInput>,),
            UsageEstimatorEstimateResultUnion> => "estimate";
    }
}

record! {
    #[doc = "Local-only estimator input. It is never retained in the ledger or exported."]
    exported named host UsageEstimationInput {
        #[doc = "Aborted on caller cancellation, ledger closure, or the estimation deadline."]
        readonly signal: AbortSignal => "signal";
        readonly run_id: String => "runId";
        readonly model_call_id: String => "modelCallId";
        readonly provider: String => "provider";
        readonly model: String => "model";
        readonly request: GenerateOptions => "request";
        readonly report: ModelCallReport => "report";
    }
}

literals! {
    internal inline RunLedgerLimitsMaxModelCallsAutoValue {
        Auto => "auto",
    }
}

union! {
    internal inline data RunLedgerLimitsMaxModelCallsUnion {
        Number(f64),
        Auto(RunLedgerLimitsMaxModelCallsAutoValue),
    }
}

union! {
    internal inline data RunLedgerLimitsMaxAttemptsPerCallUnion {
        Number(f64),
        Auto(RunLedgerLimitsMaxModelCallsAutoValue),
    }
}

union! {
    internal inline data RunLedgerLimitsMaxToolCallsUnion {
        Number(f64),
        Auto(RunLedgerLimitsMaxModelCallsAutoValue),
    }
}

union! {
    internal inline data RunLedgerLimitsMaxSerializedBytesUnion {
        Number(f64),
        Auto(RunLedgerLimitsMaxModelCallsAutoValue),
    }
}

record! {
    #[doc = "Run-wide caps are opt-in: omitted or 'auto' never stops a run; set a number to enforce one."]
    exported named data RunLedgerLimits {
        readonly max_model_calls: RunLedgerLimitsMaxModelCallsUnion => "maxModelCalls", "Option::is_none";
        readonly max_attempts_per_call: RunLedgerLimitsMaxAttemptsPerCallUnion => "maxAttemptsPerCall",
            "Option::is_none";
        readonly max_tool_calls: RunLedgerLimitsMaxToolCallsUnion => "maxToolCalls", "Option::is_none";
        readonly max_serialized_bytes: RunLedgerLimitsMaxSerializedBytesUnion => "maxSerializedBytes",
            "Option::is_none";
    }
}

publish_schema! {
    emit {
        link(type_only [[GenerateOptions]] from "../../contract/index.ts");
        link(type_only [[ModelCallReport], [ObservationDeliverySummary], [OperationStatus],
            [SafeErrorRecord], [TraceId], [UsageCounters]] from "../../observation/index.ts");
        link(type_only [[UsageCoverageSummary]] from "../../support-safe/error.ts");
        link(type_export [[UsageCoverageSummary]] from "../../support-safe/error.ts");
        item(RunUsageReport);
        item(RunOperationCounts);
        item(TrackedOperationKind);
        item(LegacyRunReport);
        item(UsagePolicy);
        item(UsageEstimator);
        item(UsageEstimationInput);
        item(RunLedgerLimits);
    }
}
