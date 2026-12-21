use super::super::super::*;

external! { host CopilotHttpOperation => TypeCopilotHttpOperation }
external! { host RequestInit => TypeRequestInit }
external! { host URL => TypeUrl }

literals! {
    #[doc = "Which of the three configurable origins a pin came from."]
    #[doc = ""]
    #[doc = "The field name travels with the pin so an origin error can name the option the"]
    #[doc = "caller has to fix, rather than saying \"origin invalid\" about one of three"]
    #[doc = "settings."]
    exported named CopilotOriginField {
        OauthIssuer => "oauthIssuer",
        GithubApiBaseUrl => "githubApiBaseUrl",
        BaseUrl => "baseUrl",
    }
}

record! {
    #[doc = "A validated, pinned origin: the only thing {@link copilotFetch} accepts as a target."]
    exported named data CopilotOrigin {
        #[doc = "The option this pin came from."]
        readonly field: CopilotOriginField => "field";
        #[doc = "Normalized base URL with trailing slashes removed. Safe to concatenate a path onto."]
        readonly href: String => "href";
        #[doc = "The serialized origin every request URL is compared against."]
        readonly origin: String => "origin";
    }
}

record! {
    #[doc = "Shared HTTP settings. Every field is optional and every default is a bound, not \"unlimited\"."]
    exported named host CopilotHttpOptions {
        #[doc = "Cancellation for the request and for the body read."]
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "HTTP implementation, for tests and non-browser runtimes."]
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        #[doc = "Deadline for one request. Defaults to {@link COPILOT_DEFAULT_REQUEST_TIMEOUT_MS}."]
        readonly request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        #[doc = "Maximum response bytes. Defaults to {@link COPILOT_DEFAULT_MAX_RESPONSE_BYTES}."]
        readonly max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Maximum response chunks. Defaults to {@link COPILOT_DEFAULT_MAX_RESPONSE_CHUNKS}."]
        readonly max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        #[doc = "Permit an `http:` origin for a trusted local test endpoint. Defaults to false."]
        #[doc = ""]
        #[doc = "A separate, explicitly enabled option rather than a lenient default, because"]
        #[doc = "cleartext HTTP here carries a bearer token (Requirement 2.2)."]
        readonly allow_insecure_issuer: bool => "allowInsecureIssuer", "Option::is_none";
    }
}

record! {
    #[doc = "One request, carrying the origin it is pinned to and the call site it belongs to."]
    exported named host CopilotRequest {
        #[doc = "The pin from {@link issuerOf}. The URL must be on this origin."]
        readonly pinned: CopilotOrigin => "pinned";
        #[doc = "Absolute target URL; build it with {@link copilotUrl} to keep it on the pin."]
        readonly url: Either<String, URL> => "url";
        #[doc = "Which call site this is, for the redirect error."]
        readonly operation: CopilotHttpOperation => "operation";
        #[doc = "Method, headers and body. `signal` and `redirect` are set by this module."]
        readonly init: RequestInit => "init";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotOriginField,
        CopilotOrigin,
        CopilotHttpOptions,
        CopilotRequest,
    ]
}

pub mod symbols {
    symbols! {
        TypeCopilotHttpOperation => "CopilotHttpOperation",
        TypeRequestInit => "RequestInit",
        TypeUrl => "URL",
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
