use super::super::{
    Binding::{Type, Value},
    Module, link,
};

pub(super) fn provider_codex_index(module: &mut Module) {
    module.module_docs(&["Universal Codex provider, OAuth flows, and injected auth contracts."]);
    link(
        module,
        true,
        &[
            Value("CodexImageError"),
            Value("codexImageUrl"),
            Value("generateCodexImage"),
        ],
        "./image.ts",
    );
    link(module, true, &[Value("codexImageTool")], "./image-tool.ts");
    link(
        module,
        true,
        &[
            Type("CodexImageOptions"),
            Type("CodexImageResult"),
            Type("GenerateCodexImageOptions"),
        ],
        "./image-types.ts",
    );
    link(
        module,
        true,
        &[
            Value("CODEX_BASE_URL"),
            Value("CODEX_CLIENT_VERSION"),
            Value("CODEX_ORIGINATOR"),
            Value("codexAdapter"),
            Value("codexPlugin"),
            Type("CodexAdapterOptions"),
            Type("CodexPluginOptions"),
            Type("CodexProviderOptions"),
            Type("CodexRevisionedAdapterOptions"),
        ],
        "./adapter.ts",
    );
    link(
        module,
        true,
        &[
            Value("ACCESS_TOKEN_REFRESH_WINDOW_MS"),
            Value("LAST_REFRESH_MAX_AGE_MS"),
            Value("isFedrampAccount"),
            Value("memoryCodexAuthStore"),
            Value("memoryCodexCredentialStore"),
            Value("readJwtClaims"),
            Value("requireTokens"),
            Value("resolveAccountId"),
            Value("shouldRefresh"),
            Type("CodexAuthFile"),
            Type("CodexAuthStore"),
            Type("CodexCredentialStore"),
            Type("CodexJwtClaims"),
            Type("CodexTokens"),
        ],
        "./auth.ts",
    );
    link(
        module,
        true,
        &[
            Value("CODEX_CLIENT_ID"),
            Value("CodexRefreshError"),
            Value("DEFAULT_CODEX_ISSUER"),
            Value("refreshCodexTokens"),
            Value("getCodexTokens"),
            Type("GetCodexTokensOptions"),
            Value("requestDeviceCode"),
            Value("runDeviceCodeLogin"),
            Value("CODEX_BROWSER_CALLBACK_PATH"),
            Value("CODEX_BROWSER_CALLBACK_PORT"),
            Value("createBrowserAuthorization"),
            Value("completeBrowserLogin"),
            Type("CodexBrowserAuthorization"),
            Type("CodexBrowserAuthorizationOptions"),
            Type("CodexBrowserCallback"),
            Type("CodexDeviceCode"),
            Type("CodexLoginProgress"),
            Type("CodexLoginResult"),
            Type("CodexOAuthOptions"),
            Type("RefreshFailureKind"),
        ],
        "./oauth.ts",
    );
    link(
        module,
        true,
        &[Value("CodexUsageError"), Value("codexUsageUrl"), Value("getCodexUsage")],
        "./usage.ts",
    );
    link(
        module,
        true,
        &[Value("parseCodexUsageBody"), Value("parseCodexUsageHeaders")],
        "./usage-parse.ts",
    );
    link(
        module,
        true,
        &[
            Type("CodexAdditionalRateLimit"),
            Type("CodexCredits"),
            Type("CodexModelAvailability"),
            Type("CodexRateLimit"),
            Type("CodexUsage"),
            Type("CodexUsageWindow"),
            Type("GetCodexUsageOptions"),
        ],
        "./usage-types.ts",
    );
    link(
        module,
        true,
        &[Value("openAiResponsesProtocol"), Type("ResponsesDialect")],
        "@alvin0/ai-agent-sdk-protocol-responses",
    );
}

