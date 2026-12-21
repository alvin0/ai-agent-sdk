use super::super::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn provider_http_base_http_errors(module: &mut Module) {
    module.module_docs(&[
        "The HTTP-to-taxonomy mapping, re-exported at its original path.",
        "",
        "The table itself moved to {@link ../transport/errors} when the transport was",
        "split out: both pipelines map statuses identically, so the mapping belongs to the",
        "shared layer rather than beside SSE decoding. This module stays so existing",
        "importers of `base/http-errors.ts` keep working, and so the package's public",
        "surface is unchanged.",
        "",
        "@module ai-agent-sdk/providers/base/http-errors",
    ]);
    link(
        module,
        true,
        &[
            Value("httpErrorCode"),
            Value("parseErrorBody"),
            Value("requestIdFrom"),
            Value("retryAfterMs"),
            Type("ParsedErrorBody"),
        ],
        "../transport/errors.ts",
    );
}

pub(super) fn provider_http_base_index(module: &mut Module) {
    link(
        module,
        true,
        &[
            Value("DEFAULT_MAX_ERROR_BODY_BYTES"),
            Value("DEFAULT_MAX_REQUEST_BYTES"),
            Value("DEFAULT_MAX_RESPONSE_BYTES"),
            Value("DEFAULT_MAX_RESPONSE_CHUNKS"),
            Value("DEFAULT_REQUEST_LOGGER_TIMEOUT_MS"),
            Value("DEFAULT_REQUEST_TIMEOUT_MS"),
            Value("DEFAULT_STREAM_IDLE_TIMEOUT_MS"),
            Value("HttpModelAdapter"),
            Value("redactHeaders"),
            Type("HttpConnection"),
            Type("ProviderCatalogModel"),
            Type("ProviderRequest"),
            Type("ProviderRequestLogger"),
            Type("ProviderRequestLogRecord"),
            Type("ProviderResponseLogger"),
            Type("ProviderResponseLogRecord"),
        ],
        "./http-adapter.ts",
    );
    link(
        module,
        true,
        &[
            Value("httpErrorCode"),
            Value("parseErrorBody"),
            Value("requestIdFrom"),
            Value("retryAfterMs"),
            Type("ParsedErrorBody"),
        ],
        "./http-errors.ts",
    );
}

pub(super) fn provider_http_index(module: &mut Module) {
    module.module_docs(&["Universal fetch/SSE provider pipeline and configurable endpoint adapter."]);
    link(module, true, &[], "./stream/sse.ts");
    link(
        module,
        true,
        &[Value("captureTransportConnection"), Type("HttpTransportConnection")],
        "./transport/connection.ts",
    );
    link(
        module,
        true,
        &[Value("resolveTransportLimits"), Type("ResolvedTransportLimits")],
        "./transport/limits.ts",
    );
    link(
        module,
        true,
        &[
            Type("HttpTransportRequestInput"),
            Type("HttpTransportSession"),
            Type("PreparedWireBody"),
            Type("WireBodySource"),
        ],
        "./transport/session.ts",
    );
    link(module, true, &[], "./base/index.ts");
    link(module, true, &[], "./base/context-policy.ts");
    link(module, true, &[], "./configurable/http-provider.ts");
    link(
        module,
        true,
        &[Value("FieldFallbackAdapter"), Type("FieldFallbackOptions")],
        "./configurable/field-fallback.ts",
    );
    link(module, true, &[], "./configurable/runtime-provider.ts");
    module.star("./configurable/runtime-types.ts");
    link(module, true, &[], "./observation/operations.ts");
    link(module, true, &[], "./protocol/protocol.ts");
    link(
        module,
        true,
        &[Value("withCredentialRefresh"), Value("credentialLoginId")],
        "./transport/credential-refresh.ts",
    );
    link(module, true, &[Value("mergeRequestBody")], "./common/body-merge.ts");
    link(
        module,
        true,
        &[Value("endpointHeaders"), Type("HeaderContext")],
        "./common/endpoint-headers.ts",
    );
    link(module, true, &[], "./transport/embedding-connection.ts");
    link(
        module,
        true,
        &[
            Value("isJsonMediaType"),
            Value("transportJson"),
            Value("JSON_MEDIA_TYPES"),
        ],
        "./transport/json.ts",
    );
}

pub(super) fn provider_http_protocol_config(module: &mut Module) {
    link(
        module,
        true,
        &[
            Value("HTTP_PROTOCOL_API_VERSION"),
            Value("HTTP_PROTOCOL_LIMITS"),
            Value("HTTP_PROVIDER_ERROR_CODES"),
        ],
        "../common/config.ts",
    );
}

pub(super) fn provider_http_transport_index(module: &mut Module) {
    module.module_docs(&[
        "Internal barrel for the shared HTTP transport layer.",
        "",
        "Mostly internal: the session, stream and JSON pipelines are consumed from inside",
        "this package. The exception is the embedding route configuration, which the",
        "embedding adapters in other packages declare against, so it is re-exported from",
        "the package root as well.",
        "",
        "@module ai-agent-sdk/providers/transport",
    ]);
    link(
        module,
        true,
        &[Value("captureTransportConnection"), Type("HttpTransportConnection")],
        "./connection.ts",
    );
    link(
        module,
        true,
        &[
            Value("embeddingCatalogModelInfo"),
            Value("resolvedEmbeddingCatalogModelInfo"),
            Type("EmbeddingCatalogModel"),
            Type("EmbeddingHttpConnection"),
        ],
        "./embedding-connection.ts",
    );
    link(
        module,
        true,
        &[
            Value("httpErrorCode"),
            Value("parseErrorBody"),
            Value("requestIdFrom"),
            Value("retryAfterMs"),
            Type("ParsedErrorBody"),
        ],
        "./errors.ts",
    );
    link(
        module,
        true,
        &[
            Value("abortError"),
            Value("cancelResponseBody"),
            Value("endpointUrl"),
            Value("raceWithSignal"),
            Value("redactHeaders"),
            Value("safeProviderFailure"),
            Value("withAbortSignal"),
        ],
        "./http.ts",
    );
    link(
        module,
        true,
        &[
            Value("DEFAULT_MAX_ERROR_BODY_BYTES"),
            Value("DEFAULT_MAX_REQUEST_BYTES"),
            Value("DEFAULT_MAX_RESPONSE_BYTES"),
            Value("DEFAULT_MAX_RESPONSE_CHUNKS"),
            Value("DEFAULT_REQUEST_LOGGER_TIMEOUT_MS"),
            Value("DEFAULT_REQUEST_TIMEOUT_MS"),
            Value("positiveFinite"),
            Value("positiveInteger"),
            Value("resolveTransportLimits"),
            Type("ResolvedTransportLimits"),
        ],
        "./limits.ts",
    );
    link(
        module,
        true,
        &[
            Value("isJsonMediaType"),
            Value("transportJson"),
            Value("JSON_MEDIA_TYPES"),
        ],
        "./json.ts",
    );
    link(
        module,
        true,
        &[
            Value("withTransportSession"),
            Type("HttpTransportRequestInput"),
            Type("HttpTransportSession"),
            Type("PreparedWireBody"),
            Type("TransportAttemptStatus"),
            Type("WireBodySource"),
            Type("WireRequestRecord"),
        ],
        "./session.ts",
    );
    link(module, true, &[Value("transportStream")], "./stream.ts");
}
