use super::super::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn decision_adapter_transport(module: &mut Module) {
    module.module_docs(&["Cancellation helpers shared by non-streaming decision transports."]);
    link(
        module,
        true,
        &[Value("abortable"), Value("throwIfAborted")],
        "./async.ts",
    );
    link(
        module,
        true,
        &[
            Value("dispatchDecisionHttp"),
            Type("DecisionHttpHost"),
            Type("DecisionHttpRequest"),
        ],
        "./http-dispatch.ts",
    );
}

pub(super) fn decision_adapter_index(module: &mut Module) {
    let install = "installNativeDecisionAdapter";
    link(module, false, &[Value(install)], "./native-provider.ts");
    super::call_shape::initialize(module, install);
    for path in [
        "./types.ts",
        "./adapter.ts",
        "./plugin.ts",
        "./runtime.ts",
        "./workflows.ts",
        "./gates.ts",
        "./llm.ts",
    ] {
        link(module, true, &[], path);
    }
    link(
        module,
        true,
        &[Value("snapshotDecisionInput"), Value("validateDecisionResult")],
        "./validation.ts",
    );
}

pub(super) fn provider_anthropic_index(module: &mut Module) {
    module.module_docs(&["Universal Anthropic provider adapter and transactional plugin."]);
    link(
        module,
        true,
        &[
            Value("ANTHROPIC_BASE_URL"),
            Value("ANTHROPIC_VERSION"),
            Value("DEFAULT_THINKING_BUDGETS"),
            Value("anthropicAdapter"),
            Value("anthropicPlugin"),
            Type("AnthropicAdapterOptions"),
            Type("AnthropicCredential"),
            Type("AnthropicPluginOptions"),
            Type("AnthropicProviderOptions"),
        ],
        "./adapter.ts",
    );
    link(
        module,
        true,
        &[
            Value("anthropicMessagesProtocol"),
            Type("AnthropicDialect"),
            Type("AnthropicReasoningState"),
            Type("ThinkingBudgets"),
        ],
        "@alvin0/ai-agent-sdk-protocol-anthropic-messages",
    );
}

pub(super) fn provider_antigravity_index(module: &mut Module) {
    module.module_docs(&[
        "Universal Antigravity OAuth provider; Node filesystem and browser login live in auth-node/antigravity.",
    ]);
    link(module, true, &[], "./adapter.ts");
    link(module, true, &[], "./auth.ts");
    link(module, true, &[], "./config.ts");
    link(module, true, &[], "./types.ts");
    link(
        module,
        true,
        &[
            Value("createAntigravityAuthorization"),
            Value("completeAntigravityLogin"),
            Value("readAntigravityCredentialRevision"),
            Value("resolveAntigravityProject"),
        ],
        "./oauth.ts",
    );
    link(module, true, &[Value("serializeAntigravityRequest")], "./serialize.ts");
    link(module, true, &[Value("translateAntigravityStream")], "./translate.ts");
}

pub(super) fn provider_gemini_index(module: &mut Module) {
    module.module_docs(&["Universal Gemini Interactions provider adapter and transactional plugin."]);
    link(
        module,
        true,
        &[
            Value("GEMINI_BASE_URL"),
            Value("geminiAdapter"),
            Value("geminiPlugin"),
            Type("GeminiAdapterOptions"),
            Type("GeminiCredential"),
            Type("GeminiPluginOptions"),
            Type("GeminiProviderOptions"),
        ],
        "./adapter.ts",
    );
    link(
        module,
        true,
        &[
            Value("GEMINI_EMBEDDING_BASE_URL"),
            Value("GEMINI_EMBEDDING_MODELS"),
            Value("geminiEmbeddingAdapter"),
            Value("geminiEmbeddingPlugin"),
            Type("GeminiEmbeddingProviderOptions"),
        ],
        "./embedding.ts",
    );
    link(
        module,
        true,
        &[Value("geminiInteractionsProtocol"), Type("GeminiInteractionsDialect")],
        "@alvin0/ai-agent-sdk-protocol-gemini-interactions",
    );
}

pub(super) fn provider_typesafe_index(module: &mut Module) {
    link(
        module,
        true,
        &[
            Value("typesafeAdapter"),
            Value("typesafePlugin"),
            Type("TypesafeAdapterOptions"),
            Type("TypesafePluginOptions"),
        ],
        "./adapter.ts",
    );
}
