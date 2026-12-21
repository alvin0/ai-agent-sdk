use super::super::super::*;
use super::super::provider_codex::common_store_types::CodexAuthStore;
use super::super::provider_codex::common_store_types::CodexCredentialStore;
use super::super::provider_codex::oauth_types::CodexOAuthOptions;

record! {
    #[doc = "One rolling usage window of a Codex plan limit."]
    #[doc = ""]
    #[doc = "Codex plans meter usage as a percentage of a rolling window rather than as a"]
    #[doc = "token count, so `usedPercent` is the authoritative figure and the rest is derived"]
    #[doc = "or optional."]
    exported named data CodexUsageWindow {
        #[doc = "Share of the window already used, as reported (0–100; may exceed 100 when over the limit)."]
        readonly used_percent: f64 => "usedPercent";
        #[doc = "`100 - usedPercent`, clamped to 0–100."]
        readonly remaining_percent: f64 => "remainingPercent";
        #[doc = "Window length in seconds (for example 18,000 for five hours, 604,800 for a week)."]
        readonly window_seconds: f64 => "windowSeconds", "Option::is_none";
        #[doc = "Seconds until the window resets, as reported when the snapshot was taken."]
        readonly reset_after_seconds: f64 => "resetAfterSeconds", "Option::is_none";
        #[doc = "When the window resets, as an ISO-8601 timestamp."]
        readonly resets_at: String => "resetsAt", "Option::is_none";
    }
}

record! {
    #[doc = "One plan limit: a short `primary` window and a longer `secondary` window."]
    exported named data CodexRateLimit {
        #[doc = "Whether a new request is currently allowed under this limit."]
        readonly allowed: bool => "allowed", "Option::is_none";
        #[doc = "Whether this limit has been reached."]
        readonly limit_reached: bool => "limitReached", "Option::is_none";
        #[doc = "The shorter window (five hours on current plans)."]
        readonly primary: CodexUsageWindow => "primary", "Option::is_none";
        #[doc = "The longer window (one week on current plans)."]
        readonly secondary: CodexUsageWindow => "secondary", "Option::is_none";
    }
}

record! {
    #[doc = "A separately metered limit, such as a model family with its own allowance."]
    exported named data CodexAdditionalRateLimit {
        readonly name: String => "name";
        readonly metered_name: String => "meteredName", "Option::is_none";
        readonly rate_limit: CodexRateLimit => "rateLimit", "Option::is_none";
    }
}

record! {
    #[doc = "Purchased-credit state, which can extend usage past the plan limit."]
    exported named data CodexCredits {
        readonly has_credits: bool => "hasCredits", "Option::is_none";
        readonly unlimited: bool => "unlimited", "Option::is_none";
        #[doc = "Remaining credit balance, kept as the decimal string the service reports."]
        readonly balance: String => "balance", "Option::is_none";
        readonly overage_limit_reached: bool => "overageLimitReached", "Option::is_none";
    }
}

record! {
    #[doc = "Whether one model can be used right now under the account's limits."]
    exported named data CodexModelAvailability {
        #[doc = "Current availability and when the model becomes available again, as an ISO-8601 timestamp."]
        readonly available: bool => "available", "Option::is_none";
        #[doc = "When the model becomes available again, as an ISO-8601 timestamp."]
        readonly available_at: String => "availableAt", "Option::is_none";
    }
}

literals! {
    internal inline CodexUsageSource {
        UsageEndpoint => "usage-endpoint",
        ResponseHeaders => "response-headers",
    }
}

record! {
    #[doc = "A snapshot of the account's remaining Codex usage."]
    #[doc = ""]
    #[doc = "Personal identifiers the service returns alongside (email, user and account"]
    #[doc = "ids) are deliberately not carried, so a snapshot is safe to log or display."]
    exported named data CodexUsage {
        #[doc = "`usage-endpoint` from {@link getCodexUsage}; `response-headers` from a model response."]
        readonly source: CodexUsageSource => "source";
        #[doc = "When the snapshot was taken, as an ISO-8601 timestamp."]
        readonly observed_at: String => "observedAt";
        readonly plan_type: String => "planType", "Option::is_none";
        #[doc = "The general Codex limit."]
        readonly rate_limit: CodexRateLimit => "rateLimit", "Option::is_none";
        #[doc = "The code-review limit, when the plan meters it separately."]
        readonly code_review_rate_limit: CodexRateLimit => "codeReviewRateLimit", "Option::is_none";
        readonly additional_rate_limits: ReadonlyArray<CodexAdditionalRateLimit> => "additionalRateLimits";
        readonly credits: CodexCredits => "credits", "Option::is_none";
        #[doc = "Per-model availability, keyed by model slug. Empty from response headers."]
        readonly models: Readonly<Record<String, CodexModelAvailability>> => "models";
        #[doc = "Which limit was reached, when one was."]
        readonly limit_reached_type: String => "limitReachedType", "Option::is_none";
        #[doc = "Whether a workspace spend control has been reached."]
        readonly spend_control_reached: bool => "spendControlReached", "Option::is_none";
        #[doc = "Response headers only: the limit currently governing requests (for example `premium`)."]
        readonly active_limit: String => "activeLimit", "Option::is_none";
    }
}

record! {
    #[doc = "Options for {@link getCodexUsage}."]
    exported named host GetCodexUsageOptions {
        #[doc = "Credentials, as given to the Codex adapter. Tokens are refreshed when due."]
        readonly auth_store: Either<CodexAuthStore, CodexCredentialStore> => "authStore";
        #[doc = "The Codex API base, as given to the adapter; defaults to `CODEX_BASE_URL`."]
        #[doc = "The usage endpoint is derived from it."]
        readonly base_url: String => "baseUrl", "Option::is_none";
        #[doc = "Client identifier; defaults to `CODEX_ORIGINATOR`."]
        readonly originator: String => "originator", "Option::is_none";
        #[doc = "Issuer and client id overrides for token refresh."]
        readonly oauth: CodexOAuthOptions => "oauth", "Option::is_none";
        readonly fetch: ValueQuery<symbols::ValueGlobalThisFetch> => "fetch", "Option::is_none";
        readonly signal: AbortSignal => "signal", "Option::is_none";
        #[doc = "Request deadline. Defaults to 30 seconds."]
        readonly timeout_ms: f64 => "timeoutMs", "Option::is_none";
        #[doc = "Maximum response bytes. Defaults to 256 KiB."]
        readonly max_bytes: f64 => "maxBytes", "Option::is_none";
    }
}

publish! {
    emit_0
    imports [
        type_only [[CodexAuthStore], [CodexCredentialStore]] from "./auth.ts";
        type_only [[CodexOAuthOptions]] from "./oauth-types.ts";
    ]
    items [
        CodexUsageWindow,
        CodexRateLimit,
        CodexAdditionalRateLimit,
        CodexCredits,
        CodexModelAvailability,
        CodexUsage,
        GetCodexUsageOptions,
    ]
}

pub mod symbols {
    symbols! {
        ValueGlobalThisFetch => "globalThis.fetch",
    }
}
