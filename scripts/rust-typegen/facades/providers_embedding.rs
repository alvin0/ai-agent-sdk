use super::super::{
    Binding::{Type, Value},
    Body, Function, Handle, HandleClass, HandleMethod, Module, Parameter, Signature, applied, export_string, link,
    named,
};
use super::family::{constants, family_type};
use super::family_shape::{embedding_catalog, embedding_hooks, symbol_dispatch};
use crate::render::{Syntax, Type as Ty, literal};

const OPTIONS: &str = "GeminiEmbeddingProviderOptions";
const ADAPTER: &str = "GeminiEmbeddingAdapter";

pub(super) fn gemini_embedding(module: &mut Module) {
    link(module, false, &[Type(OPTIONS)], "./embedding-types.ts");
    link(module, true, &[Type(OPTIONS)], "./embedding-types.ts");
    link(
        module,
        false,
        &[
            Value("ModelAdapter"),
            Value("ModelError"),
            Value("resolveRetryPolicy"),
            Type("ModelInvocationContext"),
        ],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[
            Value("EmbeddingAdapter"),
            Value("defaultEmbeddingProfile"),
            Value("deriveSpaceId"),
            Value("resolveBatchLimits"),
            Value("EmbeddingError"),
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
            Type("EmbeddingCatalogModel"),
        ],
        "@alvin0/ai-agent-sdk-provider-http",
    );
    link(module, false, &[Value("rust")], "./rust.ts");
    export_string(module, "GEMINI_EMBEDDING_BASE_URL", constants::GEMINI_BASE_URL);
    handle(module);
    embedding_hooks(module, ADAPTER, "Gemini");
    symbol_dispatch(module, "provider-gemini", Some("embedding"));
    embedding_catalog(module, "GEMINI_EMBEDDING_MODELS", "glue", "Catalog");
    let options = || vec![Parameter::required("options", named(OPTIONS))];
    Function {
        name: "geminiEmbeddingAdapter",
        comments: &["Create the Gemini embedding adapter."],
        overloads: vec![],
        signature: Signature::new(options(), named("EmbeddingAdapter")),
        body: Body::Construct(ADAPTER),
    }
    .emit(module);
    Function {
        name: "geminiEmbeddingPlugin",
        comments: &["Create the Gemini embedding provider plugin."],
        overloads: vec![],
        signature: Signature::new(options(), family_type("ComposableEmbeddingProviderPlugin", "gemini")),
        body: Body::ReceiverGlue {
            entry: "glue",
            operation: "Plugin",
        },
    }
    .emit(module);
}

fn handle(module: &mut Module) {
    let provider = || Parameter::required("provider", named("string"));
    let model = || Parameter::required("model", named("string"));
    let signal = || Parameter::optional("signal", named("AbortSignal"));
    let context = || Parameter::optional("context", named("ModelInvocationContext"));
    let args = |name, method, index: usize| {
        Parameter::required(
            name,
            Ty::Indexed(
                Box::new(applied("Parameters", vec![adapter_method(method)])),
                Box::new(Ty::Literal(index.to_string())),
            ),
        )
    };
    let forward = |name, operation, params| HandleMethod {
        name,
        operation,
        signature: Signature::new(params, applied("ReturnType", vec![adapter_method(name)])),
    };
    HandleClass {
        name: ADAPTER,
        parent: "EmbeddingAdapter",
        exported: false,
        comments: &[],
        params: vec![Parameter::required("options", named(OPTIONS))],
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
                    args("model", "embeddingProfile", 0),
                    args("request", "embeddingProfile", 1),
                ],
            ),
            forward(
                "prepareEmbeddingCall",
                "Prepare",
                vec![
                    provider(),
                    model(),
                    args("options", "prepareEmbeddingCall", 2),
                    Parameter::rest(
                        "invocation",
                        Ty::Syntax(Syntax::Tuple(
                            vec![
                                Ty::Syntax(Syntax::TupleLabel("signal?", Box::new(named("AbortSignal")))),
                                Ty::Syntax(Syntax::TupleLabel(
                                    "context?",
                                    Box::new(named("ModelInvocationContext")),
                                )),
                            ],
                            false,
                        )),
                    ),
                ],
            ),
            forward("embedBatch", "Batch", vec![args("batch", "embedBatch", 0), context()]),
        ],
    }
    .emit(module);
}

fn adapter_method(method: &str) -> Ty {
    Ty::Indexed(Box::new(named("EmbeddingAdapter")), Box::new(literal(method)))
}
