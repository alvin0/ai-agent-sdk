use super::super::super::*;
use super::super::testkit::provider_embedding_types::EmbeddingConformanceFixture;

external! { host ComposableModelProviderPlugin => TypeComposableModelProviderPlugin }

literals! {
    #[doc = "Every scenario a provider fixture can be asked to build."]
    #[doc = ""]
    #[doc = "Two disjoint groups in one union. The first ten drive the generation contract"]
    #[doc = "and are UNCHANGED — a provider that conforms today keeps conforming. The last"]
    #[doc = "twelve drive the embedding contract, and every one of them either starts with"]
    #[doc = "`embedding-` or names the plugin-compatibility edge it exercises, which is what"]
    #[doc = "lets `EmbeddingConformanceScenario` derive its own subset without a second"]
    #[doc = "hand-maintained list (Requirement 17.1)."]
    exported named ProviderConformanceScenario {
        Success => "success",
        RetrySuccess => "retry-success",
        RetryExhaustion => "retry-exhaustion",
        MissingUsage => "missing-usage",
        MalformedUsage => "malformed-usage",
        AbortInFlight => "abort-in-flight",
        StreamBoundFailure => "stream-bound-failure",
        CleanupFailure => "cleanup-failure",
        CatalogEmpty => "catalog-empty",
        CatalogFailure => "catalog-failure",
        EmbeddingSuccess => "embedding-success",
        EmbeddingReorderedResponse => "embedding-reordered-response",
        EmbeddingInvalidIndex => "embedding-invalid-index",
        EmbeddingInvalidVector => "embedding-invalid-vector",
        EmbeddingBatchLimits => "embedding-batch-limits",
        EmbeddingAbortInFlight => "embedding-abort-in-flight",
        EmbeddingRetryCost => "embedding-retry-cost",
        EmbeddingMissingUsage => "embedding-missing-usage",
        EmbeddingCacheKey => "embedding-cache-key",
        EmbeddingSpaceMismatch => "embedding-space-mismatch",
        EmbeddingOnlyRuntime => "embedding-only-runtime",
        GenerationOnlyPlugin => "generation-only-plugin",
    }
}

literals! {
    internal inline ProviderGenerationScenarioShapeArgument2Second {
        GenerationOnlyPlugin => "generation-only-plugin",
    }
}

literal_filters! {
    EmbeddingScenario includes prefix "embedding-", exact "generation-only-plugin";
    GenerationScenario excludes prefix "embedding-", exact "generation-only-plugin";
}

alias! {
    #[doc = "The ten generation scenarios, derived rather than restated."]
    #[doc = ""]
    #[doc = "A generation fixture is only ever asked for one of these, so widening"]
    #[doc = "{@link ProviderConformanceScenario} with the embedding group leaves every"]
    #[doc = "existing fixture's exhaustiveness intact."]
    exported ProviderGenerationScenario = FilteredString<ProviderConformanceScenario, GenerationScenario>
        as Exclude<
            ProviderConformanceScenario,
            Either<TemplatePrefix<symbols::PrefixEmbedding, String>, ProviderGenerationScenarioShapeArgument2Second>,
        >;
}

record! {
    exported named data ProviderConformanceCaseInput {
        readonly scenario: ProviderGenerationScenario => "scenario";
        readonly id: String => "id";
        readonly route: String => "route";
        #[doc = "Raw value that the scenario must place only in an internal cause/error."]
        readonly private_sentinel: String => "privateSentinel";
    }
}

record! {
    exported named data ProviderConformanceControlSnapshot {
        readonly setup_calls: f64 => "setupCalls";
        readonly cleanup_calls: f64 => "cleanupCalls";
        readonly dispatch_calls: f64 => "dispatchCalls";
    }
}

record! {
    exported named host ProviderConformanceControl {
        method snapshot: JsFn<(), ProviderConformanceControlSnapshot> => "snapshot";
        #[doc = "Required only by the abort-in-flight scenario."]
        method wait_for_dispatch: JsFn<(), Promise<Void>> => "waitForDispatch", "Option::is_none";
    }
}

record! {
    exported named host ProviderConformanceCase {
        readonly plugin: ComposableModelProviderPlugin => "plugin";
        readonly route: String => "route";
        readonly model: String => "model";
        readonly control: ProviderConformanceControl => "control";
        readonly expected_attempts: f64 => "expectedAttempts", "Option::is_none";
        readonly expected_total_tokens: f64 => "expectedTotalTokens", "Option::is_none";
        #[doc = "Required by stream-bound-failure and compared with the support-safe run report."]
        readonly expected_failure_code: String => "expectedFailureCode", "Option::is_none";
    }
}

record! {
    exported named host ProviderConformanceFixture {
        #[doc = "Must synchronously create a new inert provider instance for every call."]
        method create: JsFn<(Arg<symbols::Input, ProviderConformanceCaseInput>,), ProviderConformanceCase> => "create";
    }
}

