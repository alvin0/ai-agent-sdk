use super::*;

pub(in crate::facades::providers) fn embedding_preflight_host(module: &mut Module) {
    embedding_preflight_host_imports(module);
    let names = [
        "compositionPolicy",
        "capturedMethod",
        "checkPreflightAbort",
        "invalidPreflight",
        "scanProviders",
        "sourcesByPlan",
        "methodsByPlan",
    ];
    hook_factory(module, &names);
    let signal = ("signal?", "AbortSignal");
    surfaces(
        module,
        vec![
            composed(
                "preflightRuntimeProviders",
                &[("input", "unknown"), ("defaultProvider?", "unknown"), signal],
                "RuntimeProviderPlan",
                "providers",
            ),
            composed(
                "createEmbeddingIdentityPlan",
                &[
                    ("providers", "readonly ProviderMetadata[]"),
                    ("sources", "readonly object[]"),
                ],
                "EmbeddingIdentityPlan",
                "identityPlan",
            ),
            composed(
                "captureEmbeddingMethods",
                &[("plan", "EmbeddingIdentityPlan"), signal],
                "readonly CapturedEmbeddingProvider[]",
                "embeddingMethods",
            ),
        ],
    );
}

fn embedding_preflight_host_imports(module: &mut Module) {
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(module, false, &[Value("capturedMethod")], "../common/data.ts");
    link(
        module,
        false,
        &[Value("checkPreflightAbort"), Value("invalidPreflight")],
        "../common/errors.ts",
    );
    link(module, false, &[Value("scanProviders")], "../provider/preflight.ts");
    link(module, false, &[Type("ProviderMetadata")], "../provider/types.ts");
    let plans = [
        Type("CapturedEmbeddingProvider"),
        Type("EmbeddingIdentityPlan"),
        Type("RuntimeProviderPlan"),
    ];
    link(module, false, &plans, "./preflight.ts");
    verbatim(
        module,
        "const sourcesByPlan = new WeakMap<EmbeddingIdentityPlan, readonly object[]>()
const methodsByPlan = new WeakMap<EmbeddingIdentityPlan, readonly CapturedEmbeddingProvider[]>()",
    );
}

pub(in crate::facades::providers) fn embedding_plugin_host(module: &mut Module) {
    let composition = [
        Value("compositionPolicy"),
        Value("requireCompositionRuntime"),
        Value("scalar"),
    ];
    link(module, false, &composition, "../../internal/rust-host/composition.ts");
    link(
        module,
        false,
        &[
            Value("arrayData"),
            Value("capturedMethod"),
            Value("objectValue"),
            Value("ownData"),
        ],
        "../common/data.ts",
    );
    link(
        module,
        false,
        &[Value("captureModelTarget")],
        "../provider/model-selection.ts",
    );
    link(
        module,
        false,
        &[
            Type("ComposableEmbeddingProviderPlugin"),
            Type("EmbeddingProviderPluginDefinition"),
        ],
        "./plugin-types.ts",
    );
    hook_factory(
        module,
        &[
            "compositionPolicy",
            "scalar",
            "arrayData",
            "capturedMethod",
            "objectValue",
            "ownData",
            "captureModelTarget",
        ],
    );
    let params = &[("value", "EmbeddingProviderPluginDefinition")];
    composed(
        "captureEmbeddingPlugin",
        params,
        "ComposableEmbeddingProviderPlugin",
        "embeddingPlugin",
    )
    .emit(module);
}

pub(in crate::facades::providers) fn embedding_manager_options(module: &mut Module) {
    link(
        module,
        true,
        &[Value("captureHandleOptions"), Value("embeddingConfigurationError")],
        "./options-transport.ts",
    );
}

pub(in crate::facades::providers) fn embedding_cache_host(module: &mut Module) {
    link(
        module,
        true,
        &[Value("cacheKey"), Value("cacheRead"), Value("cacheWrite")],
        "./cache-transport.ts",
    );
}

pub(in crate::facades::providers) fn embedding_limiter_host(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireEmbeddingRuntime")],
        "../../embedding/rust.ts",
    );
    link(
        module,
        false,
        &[Value("compositionPolicy"), Value("requireCompositionRuntime")],
        "../../internal/rust-host/composition.ts",
    );
    link(
        module,
        false,
        &[Value("createRustHost"), Value("runRustTask")],
        "../../internal/rust-host/index.ts",
    );
    link(module, false, &[Value("embeddingFault")], "./input-host.ts");
    let limiter = [
        Value("resolveEmbeddingConcurrency"),
        Type("BatchRunner"),
        Type("ConcurrencyLimitOptions"),
        Type("ConcurrencyLimitOutcome"),
    ];
    link(module, false, &limiter, "./limiter.ts");
    hook_factory(
        module,
        &[
            "resolveEmbeddingConcurrency",
            "compositionPolicy",
            "embeddingFault",
            "createRustHost",
            "requireEmbeddingRuntime",
            "runRustTask",
        ],
    );
    let params = &[
        ("source", "Iterable<B> | AsyncIterable<B>"),
        ("run", "BatchRunner<B>"),
        ("options?", "ConcurrencyLimitOptions"),
    ];
    composed("runBatchHost", params, "Promise<ConcurrencyLimitOutcome>", "runBatch")
        .type_param("B")
        .emit(module);
}
