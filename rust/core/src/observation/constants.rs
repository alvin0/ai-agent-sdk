pub const COUNTER_KEYS: [&str; 6] = [
    "inputTokens",
    "outputTokens",
    "totalTokens",
    "cacheReadTokens",
    "cacheWriteTokens",
    "reasoningTokens",
];
pub const COVERAGE_BY_CODE: [&str; 5] = ["missing", "partial", "complete", "not-applicable", "estimated"];
pub const EXPORTER_BOUNDARIES: [&str; 3] = ["none", "local-durable", "remote-acknowledged"];
pub const MAX_EVENT_BYTES: usize = 64 * 1024;
