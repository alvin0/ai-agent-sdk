use super::super::{
    Binding::{Type, Value},
    Module, Parameter, Signature, applied, hooks, link, named,
};
use super::call_shape::{Arg, Call, Target};
use crate::companions::provider_http;
use crate::render::{Generic, Type as Ty};

pub(super) fn protocol(module: &mut Module) {
    import_runtime(module, "../transport/bridge.ts");
    link(module, false, &[Type("SseEvent")], "../stream/sse.ts");
    link(module, false, &[Type("ProviderRequest")], "../base/http-adapter.ts");
    link(module, false, &[Type("ProviderProtocolChunk")], "../stream/types.ts");
    link(
        module,
        true,
        &[Value("HTTP_PROTOCOL_API_VERSION"), Value("HTTP_PROVIDER_ERROR_CODES")],
        "./config.ts",
    );
    link(module, true, &[Value("defineWireProtocol")], "./definition.ts");
    provider_http::protocol_protocol::emit_0(module);
    provider_http::protocol_protocol::emit_1(module);
    runtime_call(
        module,
        "resolveDialect",
        "resolveDialect",
        &["Merge an endpoint's partial dialect over a protocol's defaults."],
        Signature {
            generic: vec![bounded("Dialect", "object")],
            params: vec![
                Parameter::required("protocol", applied("WireProtocol", vec![named("Dialect")])),
                Parameter::required(
                    "overrides",
                    Ty::Union(vec![applied("Partial", vec![named("Dialect")]), named("undefined")]),
                ),
            ],
            result: named("Dialect"),
        },
        Arg::Record(vec![]),
    );
}

pub(super) fn connection(module: &mut Module) {
    link(
        module,
        false,
        &[Value("attributionHeaders"), Type("ResolvedRetryPolicy")],
        "@alvin0/ai-agent-sdk-core",
    );
    link(
        module,
        false,
        &[Value("mergeHeaderLayers")],
        "../common/header-layers.ts",
    );
    import_runtime(module, "./bridge.ts");
    module.line("const hooks: object = { attributionHeaders, mergeHeaderLayers }");
    module.line("export { hooks as transportHooks }");
    let connection = |ty| Parameter::required("connection", named(ty));
    let generic = || vec![bounded("T", "HttpTransportConnection")];
    runtime_call(
        module,
        "markCapturedConnection",
        "connectionMark",
        &[],
        Signature {
            generic: generic(),
            params: vec![connection("T")],
            result: named("T"),
        },
        Arg::Ref("hooks"),
    );
    runtime_call(
        module,
        "isCapturedConnection",
        "connectionMarked",
        &[],
        Signature::new(vec![connection("HttpTransportConnection")], named("boolean")),
        Arg::Ref("hooks"),
    );
    provider_http::transport_connection::emit_0(module);
    runtime_call(
        module,
        "captureTransportConnection",
        "connectionCapture",
        &["Merge the transport's own header layer beneath the snapshot's auth layer, once."],
        Signature {
            generic: generic(),
            params: vec![
                connection("T"),
                Parameter::required(
                    "transportHeaders",
                    applied(
                        "Readonly",
                        vec![applied("Record", vec![named("string"), named("string")])],
                    ),
                ),
            ],
            result: named("T"),
        },
        Arg::Ref("hooks"),
    );
}

pub(super) fn embedding_connection(module: &mut Module) {
    link(
        module,
        false,
        &[
            Type("EmbeddingModelInfo"),
            Type("EmbeddingNormalization"),
            Type("EmbeddingPurposeHandling"),
            Type("ResolvedEmbeddingModelInfo"),
        ],
        "@alvin0/ai-agent-sdk-core/embedding",
    );
    import_runtime(module, "./bridge.ts");
    link(module, false, &[Type("HttpTransportConnection")], "./connection.ts");
    provider_http::transport_embedding_connection::emit_0(module);
    hooks(module, "hooks", &[]);
    runtime_call(
        module,
        "embeddingCatalogModelInfo",
        "embeddingCatalogModel",
        &[],
        Signature::new(
            vec![
                Parameter::required("provider", named("string")),
                Parameter::required("model", named("EmbeddingCatalogModel")),
            ],
            named("EmbeddingModelInfo"),
        ),
        Arg::Ref("hooks"),
    );
    runtime_call(
        module,
        "resolvedEmbeddingCatalogModelInfo",
        "embeddingResolveCatalogModel",
        &[],
        Signature::new(
            vec![
                Parameter::required("provider", named("string")),
                Parameter::required("modelId", named("string")),
                Parameter::required("models", Ty::Array(Box::new(named("EmbeddingCatalogModel")), true)),
            ],
            named("ResolvedEmbeddingModelInfo"),
        ),
        Arg::Ref("hooks"),
    );
}

fn bounded(name: &'static str, upper: &'static str) -> Generic {
    Generic {
        name,
        constraint: Some(named(upper)),
        default: None,
    }
}

fn import_runtime(module: &mut Module, path: &str) {
    link(module, false, &[Value("requireProviderHttpRuntime")], path);
}

fn runtime_call(
    module: &mut Module,
    name: &'static str,
    operation: &'static str,
    docs: super::super::Docs,
    signature: Signature,
    hooks: Arg,
) {
    let fields = signature.params.iter().map(|param| Arg::Ref(param.name)).collect();
    Call {
        name,
        docs,
        signature,
        target: Target::Runtime {
            accessor: "requireProviderHttpRuntime",
            method: "glue",
        },
        args: vec![Arg::Text(operation), Arg::Array(fields), hooks],
        cast: true,
        returns: true,
    }
    .emit(module);
}
