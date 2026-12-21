use super::{
    Binding::{Type, Value},
    Module, Registry, link,
};

pub(super) const OUTPUTS: Registry = &[
    ("packages/core/src/index.ts", super::core_barrel::core),
    ("packages/core/src/embedding/index.ts", embedding),
    ("packages/provider-openai/src/index.ts", openai),
    ("packages/provider-openai/src/decisions.ts", decisions),
];

fn embedding(module: &mut Module) {
    module.module_docs(&[
        "Public barrel of the `@alvin0/ai-agent-sdk-core/embedding` entry point.",
        "",
        "This is the whole `Embedding_Contract`: what an `Embedding_Adapter`",
        "implements, the request/result vocabulary, profile and space identity,",
        "purpose, catalog capabilities, batch limits, the error taxonomy, and the",
        "validation helpers.",
        "",
        "Nothing reachable from here imports `composition/`. The runtime that consumes",
        "this contract lives in `composition/embedding/`, so the dependency runs one",
        "way only (Requirements 1.6, 19.6). The root entry point re-exports just the",
        "type surface of `AgentRuntime.embeddingModel()`; everything else is here.",
        "",
        "@module ai-agent-sdk/core/embedding",
    ]);
    link(module, true, &[Value("EmbeddingAdapter")], "./adapter.ts");
    link(
        module,
        true,
        &[Type("PrepareEmbeddingOptions"), Type("PreparedEmbeddingCall")],
        "./adapter.ts",
    );
    link(module, true, &[Value("unknownEmbeddingModel")], "./catalog.ts");
    link(
        module,
        true,
        &[
            Type("EmbeddingCapability"),
            Type("EmbeddingInputType"),
            Type("EmbeddingModelInfo"),
            Type("ResolvedEmbeddingModelInfo"),
        ],
        "./catalog.ts",
    );
    link(
        module,
        true,
        &[Value("EMBEDDING_ERROR_CODES"), Value("EmbeddingError")],
        "./errors.ts",
    );
    link(
        module,
        true,
        &[Type("EmbeddingErrorCode"), Type("EmbeddingErrorOptions")],
        "./errors.ts",
    );
    link(
        module,
        true,
        &[
            Type("EmbedManyInput"),
            Type("EmbedOneInput"),
            Type("EmbeddingCacheEntry"),
            Type("EmbeddingCacheOptions"),
            Type("EmbeddingCacheStore"),
            Type("EmbeddingModelHandle"),
            Type("EmbeddingModelOptions"),
        ],
        "./handle.ts",
    );
    link(
        module,
        true,
        &[
            Value("EMBEDDING_BATCH_DEFAULTS"),
            Value("estimateTokens"),
            Value("resolveBatchLimits"),
        ],
        "./limits.ts",
    );
    link(module, true, &[Type("ResolvedEmbeddingBatchLimits")], "./limits.ts");
    link(
        module,
        true,
        &[
            Value("defaultEmbeddingProfile"),
            Value("deriveSpaceId"),
            Value("isSpaceCompatible"),
        ],
        "./profile.ts",
    );
    link(
        module,
        true,
        &[
            Type("EmbeddingNormalization"),
            Type("EmbeddingPostProcessing"),
            Type("EmbeddingProfile"),
            Type("EmbeddingProfileInput"),
            Type("EmbeddingRepresentation"),
            Type("EmbeddingSpaceId"),
        ],
        "./profile.ts",
    );
    link(
        module,
        true,
        &[Type("EmbeddingPurpose"), Type("EmbeddingPurposeHandling")],
        "./purpose.ts",
    );
    link(module, true, &[Value("DEFAULT_EMBEDDING_TRUNCATION")], "./request.ts");
    link(
        module,
        true,
        &[
            Type("EmbeddingBatchRequest"),
            Type("EmbeddingContentPart"),
            Type("EmbeddingItem"),
            Type("EmbeddingTruncation"),
        ],
        "./request.ts",
    );
    link(
        module,
        true,
        &[
            Type("EmbeddingBatchResult"),
            Type("EmbeddingManyResult"),
            Type("EmbeddingResult"),
            Type("EmbeddingVector"),
            Type("EmbeddingWarning"),
        ],
        "./result.ts",
    );
    link(
        module,
        true,
        &[
            Value("classifyEmbeddingUsageStatus"),
            Value("hasEmbeddingUsage"),
            Value("validateEmbeddingUsage"),
        ],
        "./usage.ts",
    );
    link(
        module,
        true,
        &[
            Type("EmbeddingCounterKey"),
            Type("EmbeddingTokenUsage"),
            Type("EmbeddingUsageReport"),
            Type("EmbeddingUsageStatus"),
            Type("EmbeddingUsageValidation"),
        ],
        "./usage.ts",
    );
    link(
        module,
        true,
        &[Value("validateBatchResult"), Value("validatePreDispatch")],
        "./validation.ts",
    );
    link(module, true, &[Type("PreDispatchRequest")], "./validation.ts");
}

fn openai(module: &mut Module) {
    module.module_docs(&["Universal OpenAI provider adapter and transactional plugin."]);
    link(
        module,
        true,
        &[
            Value("OPENAI_BASE_URL"),
            Value("openAiAdapter"),
            Value("openAiPlugin"),
            Type("OpenAiAdapterOptions"),
            Type("OpenAiCatalogModel"),
            Type("OpenAiChatCompletionsCompat"),
            Type("OpenAiCredential"),
            Type("OpenAiPluginOptions"),
            Type("OpenAiProviderOptions"),
        ],
        "./adapter.ts",
    );
    link(module, true, &[Type("OpenAiApi")], "./dual-api.ts");
    link(
        module,
        true,
        &[
            Value("openAiEmbeddingAdapter"),
            Value("openAiEmbeddingPlugin"),
            Type("OpenAiEmbeddingProviderOptions"),
        ],
        "./embedding.ts",
    );
    link(
        module,
        true,
        &[Value("openAiResponsesProtocol"), Type("ResponsesDialect")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
    link(
        module,
        true,
        &[Value("openAiChatCompletionsProtocol"), Type("ChatCompletionsDialect")],
        "@alvin0/ai-agent-sdk-protocol-openai-chat-completions",
    );
}

fn decisions(module: &mut Module) {
    module.module_docs(&["Native OpenAI Decisions API; compatible with the SDK decision runtime."]);
    link(
        module,
        true,
        &[Value("openAiDecisionAdapter"), Value("openAiDecisionPlugin")],
        "./decisions/adapter.ts",
    );
    link(
        module,
        true,
        &[
            Type("OpenAiDecisionAdapterOptions"),
            Type("OpenAiDecisionPluginOptions"),
        ],
        "./decisions/types.ts",
    );
    link(
        module,
        true,
        &[Value("OPENAI_DECISION_REFUSED")],
        "./decisions/decode.ts",
    );
}
