use crate::facades::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, link, named,
};

use super::forward::{Operation, ResultView};

fn checks(module: &mut Module, checks: &[(&str, &str)]) {
    link(module, false, &[Value("runEmbeddingCheck")], "./case-support.ts");
    link(module, false, &[Type("CheckContext")], "./check-context.ts");
    for &(name, operation) in checks {
        Operation {
            entry: "runEmbeddingCheck",
            operation,
            name,
            comments: &[],
            signature: Signature::new(
                vec![Parameter::required("context", named("CheckContext"))],
                applied("Promise", vec![named("void")]),
            ),
            view: ResultView::Plain,
        }
        .emit_await(module);
    }
}

pub(super) fn mapping_batching(module: &mut Module) {
    checks(
        module,
        &[
            ("checkMappingIndexFaithful", "embedding-mapping-index-faithful"),
            ("checkMappingInvalidRejected", "embedding-mapping-invalid-rejected"),
            ("checkVectorValidation", "embedding-vector-validation"),
            ("checkBatchLimitsRespected", "embedding-batch-limits-respected"),
            ("checkBatchMemoryBounded", "embedding-batch-memory-bounded"),
        ],
    );
}

pub(super) fn lifecycle_retry(module: &mut Module) {
    checks(
        module,
        &[
            ("checkAbortStopsUnsent", "embedding-abort-stops-unsent"),
            ("checkCloseCoversOperation", "embedding-close-covers-operation"),
            ("checkRetryNoResend", "embedding-retry-no-resend"),
            ("checkTimeoutDispatchUnknown", "embedding-timeout-dispatch-unknown"),
        ],
    );
}

pub(super) fn cache_space(module: &mut Module) {
    checks(
        module,
        &[
            ("checkCacheKeyComposition", "embedding-cache-key-composition"),
            ("checkSpaceGuard", "embedding-space-guard"),
            ("checkNoModelFallback", "embedding-no-model-fallback"),
        ],
    );
}

pub(super) fn plugin_observation(module: &mut Module) {
    checks(
        module,
        &[
            ("checkPluginGenerationOnly", "embedding-plugin-generation-only"),
            ("checkPluginEmbeddingOnly", "embedding-plugin-embedding-only"),
            ("checkUsageHonesty", "embedding-usage-honesty"),
            ("checkTracePrivacy", "embedding-trace-privacy"),
        ],
    );
}

pub(super) fn generation_runner(module: &mut Module) {
    use super::forward::RuntimeGlue;
    use crate::facades::{DefaultValue, Hook, Signature, emit_hooks};

    link(
        module,
        false,
        &[Value("createAgentRuntime")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(module, false, &[Value("requireRuntime")], "../internal/rust-runtime.ts");
    link(module, false, &[Value("PROVIDER_CONFORMANCE_DEFAULTS")], "./config.ts");
    link(
        module,
        false,
        &[Value("collectEmbeddingConformanceChecks")],
        "./embedding/runner.ts",
    );
    link(
        module,
        false,
        &[
            Value("assertPolicy"),
            Value("callFixture"),
            Value("checkEvidence"),
            Value("ConformanceAssertionError"),
            Value("ProviderConformanceError"),
            Value("resolveTimeouts"),
            Value("within"),
        ],
        "./report.ts",
    );
    link(
        module,
        false,
        &[
            Type("ProviderConformanceFixture"),
            Type("ProviderConformanceOptions"),
            Type("ProviderConformanceReport"),
        ],
        "./types.ts",
    );
    link(module, true, &[Value("ProviderConformanceError")], "./report.ts");
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Value("assertPolicy"),
            Hook::Value("callFixture"),
            Hook::Value("checkEvidence"),
            Hook::Value("collectEmbeddingConformanceChecks"),
            Hook::Value("ConformanceAssertionError"),
            Hook::Alias("config", "PROVIDER_CONFORMANCE_DEFAULTS"),
            Hook::Value("createAgentRuntime"),
            Hook::Value("ProviderConformanceError"),
            Hook::Value("resolveTimeouts"),
            Hook::Value("within"),
        ],
    );
    RuntimeGlue {
        accessor: "requireRuntime",
        binding: "glue",
        name: "runProviderConformanceSuite",
        operation: "generationConformance",
        selector: None,
        hooks: "hooks",
        members: &["task"],
        signature: Signature::new(
            vec![
                Parameter::required("fixture", named("ProviderConformanceFixture")),
                Parameter::defaulted(
                    "options",
                    named("ProviderConformanceOptions"),
                    DefaultValue::EmptyObject,
                ),
            ],
            applied("Promise", vec![named("ProviderConformanceReport")]),
        ),
    }
    .emit(module);
}
