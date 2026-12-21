use super::provider_bridge::{Bridge, BridgeSource};
use super::{
    Binding::{Type, Value},
    Body, DefaultValue, Function, Handle, HandleClass, HandleMethod, Module, Parameter, Registry, Signature, applied,
    link, named,
};
use crate::render::{Argument, Generic, Item, Syntax, Type as TsType, literal};

pub(super) const OUTPUTS: Registry = &[
    ("packages/provider-openai/src/dual-api.ts", dual),
    ("packages/provider-openai/src/embedding.ts", embedding),
];

const CORE: &str = "@alvin0/ai-agent-sdk-core";

fn dual(module: &mut Module) {
    link(
        module,
        false,
        &[Value("openAiRuntime"), Value("policy")],
        "./runtime.ts",
    );
    link(
        module,
        false,
        &[
            Value("ModelAdapter"),
            Value("ModelError"),
            Type("GenerateOptions"),
            Type("ModelCatalogOptions"),
            Type("ModelCatalogSnapshot"),
            Type("ModelInfo"),
            Type("ModelInvocationContext"),
            Type("PreparedAdapterCall"),
            Type("ProviderInfo"),
            Type("ResolvedModelInfo"),
            Type("ResolvedRetryPolicy"),
            Type("StreamChunk"),
        ],
        CORE,
    );
    struct Api;
    impl crate::render::Declaration for Api {
        fn declaration() -> Item {
            Item::Alias {
                exported: true,
                name: "OpenAiApi",
                docs: &["Which OpenAI wire one exact model id speaks."],
                generic: vec![],
                ty: TsType::Union(vec![literal("responses"), literal("chat-completions")]),
            }
        }
    }
    module.item::<Api>();
    let provider = || required("provider", "string");
    let model = || required("model", "string");
    let signal = || Parameter::optional("signal", named("AbortSignal"));
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    let promise = |ty| applied("Promise", vec![ty]);
    HandleClass {
        name: "OpenAiDualApiAdapter",
        parent: "ModelAdapter",
        exported: true,
        comments: &[
            "Delegates every call to whichever underlying adapter the model id maps to,",
            "falling back to `defaultApi` for an id neither catalog named explicitly.",
        ],
        params: vec![
            required("responses", "ModelAdapter"),
            required("chat", "ModelAdapter"),
            Parameter::required(
                "apiOf",
                applied("ReadonlyMap", vec![named("string"), named("OpenAiApi")]),
            ),
            required("defaultApi", "OpenAiApi"),
        ],
        handle: Handle::Bound {
            field: "call",
            entry: "openAiGlue",
            operation: "openAiDual",
            hook: "policy",
            signature: TsType::Syntax(Syntax::GenericCallback(
                vec![Generic {
                    name: "T",
                    constraint: None,
                    default: None,
                }],
                vec![
                    Argument {
                        rest: false,
                        name: "method",
                        optional: false,
                        ty: named("string"),
                    },
                    Argument {
                        rest: true,
                        name: "args",
                        optional: false,
                        ty: array("unknown", false),
                    },
                ],
                Box::new(named("T")),
            )),
        },
        methods: vec![
            method("providerInfo", "providerInfo", vec![provider()], named("ProviderInfo")),
            method(
                "providerRetryPolicy",
                "providerRetryPolicy",
                vec![provider()],
                TsType::Union(vec![named("ResolvedRetryPolicy"), named("undefined")]),
            ),
            method(
                "listModels",
                "listModels",
                vec![provider(), signal()],
                promise(array("ModelInfo", true)),
            ),
            method(
                "modelCatalog",
                "modelCatalog",
                vec![
                    provider(),
                    Parameter::defaulted("options", named("ModelCatalogOptions"), DefaultValue::EmptyObject),
                ],
                promise(named("ModelCatalogSnapshot")),
            ),
            method(
                "resolveModel",
                "resolveModel",
                vec![provider(), model(), signal()],
                promise(named("ResolvedModelInfo")),
            ),
            method(
                "prepareCall",
                "prepareCall",
                vec![provider(), model(), signal(), context()],
                promise(named("PreparedAdapterCall")),
            ),
            method(
                "stream",
                "stream",
                vec![required("options", "GenerateOptions"), context()],
                applied("AsyncIterable", vec![named("StreamChunk")]),
            ),
        ],
    }
    .emit(module);
    module.line("Object.defineProperty(OpenAiDualApiAdapter.prototype, Symbol.for('@alvin0/ai-agent-sdk/provider-http-history-packet'), { value: true })");
    Bridge {
        name: "openAiGlue",
        source: BridgeSource::Factory("openAiRuntime"),
        prefix: None,
        exported: true,
    }
    .emit(module);
}

