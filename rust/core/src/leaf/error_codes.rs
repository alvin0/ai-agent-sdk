/// Stable code for a request that exceeds the model context window.
pub const CONTEXT_WINDOW_EXCEEDED: &str = "CONTEXT_WINDOW_EXCEEDED";
pub const QUOTA_EXCEEDED: &str = "QUOTA";
pub const EMPTY_RESPONSE: &str = "EMPTY_RESPONSE";
pub const MISSING_CREDENTIAL: &str = "MISSING_CREDENTIAL";
pub const INVALID_CREDENTIAL: &str = "INVALID_CREDENTIAL";
pub const PLUGIN_INSTALL_FAILED: &str = "PLUGIN_INSTALL_FAILED";
pub const PLUGIN_CLEANUP_FAILED: &str = "PLUGIN_CLEANUP_FAILED";
pub const OBSERVABILITY_AUDIT_UNAVAILABLE: &str = "OBSERVABILITY_AUDIT_UNAVAILABLE";

pub const MODEL: &[(&str, &str, &str)] = &[
    ("AUTH", "AUTH", "Credentials were rejected (401/403)."),
    ("RATE_LIMIT", "RATE_LIMIT", "Transient request-rate limiting (429)."),
    ("SERVER", "SERVER", "Provider-side fault (5xx)."),
    ("TIMEOUT", "TIMEOUT", "The provider exceeded the idle bound."),
    (
        "TRANSPORT",
        "TRANSPORT",
        "The request did not complete at the network layer.",
    ),
    ("ABORTED", "ABORTED", "The caller's signal aborted the request."),
    (
        "TEARDOWN_TIMEOUT",
        "MODEL_TEARDOWN_TIMEOUT",
        "An adapter did not cooperate with cancellation.",
    ),
    (
        "INVALID_REQUEST",
        "INVALID_REQUEST",
        "The request was rejected as malformed.",
    ),
    (
        "MALFORMED_RESPONSE",
        "MALFORMED_RESPONSE",
        "A well-formed response could not be parsed.",
    ),
    (
        "STREAM_CLOSED",
        "STREAM_CLOSED",
        "The response ended before its terminal sentinel.",
    ),
    (
        "UNSUPPORTED_CONTENT",
        "UNSUPPORTED_CONTENT",
        "The model cannot accept the requested content.",
    ),
    (
        "UNSUPPORTED_OPTION",
        "UNSUPPORTED_OPTION",
        "The adapter does not implement the requested option.",
    ),
    ("UNKNOWN", "UNKNOWN", "The failure could not be classified."),
];
pub const REGISTRY: &[(&str, &str, &str)] = &[
    ("NO_ADAPTER", "NO_ADAPTER", "No adapter owns the route."),
    (
        "DUPLICATE_ADAPTER",
        "DUPLICATE_ADAPTER",
        "The route already has an adapter.",
    ),
    (
        "INVALID_ADAPTER",
        "INVALID_ADAPTER",
        "The adapter definition is invalid.",
    ),
    ("INVALID_CATALOG", "INVALID_CATALOG", "The model catalog is invalid."),
    (
        "INVALID_MODEL_INFO",
        "INVALID_MODEL_INFO",
        "The model metadata is invalid.",
    ),
    (
        "UNSUPPORTED_NATIVE_TOOL",
        "UNSUPPORTED_NATIVE_TOOL",
        "The model does not support the native tool.",
    ),
    (
        "OUTPUT_TOKEN_LIMIT_EXCEEDED",
        "OUTPUT_TOKEN_LIMIT_EXCEEDED",
        "The request exceeds the model output limit.",
    ),
    (
        "INVALID_PREPARED_CALL",
        "INVALID_PREPARED_CALL",
        "The adapter did not prepare a valid call.",
    ),
    (
        "REGISTRATION_DISPOSED",
        "REGISTRATION_DISPOSED",
        "The adapter registration has been disposed.",
    ),
];
pub const OBSERVATION: &[(&str, &str)] = &[
    ("AUDIT_UNAVAILABLE", OBSERVABILITY_AUDIT_UNAVAILABLE),
    ("CAPTURE_REJECTED", "OBSERVABILITY_CAPTURE_REJECTED"),
    ("PROCESSOR_FAILED", "OBSERVABILITY_PROCESSOR_FAILED"),
    ("EXPORT_FAILED", "OBSERVABILITY_EXPORT_FAILED"),
    ("FLUSH_TIMEOUT", "OBSERVABILITY_FLUSH_TIMEOUT"),
    ("JOURNAL_CORRUPT", "OBSERVABILITY_JOURNAL_CORRUPT"),
    ("JOURNAL_IO", "OBSERVABILITY_JOURNAL_IO"),
    ("BROWSER_QUOTA", "OBSERVABILITY_BROWSER_QUOTA"),
    ("OTEL_PROVIDER_UNCONFIGURED", "OTEL_PROVIDER_UNCONFIGURED"),
    ("OPERATION_TERMINAL_MISSING", "OPERATION_TERMINAL_MISSING"),
    ("LEDGER_LIMIT_EXCEEDED", "LEDGER_LIMIT_EXCEEDED"),
    ("USAGE_MISSING", "USAGE_MISSING"),
    ("USAGE_REQUIRED", "USAGE_REQUIRED"),
    ("USAGE_INVALID", "USAGE_INVALID"),
    ("USAGE_COUNTER_OVERFLOW", "USAGE_COUNTER_OVERFLOW"),
];
pub const PLUGIN: &[(&str, &str)] = &[
    ("INSTALL_FAILED", PLUGIN_INSTALL_FAILED),
    ("CLEANUP_FAILED", PLUGIN_CLEANUP_FAILED),
];

pub const REDACTED_IDENTITY_KEY: &str = "[redacted]";
