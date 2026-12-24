use super::forward::RuntimeGlue;
use super::projection::{namespace_hooks, namespace_import};
use crate::facades::{
    Binding::{Type, Value},
    DefaultValue, Module, Parameter, Signature, applied, hooks, link, named,
};
use crate::render::Type as TsType;

pub(super) fn runner(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRuntime")],
        "../../internal/rust-runtime.ts",
    );
    link(
        module,
        false,
        &[
            Value("assembleReport"),
            Value("createCheckCollector"),
            Value("ProviderConformanceError"),
            Value("resolveTimeouts"),
            Type("ResolvedConformanceTimeouts"),
        ],
        "../report.ts",
    );
    link(
        module,
        false,
        &[
            Type("ProviderConformanceCheck"),
            Type("ProviderConformanceOptions"),
            Type("ProviderConformanceReport"),
        ],
        "../types.ts",
    );
    link(module, false, &[Type("EmbeddingConformanceFixture")], "./types.ts");
    for (name, path) in [
        ("mapping", "./mapping-batching-checks.ts"),
        ("lifecycle", "./lifecycle-retry-checks.ts"),
        ("cache", "./cache-space-checks.ts"),
        ("observations", "./plugin-observation-checks.ts"),
    ] {
        namespace_import(module, name, path);
    }
    namespace_hooks(
        module,
        "checks",
        &[
            ("mappingIndexFaithful", "mapping", "checkMappingIndexFaithful"),
            ("mappingInvalidRejected", "mapping", "checkMappingInvalidRejected"),
            ("vectorValidation", "mapping", "checkVectorValidation"),
            ("batchLimitsRespected", "mapping", "checkBatchLimitsRespected"),
            ("batchMemoryBounded", "mapping", "checkBatchMemoryBounded"),
            ("abortStopsUnsent", "lifecycle", "checkAbortStopsUnsent"),
            ("closeCoversOperation", "lifecycle", "checkCloseCoversOperation"),
            ("retryNoResend", "lifecycle", "checkRetryNoResend"),
            ("timeoutDispatchUnknown", "lifecycle", "checkTimeoutDispatchUnknown"),
            ("cacheKeyComposition", "cache", "checkCacheKeyComposition"),
            ("spaceGuard", "cache", "checkSpaceGuard"),
            ("noModelFallback", "cache", "checkNoModelFallback"),
            ("pluginGenerationOnly", "observations", "checkPluginGenerationOnly"),
            ("pluginEmbeddingOnly", "observations", "checkPluginEmbeddingOnly"),
            ("usageHonesty", "observations", "checkUsageHonesty"),
            ("tracePrivacy", "observations", "checkTracePrivacy"),
        ],
    );
    hooks(
        module,
        "hooks",
        &[
            "checks",
            "assembleReport",
            "createCheckCollector",
            "ProviderConformanceError",
            "resolveTimeouts",
        ],
    );
    let run = |name, selector, options, result| RuntimeGlue {
        accessor: "requireRuntime",
        binding: "glue",
        name,
        operation: "embeddingConformance",
        selector: Some(selector),
        hooks: "hooks",
        members: &["task"],
        signature: Signature::new(
            vec![
                Parameter::required("fixture", named("EmbeddingConformanceFixture")),
                options,
            ],
            applied("Promise", vec![result]),
        ),
    };
    run(
        "collectEmbeddingConformanceChecks",
        "collect",
        Parameter::required("timeouts", named("ResolvedConformanceTimeouts")),
        TsType::Array(Box::new(named("ProviderConformanceCheck")), true),
    )
    .emit(module);
    module.module_docs(&["Execute the embedding contract on its own."]);
    run(
        "runEmbeddingConformanceSuite",
        "suite",
        Parameter::defaulted(
            "options",
            named("ProviderConformanceOptions"),
            DefaultValue::EmptyObject,
        ),
        named("ProviderConformanceReport"),
    )
    .emit(module);
}
