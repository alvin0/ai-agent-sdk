use crate::companions::testkit::provider_embedding_types;
use crate::facades::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn embedding(module: &mut Module) {
    module.module_docs(&[
        "What an embedding provider must hand the harness before its contract can be run.",
        "",
        "The split mirrors `../types.ts`: the runner is provider-agnostic and knows",
        "nothing about any endpoint, while a FIXTURE knows one provider's wire shapes",
        "and scripts them per scenario. Both `openAiEmbeddingPlugin` and",
        "`geminiEmbeddingPlugin` are driven through this one interface, which is what",
        "makes \"the same set of error codes on both\" a checkable claim rather than a",
        "hope (Requirement 14.8).",
        "",
        "The two subset types are DERIVED from the unions in `../types.ts` rather than",
        "restated, so the twelve scenarios and sixteen check ids exist in exactly one",
        "place.",
        "",
        "@module ai-agent-sdk/testkit/provider/embedding/types",
    ]);
    link(
        module,
        false,
        &[Type("ComposableRuntimeProviderPlugin")],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[
            Type("EmbeddingPurpose"),
            Type("EmbeddingSpaceId"),
            Type("ResolvedEmbeddingBatchLimits"),
        ],
        "@alvin0/ai-agent-sdk-core/embedding",
    );
    link(
        module,
        false,
        &[Value("requireRuntime")],
        "../../internal/rust-runtime.ts",
    );
    link(
        module,
        false,
        &[Type("ProviderConformanceCheckId"), Type("ProviderConformanceScenario")],
        "../types.ts",
    );
    provider_embedding_types::emit_0(module);
    constant(
        module,
        "EMBEDDING_CONFORMANCE_SCENARIOS",
        "EmbeddingConformanceScenario",
        "testkit.embeddingScenarios",
        &[
            "Every embedding scenario, as data.",
            "",
            "The runner does not iterate this list — each scenario is requested by the",
            "check that needs it. It exists so a caller (or a meta-test) can assert the",
            "harness really covers twelve scenarios without re-typing them.",
        ],
    );
    constant(
        module,
        "EMBEDDING_CONFORMANCE_CHECK_IDS",
        "EmbeddingConformanceCheckId",
        "testkit.embeddingCheckIds",
        &["Every embedding check id, in the order the runner reports them."],
    );
    provider_embedding_types::emit_1(module);
}

fn constant(module: &mut Module, name: &str, element: &str, operation: &str, docs: crate::render::Docs) {
    super::forward::constant_policy(module, name, element, operation, docs, "requireRuntime", "policy");
}
