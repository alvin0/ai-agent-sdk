use super::super::super::*;

external! { host ResolvedRetryPolicy => TypeResolvedRetryPolicy }

record! {
    #[doc = "The transport-shared half of a connection snapshot."]
    exported named host HttpTransportConnection {
        #[doc = "Endpoint base; the pipeline's endpoint path is appended."]
        readonly base_url: String => "baseUrl";
        #[doc = "Every header for the request, INCLUDING authorization."]
        #[doc = ""]
        #[doc = "Resolved together with the endpoint so the credential travels with the URL it"]
        #[doc = "will be sent to. The transport adds attribution and `accept` on top."]
        readonly headers: Readonly<Record<String, String>> => "headers";
        #[doc = "Agent headers validated as endpoint configuration, before applying authentication."]
        readonly endpoint_headers: Readonly<Record<String, String>> => "endpointHeaders", "Option::is_none";
        #[doc = "Auth-produced names that must be redacted regardless of spelling."]
        readonly sensitive_header_names: ReadonlyArray<String> => "sensitiveHeaderNames", "Option::is_none";
        #[doc = "Auth-produced query-string parameters (`auth: [{ kind: 'query', ... }]`), merged onto the request \
            path."]
        readonly query_overrides: Readonly<Record<String, String>> => "queryOverrides", "Option::is_none";
        #[doc = "Names in {@link queryOverrides} that must be redacted in logs."]
        readonly sensitive_query_param_names: ReadonlyArray<String> => "sensitiveQueryParamNames", "Option::is_none";
        #[doc = "Optional provider lifetime signal."]
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "End-to-end request/stream timeout."]
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        #[doc = "Maximum serialized outbound request bytes."]
        readonly max_request_bytes: f64 => "maxRequestBytes", "Option::is_none";
        #[doc = "Maximum cumulative successful response bytes."]
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Maximum raw chunks accepted from a successful response."]
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        #[doc = "Maximum bytes read from a non-success response."]
        readonly max_error_body_bytes: f64 => "maxErrorBodyBytes", "Option::is_none";
        #[doc = "Maximum time granted to the optional request logger."]
        readonly request_logger_timeout_ms: f64 => "requestLoggerTimeoutMs", "Option::is_none";
        #[doc = "Permit cleartext HTTP explicitly, for trusted local development endpoints only."]
        readonly allow_insecure_http: bool => "allowInsecureHttp", "Option::is_none";
        #[doc = "Captured fetch implementation; omission uses the platform global."]
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "Retry policy this route owns."]
        readonly retry_policy: ResolvedRetryPolicy => "retryPolicy";
    }
}

publish! {
    emit_0
    imports []
    items [
        HttpTransportConnection,
    ]
}

pub mod symbols {
    symbols! {
        TypeResolvedRetryPolicy => "ResolvedRetryPolicy",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