literals! {
    #[doc = "Every claim a conformance run can report on."]
    #[doc = ""]
    #[doc = "The nineteen generation ids are unchanged. The sixteen embedding ids are all"]
    #[doc = "prefixed `embedding-`, so `EmbeddingConformanceCheckId` is a derivation rather"]
    #[doc = "than a copy, and a new embedding check cannot be added in one place and"]
    #[doc = "forgotten in the other (Requirement 17.1)."]
    exported named ProviderConformanceCheckId {
        InertConstruction => "inert-construction",
        MarkerKindPreflight => "marker-kind-preflight",
        MarkerVersionPreflight => "marker-version-preflight",
        DuplicateRoutePreflight => "duplicate-route-preflight",
        TransactionalRollback => "transactional-rollback",
        SuccessStreamOrder => "success-stream-order",
        CompleteUsage => "complete-usage",
        RetrySuccessAccounting => "retry-success-accounting",
        RetryExhaustionAccounting => "retry-exhaustion-accounting",
        MissingUsageHonesty => "missing-usage-honesty",
        MalformedUsageHonesty => "malformed-usage-honesty",
        InFlightCancellation => "in-flight-cancellation",
        BoundedStreamFailure => "bounded-stream-failure",
        FailureRedaction => "failure-redaction",
        CleanupFailureContainment => "cleanup-failure-containment",
        EmptyCatalog => "empty-catalog",
        FailedCatalogExplicitCall => "failed-catalog-explicit-call",
        ObservationCorrelationPrivacy => "observation-correlation-privacy",
        IdempotentCleanup => "idempotent-cleanup",
        EmbeddingMappingIndexFaithful => "embedding-mapping-index-faithful",
        EmbeddingMappingInvalidRejected => "embedding-mapping-invalid-rejected",
        EmbeddingVectorValidation => "embedding-vector-validation",
        EmbeddingBatchLimitsRespected => "embedding-batch-limits-respected",
        EmbeddingBatchMemoryBounded => "embedding-batch-memory-bounded",
        EmbeddingAbortStopsUnsent => "embedding-abort-stops-unsent",
        EmbeddingCloseCoversOperation => "embedding-close-covers-operation",
        EmbeddingRetryNoResend => "embedding-retry-no-resend",
        EmbeddingTimeoutDispatchUnknown => "embedding-timeout-dispatch-unknown",
        EmbeddingCacheKeyComposition => "embedding-cache-key-composition",
        EmbeddingSpaceGuard => "embedding-space-guard",
        EmbeddingNoModelFallback => "embedding-no-model-fallback",
        EmbeddingPluginGenerationOnly => "embedding-plugin-generation-only",
        EmbeddingPluginEmbeddingOnly => "embedding-plugin-embedding-only",
        EmbeddingUsageHonesty => "embedding-usage-honesty",
        EmbeddingTracePrivacy => "embedding-trace-privacy",
    }
}

literals! {
    internal inline ProviderConformanceCheckStatus {
        Passed => "passed",
        Failed => "failed",
    }
}

record! {
    exported named data ProviderConformanceCheck {
        readonly id: ProviderConformanceCheckId => "id";
        readonly status: ProviderConformanceCheckStatus => "status";
        readonly message: String => "message";
    }
}

literals! {
    internal inline ProviderConformanceReportStatus {
        Passed => "passed",
        Failed => "failed",
    }
}

record! {
    exported named data ProviderConformanceReport {
        readonly schema_version: Int<1> => "schemaVersion";
        readonly status: ProviderConformanceReportStatus => "status";
        readonly checks: ReadonlyArray<ProviderConformanceCheck> => "checks";
        readonly passed: f64 => "passed";
        readonly failed: f64 => "failed";
    }
}

record! {
    exported named host ProviderConformanceOptions {
        readonly case_timeout_ms: f64 => "caseTimeoutMs", "Option::is_none";
        readonly startup_timeout_ms: f64 => "startupTimeoutMs", "Option::is_none";
        readonly close_timeout_ms: f64 => "closeTimeoutMs", "Option::is_none";
        #[doc = "Supply an embedding fixture and the embedding contract runs in the SAME"]
        #[doc = "report, appending its sixteen checks to the same `checks` array."]
        #[doc = ""]
        #[doc = "Optional because embedding is a separate provider capability: a"]
        #[doc = "generation-only provider conforms fully without it, and an embedding-only"]
        #[doc = "provider runs `runEmbeddingConformanceSuite` directly instead."]
        readonly embedding: EmbeddingConformanceFixture => "embedding", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[ComposableModelProviderPlugin]] from "@alvin0/ai-agent-sdk-core/provider";
        type_only [[EmbeddingConformanceFixture]] from "./embedding/types.ts";
    ]
    items [
        ProviderConformanceScenario,
        ProviderGenerationScenario,
        ProviderConformanceCaseInput,
        ProviderConformanceControlSnapshot,
        ProviderConformanceControl,
        ProviderConformanceCase,
        ProviderConformanceFixture,
        ProviderConformanceCheckId,
        ProviderConformanceCheck,
        ProviderConformanceReport,
        ProviderConformanceOptions,
    ]
}

pub mod symbols {
    symbols! {
        Input => "input",
        PrefixEmbedding => "embedding-",
        TypeComposableModelProviderPlugin => "ComposableModelProviderPlugin",
    }
}
