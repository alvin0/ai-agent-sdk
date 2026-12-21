//! Core contract schema for `support-safe/error.ts`.

record! {
    exported named data UsageCoverageSummary {
        readonly logical_calls: f64 => "logicalCalls";
        readonly attempts: f64 => "attempts";
        readonly complete: f64 => "complete";
        readonly partial: f64 => "partial";
        readonly estimated: f64 => "estimated";
        readonly missing: f64 => "missing";
        readonly not_applicable: f64 => "notApplicable";
        readonly possibly_billed_attempts_without_usage: f64 => "possiblyBilledAttemptsWithoutUsage";
    }
}

literals! {
    internal inline SupportSafeErrorDispatchStateValue {
        NotSent => "not-sent",
        Sent => "sent",
        Unknown => "unknown",
    }
}

record! {
    #[doc = "Metadata-only error shape safe for default diagnostics and public support artifacts."]
    exported named data SupportSafeError {
        readonly code: String => "code";
        readonly stage: String => "stage";
        readonly message: String => "message";
        readonly provider: String => "provider", "Option::is_none";
        readonly route: String => "route", "Option::is_none";
        readonly origin: String => "origin", "Option::is_none";
        readonly status: f64 => "status", "Option::is_none";
        readonly request_id: String => "requestId", "Option::is_none";
        readonly retryable: bool => "retryable", "Option::is_none";
        readonly dispatch_state: SupportSafeErrorDispatchStateValue => "dispatchState", "Option::is_none";
        readonly usage_coverage: UsageCoverageSummary => "usageCoverage";
        readonly possibly_billed_attempts_without_usage: f64 => "possiblyBilledAttemptsWithoutUsage";
    }
}

publish_schema! {
    emit {
        item(UsageCoverageSummary);
        item(SupportSafeError);
    }
}