fn embedding(module: &mut Module) {
    link(
        module,
        false,
        &[Type("OpenAiEmbeddingProviderOptions")],
        "./embedding-types.ts",
    );
    link(
        module,
        true,
        &[Type("OpenAiEmbeddingProviderOptions")],
        "./embedding-types.ts",
    );
    link(
        module,
        false,
        &[
            Value("ModelAdapter"),
            Value("ModelError"),
            Value("resolveRetryPolicy"),
            Type("ModelInvocationContext"),
        ],
        CORE,
    );
    link(
        module,
        false,
        &[
            Value("EmbeddingAdapter"),
            Value("defaultEmbeddingProfile"),
            Value("deriveSpaceId"),
            Value("resolveBatchLimits"),
            Value("validateBatchResult"),
        ],
        "@alvin0/ai-agent-sdk-core/embedding",
    );
    link(
        module,
        false,
        &[
            Value("defineEmbeddingProviderPlugin"),
            Type("ComposableEmbeddingProviderPlugin"),
        ],
        "@alvin0/ai-agent-sdk-core/provider",
    );
    link(
        module,
        false,
        &[
            Value("captureTransportConnection"),
            Value("embeddingCatalogModelInfo"),
            Value("endpointHeaders"),
            Value("resolvedEmbeddingCatalogModelInfo"),
            Value("transportJson"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("OPENAI_BASE_URL")], "./adapter.ts");
    link(
        module,
        false,
        &[Value("openAiRuntime"), Value("policy")],
        "./runtime.ts",
    );
    emit_adapter_types(module);
    let provider = || required("provider", "string");
    let model = || required("model", "string");
    let signal = || Parameter::optional("signal", named("AbortSignal"));
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    let options = || required("options", "OpenAiEmbeddingProviderOptions");
    let args = |name, method, index| {
        Parameter::required(
            name,
            TsType::Indexed(
                Box::new(applied("Args", vec![literal(method)])),
                Box::new(TsType::Literal(index)),
            ),
        )
    };
    let forward = |name, operation, params| method(name, operation, params, applied("Result", vec![literal(name)]));
    HandleClass {
        name: "OpenAiEmbeddingAdapter",
        parent: "EmbeddingAdapter",
        exported: false,
        comments: &[],
        params: vec![options()],
        handle: Handle::Receiver {
            entry: "glue",
            initializer: "Init",
        },
        methods: vec![
            forward("providerInfo", "ProviderInfo", vec![provider()]),
            forward("providerRetryPolicy", "Retry", vec![provider()]),
            forward("listEmbeddingModels", "List", vec![provider(), signal()]),
            forward("resolveEmbeddingModel", "Resolve", vec![provider(), model(), signal()]),
            forward(
                "embeddingProfile",
                "Profile",
                vec![
                    args("model", "embeddingProfile", "0".to_owned()),
                    args("request", "embeddingProfile", "1".to_owned()),
                ],
            ),
            forward(
                "prepareEmbeddingCall",
                "Prepare",
                vec![
                    provider(),
                    model(),
                    args("options", "prepareEmbeddingCall", "2".to_owned()),
                    Parameter::rest(
                        "invocation",
                        TsType::Syntax(Syntax::Tuple(
                            vec![
                                label("signal?", "AbortSignal"),
                                label("context?", "ModelInvocationContext"),
                            ],
                            false,
                        )),
                    ),
                ],
            ),
            forward(
                "embedBatch",
                "Batch",
                vec![args("batch", "embedBatch", "0".to_owned()), context()],
            ),
        ],
    }
    .emit(module);
    embedding_hooks(module);
    Bridge {
        name: "glue",
        source: BridgeSource::Symbol("ModelAdapter", "@alvin0/ai-agent-sdk/provider-http-bridge"),
        prefix: Some("embedding"),
        exported: false,
    }
    .emit(module);
    Function {
        name: "openAiEmbeddingAdapter",
        comments: &["Create the OpenAI embedding adapter."],
        overloads: vec![],
        signature: Signature::new(vec![options()], named("EmbeddingAdapter")),
        body: Body::Construct("OpenAiEmbeddingAdapter"),
    }
    .emit(module);
    Function {
        name: "openAiEmbeddingPlugin",
        comments: &["Create the OpenAI embedding provider plugin."],
        overloads: vec![],
        signature: Signature::new(
            vec![options()],
            super::openai::family("ComposableEmbeddingProviderPlugin"),
        ),
        body: Body::ReceiverGlue {
            entry: "glue",
            operation: "Plugin",
        },
    }
    .emit(module);
}

fn required(name: &'static str, ty: &'static str) -> Parameter {
    Parameter::required(name, named(ty))
}

fn method(name: &'static str, operation: &'static str, params: Vec<Parameter>, result: TsType) -> HandleMethod {
    HandleMethod {
        name,
        operation,
        signature: Signature::new(params, result),
    }
}

fn label(name: &'static str, ty: &'static str) -> TsType {
    TsType::Syntax(Syntax::TupleLabel(name, Box::new(named(ty))))
}

fn array(ty: &'static str, readonly: bool) -> TsType {
    TsType::Array(Box::new(named(ty)), readonly)
}

fn emit_adapter_types(module: &mut Module) {
    let method = TsType::KeyOf(Box::new(named("EmbeddingAdapter")));
    let method = method.render(&mut module.counts, 0, 0);
    module.line(&format!("type Method = {method}"));
    for (name, helper) in [("Args", "Parameters"), ("Result", "ReturnType")] {
        let ty = applied(
            helper,
            vec![TsType::Indexed(
                Box::new(named("EmbeddingAdapter")),
                Box::new(named("M")),
            )],
        );
        let ty = ty.render(&mut module.counts, 0, 0);
        module.line(&format!("type {name}<M extends Method> = {ty}"));
    }
}

fn embedding_hooks(module: &mut Module) {
    use super::{Hook, emit_hooks};
    emit_hooks(
        module,
        "hooks",
        &[
            Hook::Text("displayName", "OpenAI"),
            Hook::Alias("Adapter", "OpenAiEmbeddingAdapter"),
            Hook::Alias("defaultBaseUrl", "OPENAI_BASE_URL"),
            Hook::Value("openAiRuntime"),
            Hook::Value("policy"),
            Hook::Value("resolveRetryPolicy"),
            Hook::Value("defaultEmbeddingProfile"),
            Hook::Value("deriveSpaceId"),
            Hook::Value("resolveBatchLimits"),
            Hook::Value("defineEmbeddingProviderPlugin"),
            Hook::Value("validateBatchResult"),
            Hook::Value("captureTransportConnection"),
            Hook::Value("embeddingCatalogModelInfo"),
            Hook::Value("endpointHeaders"),
            Hook::Value("resolvedEmbeddingCatalogModelInfo"),
            Hook::Value("transportJson"),
        ],
    );
}
