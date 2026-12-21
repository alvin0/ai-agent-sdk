//! Bounds on per-run additional instructions.

/// Largest UTF-8 size of a run's additional instructions.
pub const RUN_ADDITIONAL_INSTRUCTIONS_MAX_BYTES: u32 = 65_536;
/// Code of the failure raised for missing, empty or oversized instructions.
pub const RUN_ADDITIONAL_INSTRUCTIONS_INVALID: &str = "RUN_ADDITIONAL_INSTRUCTIONS_INVALID";
