//! Defaults for a prepared embedding request.

/// Reject inputs that exceed the provider's input limit.
pub const DEFAULT_TRUNCATION: &str = "reject";

/// Fallback physical batch bounds, with their public and capability keys.
pub const BATCH_LIMITS: &[(&str, &str, u32)] = &[
    ("maxItems", "maxBatchItems", 96),
    ("maxTokens", "maxBatchTokens", 100_000),
    ("maxBytes", "maxBatchBytes", 1024 * 1024),
];

/// Names of numeric embedding usage counters, in capture order.
pub const COUNTER_KEYS: &[&str] = &["inputTokens", "totalTokens"];

/// Capabilities carried even by unlisted embedding models.
pub const CAPABILITY_KEYS: &[&str] = &[
    "inputTypes",
    "representation",
    "dimensions",
    "defaultDimensions",
    "maxInputTokens",
    "maxBatchItems",
    "maxBatchTokens",
    "maxBatchBytes",
    "purposeHandling",
    "normalization",
    "compatibilityIdentity",
];

/// Purposes accepted by the embedding request contract.
pub const PURPOSES: &[&str] = &["retrieval-query", "retrieval-document"];
