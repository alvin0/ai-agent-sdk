use super::super::{
    Binding::Value,
    Module, Parameter, Signature,
    abstract_shape::{self, Argument, Method, MethodBody},
    applied, link, named,
};
use crate::render::{Syntax, Type};

pub(super) fn emit(module: &mut Module) {
    link(
        module,
        false,
        &[Value("requireRustRuntime")],
        "../internal/rust-runtime/index.ts",
    );
    link(
        module,
        false,
        &[Value("resolveModel"), Value("prepare")],
        "./adapter-transport.ts",
    );
    link(module, false, &[Value("defaultEmbeddingProfile")], "./profile.ts");
    crate::contracts::embedding::adapter::emit(module);
    let mut methods = metadata();
    methods.extend(dispatch());
    abstract_shape::emit(module, "EmbeddingAdapter", methods);
}

fn method(name: &'static str, params: Vec<Parameter>, result: Type, data: (MethodBody, crate::render::Docs)) -> Method {
    Method {
        name,
        signature: Signature::new(params, result),
        body: data.0,
        comments: data.1,
    }
}

fn metadata() -> Vec<Method> {
    let param = |name, ty| Parameter::required(name, named(ty));
    let signal = || Parameter::optional("_signal", named("AbortSignal"));
    let bind = |operation, args| MethodBody::Binding {
        family: "adapterDefaults",
        operation,
        args,
    };
    let promise = |ty| applied("Promise", vec![named(ty)]);
    let argument = Argument::Name;
    vec![
        method(
            "providerInfo",
            vec![param("provider", "string")],
            named("ProviderInfo"),
            (
                bind("provider", vec![Argument::Receiver, argument("provider")]),
                &["Describe one provider route owned by this adapter."],
            ),
        ),
        method(
            "providerRetryPolicy",
            vec![param("_provider", "string")],
            Type::Union(vec![named("ResolvedRetryPolicy"), named("undefined")]),
            (
                MethodBody::Undefined,
                &["The route's retry policy, or `undefined` to accept the runtime defaults."],
            ),
        ),
        method(
            "listEmbeddingModels",
            vec![param("_provider", "string"), signal()],
            applied(
                "Promise",
                vec![Type::Array(Box::new(named("EmbeddingModelInfo")), true)],
            ),
            (
                bind("list", vec![Argument::Receiver]),
                &["List the embedding models advertised for a route."],
            ),
        ),
        method(
            "resolveEmbeddingModel",
            vec![param("provider", "string"), param("model", "string"), signal()],
            promise("ResolvedEmbeddingModelInfo"),
            (
                MethodBody::Forward("resolveModel"),
                &["Resolve metadata for one exact embedding model."],
            ),
        ),
    ]
}

fn dispatch() -> Vec<Method> {
    let param = |name, ty| Parameter::required(name, named(ty));
    let promise = |ty| applied("Promise", vec![named(ty)]);
    vec![
        method(
            "embeddingProfile",
            vec![
                param("model", "ResolvedEmbeddingModelInfo"),
                param("request", "EmbeddingProfileInput"),
            ],
            named("EmbeddingProfile"),
            (
                MethodBody::Forward("defaultEmbeddingProfile"),
                &["Declare the profile for one concrete call configuration."],
            ),
        ),
        method(
            "prepareEmbeddingCall",
            vec![
                param("provider", "string"),
                param("model", "string"),
                param("options", "PrepareEmbeddingOptions"),
                Parameter::rest(
                    "runtime",
                    Type::Syntax(Syntax::Tuple(
                        vec![
                            Type::Syntax(Syntax::OptionalTupleElement(Box::new(named("AbortSignal")))),
                            Type::Syntax(Syntax::OptionalTupleElement(Box::new(named("ModelInvocationContext")))),
                        ],
                        false,
                    )),
                ),
            ],
            promise("PreparedEmbeddingCall"),
            (
                MethodBody::ForwardSelf("prepare"),
                &["Bind resolved metadata to the exact generation that will dispatch."],
            ),
        ),
        method(
            "embedBatch",
            vec![
                param("batch", "EmbeddingBatchRequest"),
                Parameter::optional("context", named("ModelInvocationContext")),
            ],
            promise("EmbeddingBatchResult"),
            (
                MethodBody::Abstract,
                &["Perform exactly one physical embedding request."],
            ),
        ),
    ]
}
