use super::super::super::*;
use super::super::provider_codex::common_store_types::CodexAuthFile;
use super::super::provider_codex::common_store_types::CodexAuthStore;
use super::super::provider_codex::common_store_types::CodexCredentialStore;

union! {
    exported named host AnyCodexStore {
        CodexAuthStore(CodexAuthStore),
        CodexCredentialStore(CodexCredentialStore),
    }
}

record! {
    exported named data CodexStoreSnapshot {
        required_readonly file: MaybeUndefined<CodexAuthFile> => "file", "Option::is_none";
        readonly revision: Either<String, Null> => "revision";
    }
}

publish! {
    emit_0
    imports []
    items [
        AnyCodexStore,
        CodexStoreSnapshot,
    ]
}

record! {
    #[doc = "Shared settings for the OAuth calls."]
    exported named host CodexOAuthOptions {
        #[doc = "Auth issuer base URL; defaults to {@link DEFAULT_CODEX_ISSUER}."]
        mutable issuer: String => "issuer", "Option::is_none";
        #[doc = "OAuth client id; defaults to {@link CODEX_CLIENT_ID}."]
        mutable client_id: String => "clientId", "Option::is_none";
        #[doc = "Cancellation for the whole flow."]
        mutable signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "HTTP implementation for tests and non-browser runtimes."]
        mutable fetch: ValueQuery<symbols::ValueFetch> => "fetch", "Option::is_none";
        #[doc = "Deadline for each auth HTTP request. Defaults to 30 seconds."]
        mutable request_timeout_ms: f64 => "requestTimeoutMs", "Option::is_none";
        #[doc = "Maximum auth response bytes retained or parsed. Defaults to 1 MiB."]
        mutable max_response_bytes: f64 => "maxResponseBytes", "Option::is_none";
        #[doc = "Maximum auth response chunks accepted. Defaults to 10,000."]
        mutable max_response_chunks: f64 => "maxResponseChunks", "Option::is_none";
        #[doc = "Permit an http:// issuer for a trusted local test endpoint. Defaults to false."]
        mutable allow_insecure_issuer: bool => "allowInsecureIssuer", "Option::is_none";
    }
}

record! {
    #[doc = "Settings for reading credentials from any store and optionally refreshing them."]
    exported named host GetCodexTokensOptions
        extends [CodexOAuthOptions]
        flatten [base: CodexOAuthOptions] {
        #[doc = "Defaults to true. Set false to read the stored tokens without refreshing."]
        readonly refresh_if_needed: bool => "refreshIfNeeded", "Option::is_none";
        #[doc = "Require an atomic credential commit before rotating a grant. Fresh legacy credentials can still be"]
        #[doc = "read."]
        readonly require_versioned_refresh: bool => "requireVersionedRefresh", "Option::is_none";
    }
}

record! {
    #[doc = "A pending device authorization the user has to approve."]
    exported named data CodexDeviceCode {
        #[doc = "URL to open in a browser."]
        mutable verification_url: String => "verificationUrl";
        #[doc = "One-time code the user types there."]
        mutable user_code: String => "userCode";
        #[doc = "Opaque server-side handle for this authorization."]
        mutable device_auth_id: String => "deviceAuthId";
        #[doc = "Seconds to wait between polls."]
        mutable interval_seconds: f64 => "intervalSeconds";
    }
}

record! {
    #[doc = "Progress reported while a device-code login runs."]
    exported named host CodexLoginProgress {
        #[doc = "The code is ready; show it to the user."]
        mutable on_prompt: JsFn<(Arg<symbols::Code, CodexDeviceCode>,), Void> => "onPrompt", "Option::is_none";
        #[doc = "Called before each poll, so a CLI can show that it is still waiting."]
        mutable on_poll: JsFn<(Arg<symbols::ElapsedMs, f64>,), Void> => "onPoll", "Option::is_none";
    }
}

record! {
    #[doc = "What the poll endpoint hands back once the user approves."]
    exported named data AuthorizationGrant {
        mutable authorization_code: String => "authorizationCode";
        mutable code_verifier: String => "codeVerifier";
    }
}

record! {
    #[doc = "Result of a completed device-code login."]
    exported named data CodexLoginResult {
        #[doc = "Where the credentials were written."]
        mutable location: String => "location";
        #[doc = "Signed-in account email, when the token discloses one."]
        required_mutable email: MaybeUndefined<String> => "email", "Option::is_none";
        #[doc = "Workspace/account id that requests will carry."]
        required_mutable account_id: MaybeUndefined<String> => "accountId", "Option::is_none";
        #[doc = "Plan type, when disclosed."]
        required_mutable plan_type: MaybeUndefined<String> => "planType", "Option::is_none";
    }
}

publish! {
    emit_1
    imports []
    items [
        CodexOAuthOptions,
        GetCodexTokensOptions,
        CodexDeviceCode,
        CodexLoginProgress,
        AuthorizationGrant,
        CodexLoginResult,
    ]
}

pub mod symbols {
    symbols! {
        Code => "code",
        ElapsedMs => "elapsedMs",
        ValueFetch => "fetch",
    }
}