pub(super) fn provider_copilot_exchange(module: &mut Module) {
    module.module_docs(&[
        "`Copilot_Token_Exchange`: turn the long-lived `GitHub_User_Token` into the",
        "short-lived `Copilot_Api_Token` the Copilot surface accepts.",
        "",
        "```text",
        "GET https://api.github.com/copilot_internal/v2/token",
        "Authorization: Bearer ghu_…",
        "Accept: application/json",
        "Editor-Version / Editor-Plugin-Version",
        "→ 200 { token, expires_at, refresh_in?, endpoints?: { api?: string }, … }",
        "```",
        "",
        "## The classification order is the contract",
        "",
        "Nine rows, in this order, each for a concrete reason:",
        "",
        "```text",
        "1. host is 'ghe.com' or ends with a '.ghe.com' label ⇒ TENANT_UNSUPPORTED   (before any I/O)",
        "2. origin is not the pinned githubApiBaseUrl origin   ⇒ ENDPOINT_ORIGIN_INVALID (before any I/O)",
        "3. the response is a redirect, in any of its shapes   ⇒ REDIRECT_REJECTED",
        "4. HTTP 404                                          ⇒ TENANT_UNSUPPORTED",
        "5. HTTP 401                                          ⇒ CREDENTIAL_REJECTED   (permanent)",
        "6. HTTP 403                                          ⇒ CREDENTIAL_REJECTED   (permanent)",
        "7. HTTP 429, HTTP 5xx, a network error, or a timeout ⇒ TOKEN_EXCHANGE_FAILED (transient)",
        "8. any remaining 4xx                                 ⇒ TOKEN_EXCHANGE_FAILED (permanent)",
        "9. body is not JSON, or expires_at is unreadable     ⇒ TOKEN_MALFORMED",
        "```",
        "",
        "Rows 1 and 2 run BEFORE a request is dispatched. A data-residency tenant has no",
        "token-exchange surface at all, so asking it is pointless; and an origin check",
        "performed after the fact would already have handed the bearer token to whatever",
        "origin the URL named (Requirements 3.6, 3.7).",
        "",
        "Row 1 detects the tenant by DOMAIN LABEL SUFFIX, never by substring: with",
        "`includes('ghe.com')`, `ghe.com.evil.tld` and `notghe.com` would both be",
        "misread as data-residency tenants, one of which is an attacker-chosen host.",
        "",
        "Row 6 does the most work of the nine. The endpoint answers 403 both for a",
        "personal access token and for a token minted by an OAuth App that is not on",
        "GitHub's allowlist, and the response does not distinguish the two — so the",
        "message names BOTH possibilities alongside the single instruction that helps in",
        "either case (Requirements 3.5, 13.2).",
        "",
        "## What is read from the body, and what is refused",
        "",
        "`expires_at` is MANDATORY and has to be a positive finite number: without it",
        "there is no second source for the lifetime, and an invented TTL is exactly the",
        "inference this SDK does not make. `refresh_in` is advisory and a bad value is",
        "dropped rather than fatal — it can only shorten the refresh moment, so losing",
        "it costs nothing. `endpoints.api` is read and exposed for diagnostics but is",
        "NEVER used as the base URL: a server-designated base URL is a redirect under",
        "another name, and this SDK does not follow provider-controlled redirects",
        "(DD-6, Requirements 3.8, 7.8).",
        "",
        "@module ai-agent-sdk/providers/copilot/exchange",
    ]);
    link(
        module,
        true,
        &[Value("exchangeCopilotToken")],
        "./exchange-operation.ts",
    );
    link(module, true, &[Value("createCopilotTokenCache")], "./token-cache.ts");
    link(
        module,
        true,
        &[
            Value("DEFAULT_GITHUB_API_BASE_URL"),
            Value("COPILOT_TOKEN_EXCHANGE_PATH"),
            Value("COPILOT_PROVIDER_ID"),
        ],
        "./exchange-types.ts",
    );
    link(
        module,
        true,
        &[
            Type("CopilotExchangeOptions"),
            Type("CopilotApiToken"),
            Type("CopilotTokenCacheEntry"),
            Type("CopilotTokenCache"),
            Type("CopilotTokenCacheOptions"),
        ],
        "./exchange-types.ts",
    );
}

