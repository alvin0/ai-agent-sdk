//! Context section identity rules and limits; the npm facade is generated from these.

/// Lowercase ASCII words joined by single hyphens.
pub const CONTEXT_SECTION_ID_PATTERN: &str = "^[a-z0-9]+(?:-[a-z0-9]+)*$";
/// Error code for a section with invalid metadata.
pub const CONTEXT_SECTION_INVALID: &str = "CONTEXT_SECTION_INVALID";
/// Largest UTF-8 body accepted from a resolver.
pub const MAX_CONTEXT_SECTION_TEXT_BYTES: u32 = 262_144;
pub const CONTEXT_SECTION_PRODUCER_PREFIX: &str = "context-section:";
