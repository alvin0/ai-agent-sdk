use super::{
    Binding::{Type, Value},
    Body, Function, Module, Parameter, Registry, Signature, export_string, hooks, link, named,
};
use crate::render::{Type as TsType, literal};

#[path = "../../../rust/core/src/provider_openai/constants.rs"]
mod constants;

pub(super) const OUTPUTS: Registry = &[
    ("packages/provider-openai/src/constants.ts", base_url),
    ("packages/provider-openai/src/decisions/decode.ts", refusal),
    ("packages/provider-openai/src/adapter.ts", adapter),
    ("packages/provider-openai/src/runtime.ts", runtime),
    (
        "packages/provider-openai/src/decisions/adapter.ts",
        super::decision_shape::emit,
    ),
];

fn base_url(module: &mut Module) {
    export_string(module, "OPENAI_BASE_URL", constants::OPENAI_BASE_URL);
}

fn refusal(module: &mut Module) {
    module.module_docs(&["A provider refusal is non-retryable under the default policy."]);
    export_string(module, "OPENAI_DECISION_REFUSED", constants::OPENAI_DECISION_REFUSED);
}

fn adapter(module: &mut Module) {
    link(
        module,
        false,
        &[
            Value("createHttpProvider"),
            Value("createRuntimeHttpProvider"),
            Value("endpointHeaders"),
            Value("FieldFallbackAdapter"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(
        module,
        false,
        &[
            Value("createOpenAiChatCompletionsProtocol"),
            Value("openAiChatCompletionsProtocol"),
        ],
        "@alvin0/ai-agent-sdk-protocol-openai-chat-completions",
    );
    link(
        module,
        false,
        &[Value("ModelError"), Type("ModelAdapter"), Type("ModelProviderPlugin")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Value("defineModelProviderPlugin"),
            Type("ComposableModelProviderPlugin"),
        ],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[Value("openAiResponsesProtocol")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
    link(
        module,
        false,
        &[
            Type("OpenAiAdapterOptions"),
            Type("OpenAiProviderOptions"),
            Type("OpenAiPluginOptions"),
        ],
        "./adapter-types.ts",
    );
    link(module, false, &[Value("OPENAI_BASE_URL")], "./constants.ts");
    link(
        module,
        false,
        &[Value("OpenAiDualApiAdapter"), Value("openAiGlue")],
        "./dual-api.ts",
    );
    link(
        module,
        false,
        &[Value("policy"), Value("openAiRuntime")],
        "./runtime.ts",
    );
    link(module, true, &[Value("OPENAI_BASE_URL")], "./constants.ts");
    link(
        module,
        true,
        &[
            Type("OpenAiAdapterOptions"),
            Type("OpenAiProviderOptions"),
            Type("OpenAiPluginOptions"),
            Type("OpenAiCatalogModel"),
            Type("OpenAiChatCompletionsCompat"),
            Type("OpenAiCredential"),
        ],
        "./adapter-types.ts",
    );

    let options = |ty, result| Signature::new(vec![Parameter::required("options", ty)], result);
    super::providers::store_adapters::capture_options(
        module,
        &[
            "apiKey",
            "baseUrl",
            "displayName",
            "headers",
            "allowInsecureHttp",
            "path",
            "query",
            "body",
            "transformRequest",
            "organization",
            "project",
            "api",
            "compat",
            "models",
            "store",
            "promptCacheKey",
            "promptCaching",
        ],
        &["compat"],
    );
    let dispatch = |operation| Body::Snapshot {
        entry: "openAiGlue",
        operation,
    };
    Function {
        name: "openAiAdapter",
        comments: &[
            "Create an OpenAI adapter.",
            "",
            "One route can serve BOTH OpenAI wires at once: if any `models[]` entry",
            "names an `api` different from the route's own, this returns a facade",
            "({@link OpenAiDualApiAdapter}) holding one Responses adapter and one Chat",
            "Completions adapter, delegating each call by model id. Otherwise — the",
            "common case — this is a single `createHttpProvider` adapter, unchanged",
            "from before per-model `api` existed.",
            "@param options - credential, endpoint, and catalog overrides.",
            "@returns the adapter, ready to register.",
        ],
        overloads: vec![],
        signature: options(named("OpenAiAdapterOptions"), named("ModelAdapter")),
        body: dispatch("openAiAdapter"),
    }
    .emit(module);
    let composable = || family("ComposableModelProviderPlugin");
    Function {
        name: "openAiPlugin",
        comments: &["Preferred transactional plugin for installing the OpenAI provider."],
        overloads: vec![
            options(named("OpenAiProviderOptions"), composable()),
            options(named("OpenAiPluginOptions"), named("ModelProviderPlugin")),
        ],
        signature: options(
            TsType::Union(vec![named("OpenAiProviderOptions"), named("OpenAiPluginOptions")]),
            TsType::Union(vec![named("ModelProviderPlugin"), composable()]),
        ),
        body: dispatch("openAiPlugin"),
    }
    .emit(module);
    hooks(
        module,
        "hooks",
        &[
            "ModelError",
            "defineModelProviderPlugin",
            "createHttpProvider",
            "createRuntimeHttpProvider",
            "endpointHeaders",
            "FieldFallbackAdapter",
            "createOpenAiChatCompletionsProtocol",
            "openAiChatCompletionsProtocol",
            "openAiResponsesProtocol",
            "OPENAI_BASE_URL",
            "OpenAiDualApiAdapter",
            "openAiRuntime",
            "policy",
        ],
    );
}

pub(super) fn family(plugin: &'static str) -> TsType {
    TsType::Intersection(vec![
        named(plugin),
        TsType::Object(vec![crate::render::Member {
            name: "family",
            optional: false,
            format: crate::render::MemberFormat::Readonly,
            ty: literal("openai"),
            docs: &[],
        }]),
    ])
}

fn runtime(module: &mut Module) {
    link(
        module,
        false,
        &[Value("ModelAdapter"), Value("ModelError")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("EmbeddingError")],
        "@alvin0/ai-agent-sdk-core/embedding",
    );
    super::endpoint_shape::EndpointBridge {
        constructor: "ModelAdapter",
        symbol: "@alvin0/ai-agent-sdk/provider-http-bridge",
        accessor: "openAiRuntime",
        namespace: "openai",
        missing_runtime: "The provider-openai package requires the core Rust runtime",
        fault_class: "EmbeddingError",
        code_prefix: "EMBEDDING_",
    }
    .emit(module);
}