pub(super) fn provider_copilot_index(module: &mut Module) {
    module.module_docs(&[
        "Public surface of the Copilot provider.",
        "",
        "The three `Client_Identity_Constants` are exported here on purpose: a caller",
        "has to be able to read the client identity this SDK presents and override it.",
        "",
        "@module ai-agent-sdk/providers/copilot",
    ]);
    link(
        module,
        true,
        &[
            Value("COPILOT_BASE_URL"),
            Value("COPILOT_DISPLAY_NAME"),
            Value("COPILOT_EDITOR_PLUGIN_VERSION"),
            Value("COPILOT_EDITOR_VERSION"),
            Value("COPILOT_ROUTE_ID"),
            Value("copilotAdapter"),
            Value("copilotPlugin"),
            Type("CopilotEditorHeaders"),
            Type("CopilotLegacyProviderOptions"),
            Type("CopilotPluginOptions"),
            Type("CopilotProviderOptions"),
        ],
        "./adapter.ts",
    );
    link(
        module,
        true,
        &[Value("getCopilotToken"), Type("GetCopilotTokenOptions")],
        "./token.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_LOGIN_COMMAND"),
            Value("COPILOT_TOKEN_EXCHANGE_MARGIN_MS"),
            Value("memoryCopilotAuthStore"),
            Value("memoryCopilotCredentialStore"),
            Value("requireGitHubToken"),
            Value("shouldExchange"),
            Type("CopilotAccountIdentity"),
            Type("CopilotAuthFile"),
            Type("CopilotAuthStore"),
            Type("CopilotCredentialSnapshot"),
            Type("CopilotCredentialStore"),
            Type("CopilotGitHubToken"),
            Type("CopilotTokenExpiry"),
        ],
        "./auth.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_CATALOG_PATH"),
            Value("COPILOT_DEFAULT_CATALOG_TIMEOUT_MS"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_BYTES"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_CHUNKS"),
            Value("COPILOT_DEFAULT_MAX_CATALOG_MODELS"),
            Value("copilotCatalogCacheOptions"),
            Value("discoverCopilotModels"),
            Value("partitionCopilotCatalog"),
            Value("resolveCopilotCatalogLimits"),
            Type("CopilotCatalogLimits"),
            Type("CopilotCatalogOptions"),
            Type("CopilotCatalogSnapshot"),
            Type("CopilotEmbeddingModel"),
            Type("CopilotEndpoint"),
            Type("CopilotGenerationModel"),
            Type("CopilotOmitReason"),
            Type("CopilotOmittedModel"),
        ],
        "./catalog.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_DEFAULT_DIALECT"),
            Value("COPILOT_DUAL_PROTOCOL_ID"),
            Value("copilotDualProtocol"),
            Value("toChatCompletionsDialect"),
            Value("toResponsesDialect"),
            Type("ChatCompletionsProtocolLike"),
            Type("CopilotDialect"),
            Type("CopilotDualProtocolOptions"),
            Type("CopilotSubProtocol"),
            Type("ResponsesProtocolLike"),
        ],
        "./dual-protocol.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_ERROR_CODES"),
            Value("CopilotDeviceLoginError"),
            Value("CopilotTokenExchangeError"),
            Value("credentialFailure"),
            Type("CopilotCredentialFailure"),
            Type("CopilotDeviceLoginReason"),
            Type("CopilotErrorCode"),
            Type("CopilotTokenExchangeFailureKind"),
        ],
        "./common/errors.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_PROVIDER_ID"),
            Value("COPILOT_TOKEN_EXCHANGE_PATH"),
            Value("createCopilotTokenCache"),
            Value("DEFAULT_GITHUB_API_BASE_URL"),
            Value("exchangeCopilotToken"),
            Type("CopilotApiToken"),
            Type("CopilotExchangeOptions"),
            Type("CopilotTokenCache"),
            Type("CopilotTokenCacheEntry"),
            Type("CopilotTokenCacheOptions"),
        ],
        "./exchange.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_DEFAULT_POLL_INTERVAL_SECONDS"),
            Value("COPILOT_DEVICE_CODE_MAX_WAIT_MS"),
            Value("COPILOT_DEVICE_LOGIN_WARNING"),
            Value("COPILOT_OAUTH_CLIENT_ID"),
            Value("COPILOT_OAUTH_SCOPE"),
            Value("COPILOT_SLOW_DOWN_INCREMENT_SECONDS"),
            Value("DEFAULT_COPILOT_OAUTH_ISSUER"),
            Value("DEFAULT_COPILOT_TIMER"),
            Value("requestCopilotDeviceCode"),
            Value("runCopilotDeviceLogin"),
            Type("CopilotDeviceCode"),
            Type("CopilotLoginProgress"),
            Type("CopilotLoginResult"),
            Type("CopilotOAuthOptions"),
            Type("CopilotTimer"),
        ],
        "./oauth.ts",
    );
    link(
        module,
        true,
        &[
            Value("COPILOT_RESPONSES_MODEL_PREFIXES"),
            Value("createCopilotEndpointRouter"),
            Type("CopilotEndpointDecision"),
            Type("CopilotEndpointRouter"),
            Type("CopilotEndpointRouterOptions"),
        ],
        "./router.ts",
    );
}
