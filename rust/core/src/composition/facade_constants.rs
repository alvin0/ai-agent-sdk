//! Defaults and version markers used by composition policy and npm facades.

pub const CREDENTIAL_CAPABILITY_API_VERSION: u32 = 1;
pub const CREDENTIAL_SOURCE_INVALID: &str = "CREDENTIAL_SOURCE_INVALID";
pub const CREDENTIAL_STORE_INVALID: &str = "CREDENTIAL_STORE_INVALID";
pub const PROVIDER_PLUGIN_API_VERSION: u32 = 1;
pub const EMBEDDING_PROVIDER_PLUGIN_API_VERSION: u32 = 1;
pub const OBSERVATION_EXPORTER_API_VERSION: u32 = 1;
pub const MEMORY_STORE_API_VERSION: u32 = 1;
pub const TOOL_SOURCE_API_VERSION: u32 = 1;

pub const RUNTIME_OPERATION_KINDS: [&str; 5] = [
    "agent-run",
    "model-catalog",
    "manual-compaction",
    "team-operation",
    "embedding-call",
];

pub const QUEUE_DEFAULTS: [(&str, u32); 4] = [
    ("maxEvents", 10_000),
    ("maxBytes", 16 * 1024 * 1024),
    ("maxBatchEvents", 256),
    ("maxBatchBytes", 512 * 1024),
];
pub const STARTUP_TIMEOUT_MS: u32 = 30_000;
pub const CLOSE_TIMEOUT_MS: u32 = 30_000;
pub const DELIVERY_DRAIN_TIMEOUT_MS: u32 = 10_000;
pub const DEFAULT_EMBEDDING_CONCURRENCY: u32 = 4;
pub const JSON_LIMITS: [(&str, u32); 6] = [
    ("maxObjectFields", 64),
    ("maxArrayItems", 100),
    ("maxDepth", 8),
    ("maxNodes", 4_096),
    ("maxKeyBytes", 128),
    ("maxBytes", 64 * 1024),
];
pub const DIAGNOSTIC_LIMITS: [(&str, u32); 4] = [
    ("events", 256),
    ("bytes", 1024 * 1024),
    ("maxEvents", 4_096),
    ("maxBytes", 16 * 1024 * 1024),
];
pub const OBSERVATION_DEFAULTS: [(&str, u32); 3] = [
    ("flushTimeoutMs", 10_000),
    ("shutdownTimeoutMs", 30_000),
    ("stagingFailures", 64),
];
pub const CREDENTIAL_ERROR_CODES: [(&str, &str); 2] = [
    ("SOURCE_INVALID", CREDENTIAL_SOURCE_INVALID),
    ("STORE_INVALID", CREDENTIAL_STORE_INVALID),
];

pub const MODEL_CATALOG_DEFAULTS: [(&str, u32, bool); 4] = [
    ("freshTtlMs", 5 * 60_000, true),
    ("staleTtlMs", 0, true),
    ("failureRetryMs", 5_000, false),
    ("maxFailureRetryMs", 60_000, false),
];
pub const MODEL_CATALOG_ERROR_CODES: [(&str, &str); 3] = [
    ("routeUnavailable", "MODEL_CATALOG_ROUTE_UNAVAILABLE"),
    ("refreshUnavailable", "MODEL_CATALOG_UNAVAILABLE"),
    ("invalidOptions", "MODEL_CATALOG_OPTIONS_INVALID"),
];

pub const LOG_LEVEL_RANK: [(&str, u32); 6] = [
    ("trace", 0),
    ("debug", 1),
    ("info", 2),
    ("warn", 3),
    ("error", 4),
    ("fatal", 5),
];
pub const RUNTIME_LOG_LIMITS: [(&str, u32); 3] =
    [("scopeBytes", 64), ("messageCharacters", 2_048), ("identityBytes", 128)];
pub const MEMORY_LIMITS: [(&str, u32); 3] = [
    ("identityBytes", 256),
    ("scopeValueBytes", 8_192),
    ("revisionBytes", 1_024),
];
pub const MEMORY_ERROR_CODES: [(&str, &str); 3] = [
    ("BINDING_REQUIRED", "MEMORY_BINDING_REQUIRED"),
    ("BINDING_MISMATCH", "MEMORY_BINDING_MISMATCH"),
    ("INVALID_SCOPE", "MEMORY_INVALID_SCOPE"),
];
pub const MEMORY_OPERATION_ERROR_CODES: [(&str, &str); 10] = [
    ("KIND_MISMATCH", "MEMORY_STORE_KIND_MISMATCH"),
    ("API_UNSUPPORTED", "MEMORY_STORE_API_UNSUPPORTED"),
    ("STORE_INVALID", "MEMORY_STORE_INVALID"),
    ("BINDING_INVALID", "MEMORY_BINDING_INVALID"),
    ("LOAD_FAILED", "MEMORY_LOAD_FAILED"),
    ("COMMIT_FAILED", "MEMORY_COMMIT_FAILED"),
    ("LOAD_TIMEOUT", "MEMORY_LOAD_TIMEOUT"),
    ("COMMIT_TIMEOUT", "MEMORY_COMMIT_TIMEOUT"),
    ("COMMIT_OUTCOME_UNKNOWN", "MEMORY_COMMIT_OUTCOME_UNKNOWN"),
    ("ABORTED", "RUNTIME_OPERATION_ABORTED"),
];
pub const TOOL_SOURCE_LIMITS: [(&str, u32); 5] = [
    ("sources", 128),
    ("identityBytes", 256),
    ("revisionBytes", 256),
    ("catalogTools", 1_024),
    ("catalogBytes", 16 * 1024 * 1024),
];
pub const TOOL_SOURCE_ERROR_CODES: [(&str, &str); 7] = [
    ("KIND_MISMATCH", "TOOL_SOURCE_KIND_MISMATCH"),
    ("API_UNSUPPORTED", "TOOL_SOURCE_API_UNSUPPORTED"),
    ("ID_CONFLICT", "TOOL_SOURCE_ID_CONFLICT"),
    ("NAME_CONFLICT", "TOOL_NAME_CONFLICT"),
    ("SNAPSHOT_INVALID", "TOOL_SOURCE_SNAPSHOT_INVALID"),
    ("SNAPSHOT_FAILED", "TOOL_SOURCE_SNAPSHOT_FAILED"),
    ("ABORTED", "TOOL_SOURCE_SNAPSHOT_ABORTED"),
];
pub const RUNTIME_TEAM_LIMITS: [(&str, u32); 4] = [
    ("members", 8),
    ("idBytes", 1_024),
    ("metadataBytes", 8 * 1_024),
    ("closeTimeoutMs", 30_000),
];
pub const RUNTIME_TEAM_ERROR_CODES: [(&str, &str); 4] = [
    ("invalid", "TEAM_OPTIONS_INVALID"),
    ("memberConflict", "TEAM_MEMBER_CONFLICT"),
    ("ownership", "TEAM_AGENT_OWNERSHIP_INVALID"),
    ("closed", "TEAM_CLOSED"),
];
