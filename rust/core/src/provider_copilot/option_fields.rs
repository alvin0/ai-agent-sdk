//! Ordered reads for the exchange and adapter option records.
pub(super) const CACHE_LIMITS: &[(&str, &str)] = &[
    ("catalogTtlMs", "catalogTtlMs"),
    ("catalogStaleTtlMs", "catalogStaleTtlMs"),
    ("catalogFailureBackoffMs", "catalogFailureBackoffMs"),
];

pub(super) const ADAPTER_OPTIONS: &[(&str, &str)] = &[
    ("maxCatalogModels", "maxCatalogModels"),
    ("maxCatalogBytes", "maxCatalogBytes"),
    ("defaultMaxTokens", "defaultMaxTokens"),
    ("defaultContextWindow", "defaultContextWindow"),
    ("streamIdleTimeoutMs", "streamIdleTimeoutMs"),
    ("requestTimeoutMs", "requestTimeoutMs"),
    ("maxRequestBytes", "maxRequestBytes"),
    ("maxResponseBytes", "maxResponseBytes"),
    ("maxResponseChunks", "maxResponseChunks"),
    ("maxSseEvents", "maxSseEvents"),
    ("maxSseEventChars", "maxSseEventChars"),
    ("maxErrorBodyBytes", "maxErrorBodyBytes"),
    ("requestLoggerTimeoutMs", "requestLoggerTimeoutMs"),
    ("retryPolicy", "retryPolicy"),
    ("requestLogger", "requestLogger"),
    ("responseLogger", "responseLogger"),
];

pub(super) const EXCHANGE_OPTIONS: &[(&str, &str)] = &[
    ("githubApiBaseUrl", "githubApiBaseUrl"),
    ("exchangeMarginMs", "marginMs"),
    ("requestTimeoutMs", "requestTimeoutMs"),
    ("maxResponseBytes", "maxResponseBytes"),
    ("maxResponseChunks", "maxResponseChunks"),
    ("allowInsecureHttp", "allowInsecureIssuer"),
    ("fetch", "fetch"),
];
