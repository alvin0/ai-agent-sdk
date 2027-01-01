//! Skill provider API version, limits and error codes; the npm facade is generated from these.

/// Wire version of a versioned provider definition.
pub const SKILL_PROVIDER_API_VERSION: u32 = 1;

pub const SKILL_PROVIDER_LIMITS: [(&str, u32); 9] = [
    ("providers", 128),
    ("identityBytes", 256),
    ("revisionBytes", 1_024),
    ("locatorBytes", 64 * 1_024),
    ("locatorFields", 128),
    ("locatorArrayItems", 1_024),
    ("locatorDepth", 16),
    ("locatorNodes", 8_192),
    ("locatorKeyBytes", 256),
];

/// Stable public error codes for skill catalogs and references.
pub const SKILL_ERROR_CODES: [(&str, &str); 4] = [
    ("CATALOG_INVALID", "SKILL_CATALOG_INVALID"),
    ("ID_CONFLICT", "SKILL_ID_CONFLICT"),
    ("REFERENCE_INVALID", "SKILL_REFERENCE_INVALID"),
    ("REFERENCE_UNAVAILABLE", "SKILL_REFERENCE_UNAVAILABLE"),
];

pub const SKILL_PROVIDER_ERROR_CODES: [(&str, &str); 5] = [
    ("KIND_MISMATCH", "SKILL_PROVIDER_KIND_MISMATCH"),
    ("API_UNSUPPORTED", "SKILL_PROVIDER_API_UNSUPPORTED"),
    ("DEFINITION_INVALID", "SKILL_PROVIDER_INVALID"),
    ("ID_CONFLICT", "SKILL_PROVIDER_ID_CONFLICT"),
    ("ABORTED", "RUNTIME_OPERATION_ABORTED"),
];
