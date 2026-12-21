use super::super::super::*;
use super::super::provider_copilot::auth::CopilotCredentialSnapshot;
use super::super::provider_copilot::common_http::CopilotHttpOptions;

external! { data CopilotEditorHeaders => TypeCopilotEditorHeaders }
external! { host CredentialOperationOptions => TypeCredentialOperationOptions }
external! { host ModelInvocationContext => TypeModelInvocationContext }

record! {
    #[doc = "Settings for one token exchange. Every field is optional; every default is a bound."]
    exported named host CopilotExchangeOptions
        extends [CopilotHttpOptions]
        flatten [base: CopilotHttpOptions] {
        #[doc = "Overrides {@link DEFAULT_GITHUB_API_BASE_URL}; pinned as its own origin."]
        readonly github_api_base_url: String => "githubApiBaseUrl", "Option::is_none";
        #[doc = "Overrides for the two mandatory editor headers."]
        readonly editor_headers: CopilotEditorHeaders => "editorHeaders", "Option::is_none";
        #[doc = "Further secret values to strike out of any body this exchange retains,"]
        #[doc = "beyond the credential it sends itself."]
        #[doc = ""]
        #[doc = "Requirement 13.7 is stated over BOTH tokens, not just the one a given request"]
        #[doc = "carries, and an exchange knows only its own. The remaining value — the"]
        #[doc = "`Copilot_Api_Token` currently held — reaches this path from"]
        #[doc = "{@link createCopilotTokenCache}, which is the one component holding both at"]
        #[doc = "once. Without it, a body echoing the live API token back would travel into"]
        #[doc = "`cause` intact, because the redaction here would be looking for the wrong"]
        #[doc = "string."]
        readonly additional_secrets: ReadonlyArray<String> => "additionalSecrets", "Option::is_none";
    }
}

record! {
    #[doc = "The result of one `Copilot_Token_Exchange`, held in process memory only."]
    #[doc = ""]
    #[doc = "Structurally satisfies `CopilotTokenExpiry` from `./auth.ts`, so `shouldExchange`"]
    #[doc = "accepts one of these with no conversion."]
    exported named data CopilotApiToken {
        #[doc = "Bearer token for the Copilot API base. Short-lived, ~25 minutes."]
        readonly token: String => "token";
        #[doc = "Expiry instant in epoch MILLISECONDS, derived from `expires_at` (seconds)."]
        readonly expires_at_ms: f64 => "expiresAtMs";
        #[doc = "The endpoint's `refresh_in` hint in seconds, when it sent a usable one. ADVISORY."]
        readonly refresh_in_seconds: f64 => "refreshInSeconds", "Option::is_none";
        #[doc = "The endpoint's declared `endpoints.api`, when present."]
        #[doc = ""]
        #[doc = "MUST NOT be used as a base URL. A server-designated base URL is a redirect"]
        #[doc = "under another name, and Requirements 3.8/7.8 settled that this SDK does not"]
        #[doc = "follow provider-controlled redirection. This field exists so `--status` can"]
        #[doc = "print it and so a configuration drift is visible. See DD-6."]
        readonly declared_api_endpoint: String => "declaredApiEndpoint", "Option::is_none";
    }
}

record! {
    #[doc = "A cache entry, bound to exactly the credential that produced it."]
    #[doc = ""]
    #[doc = "The pair `(sourceToken, sourceRevision)` is the whole key: signing in as a"]
    #[doc = "different account invalidates the entry the moment the store returns a"]
    #[doc = "different token value, with no TTL involved and no clock consulted."]
    exported named data CopilotTokenCacheEntry {
        #[doc = "The token this credential produced."]
        readonly api: CopilotApiToken => "api";
        #[doc = "The `GitHub_User_Token` value used. Compared with `===`."]
        readonly source_token: String => "sourceToken";
        #[doc = "The store revision at read time, or `null` for a store without revisions."]
        readonly source_revision: Either<String, Null> => "sourceRevision";
    }
}

record! {
    #[doc = "The process-memory cache in front of {@link exchangeCopilotToken}."]
    #[doc = ""]
    #[doc = "Owned by an adapter instance, and injectable through the adapter's `tokenCache`"]
    #[doc = "option so several routes sharing one unchanged credential exchange once rather"]
    #[doc = "than once per route."]
    exported named host CopilotTokenCache {
        #[doc = "Return a live `Copilot_Api_Token` for this credential, exchanging when due."]
        #[doc = ""]
        #[doc = "Concurrent calls that all need an exchange are COALESCED into exactly one"]
        #[doc = "in-flight exchange (Requirement 5.4)."]
        #[doc = "@param source - one read of the credential store, revision included."]
        #[doc = "@param operation - the calling operation; only its signal is read, and it"]
        #[doc = "  bounds THIS caller's wait, never the shared exchange."]
        #[doc = "@param context - invocation context for the observation record, when there is one."]
        #[doc = "@returns a token that is live as of the decision moment."]
        method acquire:
            JsFn<
                (
                    Arg<symbols::Source, CopilotCredentialSnapshot>,
                    Arg<symbols::Operation, CredentialOperationOptions>,
                    OptArg<symbols::Context, ModelInvocationContext>,
                ),
                Promise<CopilotApiToken>,
            > => "acquire";
        #[doc = "Drop the current entry; used when the API surface rejects a token before its expiry."]
        method invalidate: JsFn<(), Void> => "invalidate";
    }
}

record! {
    #[doc = "Settings for {@link createCopilotTokenCache}: the exchange settings, plus a clock."]
    exported named host CopilotTokenCacheOptions
        extends [CopilotExchangeOptions]
        flatten [base: CopilotExchangeOptions] {
        #[doc = "Provider name on the observation record. Defaults to {@link COPILOT_PROVIDER_ID}."]
        #[doc = ""]
        #[doc = "An adapter with a custom `id` passes it here so the record names the provider"]
        #[doc = "the caller configured rather than the family."]
        readonly provider_id: String => "providerId", "Option::is_none";
        #[doc = "Exchange this long before expiry. Defaults to `COPILOT_TOKEN_EXCHANGE_MARGIN_MS`."]
        readonly margin_ms: f64 => "marginMs", "Option::is_none";
        #[doc = "The clock the exchange decision reads, injectable so a test places `now`"]
        #[doc = "exactly on a boundary instead of waiting for one."]
        readonly now: JsFn<(), f64> => "now", "Option::is_none";
    }
}

publish! {
    emit_0
    imports []
    items [
        CopilotExchangeOptions,
        CopilotApiToken,
        CopilotTokenCacheEntry,
        CopilotTokenCache,
        CopilotTokenCacheOptions,
    ]
}

pub mod symbols {
    symbols! {
        Context => "context",
        Operation => "operation",
        Source => "source",
        TypeCopilotEditorHeaders => "CopilotEditorHeaders",
        TypeCredentialOperationOptions => "CredentialOperationOptions",
        TypeModelInvocationContext => "ModelInvocationContext",
    }
}
