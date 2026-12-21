//! Program tool limits and refusal codes, stated once for the Rust program runtime and the npm facades.

/// Hard ceiling on the `maxCalls` a program grant may request.
pub const MAX_PROGRAM_CALLS: u32 = 1_000;

/// `DEFAULT_PROGRAM_RESULT_LIMITS`: retention bounds of the turn-scoped program result store.
pub const DEFAULT_PROGRAM_RESULT_LIMITS: &[(&str, u32)] = &[
    ("ttlMs", 600_000),
    ("maxEntries", 64),
    ("maxEntryBytes", 1_048_576),
    ("maxTotalBytes", 16_777_216),
];

pub const NOT_ALLOWED: &str = "PROGRAM_TOOL_NOT_ALLOWED";
pub const CALL_CAP: &str = "PROGRAM_CALL_CAP";
pub const BUDGET_EXHAUSTED: &str = "PROGRAM_BUDGET_EXHAUSTED";
pub const STALE_CATALOG: &str = "PROGRAM_STALE_CATALOG";
pub const OUTPUT_SCHEMA_MISMATCH: &str = "PROGRAM_OUTPUT_SCHEMA_MISMATCH";
pub const STRUCTURED_OUTPUT_UNAVAILABLE: &str = "STRUCTURED_OUTPUT_UNAVAILABLE";
pub const CALL_IN_FLIGHT: &str = "PROGRAM_CALL_IN_FLIGHT";
pub const RESULT_UNAVAILABLE: &str = "PROGRAM_RESULT_UNAVAILABLE";
pub const CLOSED: &str = "PROGRAM_CLOSED";
pub const INVALID_ARGUMENTS: &str = "PROGRAM_INVALID_ARGUMENTS";
pub const CONFIGURATION: &str = "PROGRAM_CONFIGURATION";

/// `NESTED_TOOL_ERROR_CODES`: key, code and the note a host reads for each program refusal.
pub const NESTED_TOOL_ERROR_CODES: &[(&str, &str, &str)] = &[
    ("NOT_ALLOWED", NOT_ALLOWED, "The tool is not in this program's grant."),
    ("CALL_CAP", CALL_CAP, ""),
    ("BUDGET_EXHAUSTED", BUDGET_EXHAUSTED, ""),
    (
        "STALE_CATALOG",
        STALE_CATALOG,
        "A granted tool changed after the program started; the port stays closed.",
    ),
    ("OUTPUT_SCHEMA_MISMATCH", OUTPUT_SCHEMA_MISMATCH, ""),
    (
        "STRUCTURED_OUTPUT_UNAVAILABLE",
        STRUCTURED_OUTPUT_UNAVAILABLE,
        "Policy removed the structured value; rendered text is never parsed instead.",
    ),
    ("CALL_IN_FLIGHT", CALL_IN_FLIGHT, ""),
    (
        "RESULT_UNAVAILABLE",
        RESULT_UNAVAILABLE,
        "The handle is unknown to this program, expired, stale, or its store closed.",
    ),
    ("CLOSED", CLOSED, ""),
    (
        "INVALID_ARGUMENTS",
        INVALID_ARGUMENTS,
        "Child arguments are not lossless JSON or exceed the size bound.",
    ),
    ("CONFIGURATION", CONFIGURATION, ""),
];
