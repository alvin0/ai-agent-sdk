//! Core contract schema for `observation/usage.ts`.

use crate::public_types::contracts::observation::context::SpanId;
use crate::public_types::contracts::observation::event::OperationStatus;
use crate::public_types::contracts::observation::event::SafeErrorRecord;
use crate::public_types::*;

literals! {
    exported named UsageCoverage {
        Complete => "complete",
        Partial => "partial",
        Estimated => "estimated",
        Missing => "missing",
        NotApplicable => "not-applicable",
    }
}

literals! {
    exported named DispatchState {
        NotSent => "not-sent",
        Sent => "sent",
        Unknown => "unknown",
    }
}

record! {
    exported named data UsageCounters {
        readonly input_tokens: f64 => "inputTokens", "Option::is_none";
        readonly output_tokens: f64 => "outputTokens", "Option::is_none";
        readonly total_tokens: f64 => "totalTokens", "Option::is_none";
        readonly cache_read_tokens: f64 => "cacheReadTokens", "Option::is_none";
        readonly cache_write_tokens: f64 => "cacheWriteTokens", "Option::is_none";
        readonly reasoning_tokens: f64 => "reasoningTokens", "Option::is_none";
    }
}

record! {
    exported named data AttemptUsageReport {
        readonly attempt_id: String => "attemptId";
        readonly span_id: SpanId => "spanId";
        readonly attempt_number: f64 => "attemptNumber";
        readonly status: OperationStatus => "status";
        readonly started_at: String => "startedAt";
        readonly ended_at: String => "endedAt";
        readonly duration_ms: f64 => "durationMs";
        #[doc = "Milliseconds from this attempt's start until its first output chunk (text,"]
        #[doc = "reasoning, image or tool-call delta, or a completed block) reached the caller."]
        #[doc = "Omitted when the attempt produced no output. `durationMs - firstOutputMs` is"]
        #[doc = "the streaming window, so `reported.outputTokens` over it approximates output"]
        #[doc = "throughput."]
        readonly first_output_ms: f64 => "firstOutputMs", "Option::is_none";
        readonly dispatch_state: DispatchState => "dispatchState";
        readonly coverage: UsageCoverage => "coverage";
        readonly reported: UsageCounters => "reported";
        readonly estimated: UsageCounters => "estimated", "Option::is_none";
        #[doc = "Scheme, host and explicit non-default port retained without path/query."]
        readonly origin: String => "origin", "Option::is_none";
        readonly http_status: f64 => "httpStatus", "Option::is_none";
        readonly provider_request_id: String => "providerRequestId", "Option::is_none";
        readonly error: SafeErrorRecord => "error", "Option::is_none";
    }
}

literals! {
    internal inline CounterKeyKeyValue {
        InputTokens => "inputTokens",
        OutputTokens => "outputTokens",
        TotalTokens => "totalTokens",
        CacheReadTokens => "cacheReadTokens",
        CacheWriteTokens => "cacheWriteTokens",
        ReasoningTokens => "reasoningTokens",
    }
}

query!(TypeOfCOUNTERKEYS = CounterKeyKeyValue => "COUNTER_KEYS");

alias! {
    internal CounterKey = TypeOfCOUNTERKEYS as Index<TypeOfCOUNTERKEYS, f64>;
}

record! {
    exported named data UsageValidationResult {
        readonly reported: UsageCounters => "reported";
        readonly invalid_fields: ReadonlyArray<CounterKey> => "invalidFields";
        readonly complete: bool => "complete";
        readonly overflow: bool => "overflow";
    }
}

record! {
    exported named data UsageAdditionResult {
        readonly counters: UsageCounters => "counters";
        readonly overflow: bool => "overflow";
    }
}

publish_schema! {
    emit {
        link(type_only [[SpanId]] from "./context.ts");
        link(type_only [[OperationStatus], [SafeErrorRecord]] from "./event.ts");
        item(UsageCoverage);
        item(DispatchState);
        item(UsageCounters);
        item(AttemptUsageReport);
    }
}
publish_schema! {
    emit_validation {
        item(CounterKey);
        item(UsageValidationResult);
    }
}
publish_schema! {
    emit_addition {
        item(UsageAdditionResult);
    }
}
