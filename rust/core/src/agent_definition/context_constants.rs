//! Context section identity rules and limits; the npm facade is generated from these.

/// Lowercase ASCII words joined by single hyphens.
pub const CONTEXT_SECTION_ID_PATTERN: &str = "^[a-z0-9]+(?:-[a-z0-9]+)*$";
pub const CONTEXT_SECTION_INVALID: &str = "CONTEXT_SECTION_INVALID";
pub const MAX_CONTEXT_SECTION_TEXT_BYTES: f64 = 262_144.0;
pub const CONTEXT_SECTION_PRODUCER_PREFIX: &str = "context-section:";
