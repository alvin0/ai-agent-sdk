//! Public skill definition limits and identities; the npm facade states them from this file.

/// Kebab-case skill identity, as a JavaScript regular expression source.
pub const SKILL_ID_PATTERN: &str = "^[a-z0-9]+(?:-[a-z0-9]+)*$";
pub const MAX_SKILL_INSTRUCTIONS_CHARS: u64 = 40_000;
pub const MAX_SKILL_RESOURCE_CHARS: u64 = 40_000;
pub const MAX_SKILL_ID_CHARS: u64 = 128;
pub const MAX_SKILL_NAME_CHARS: u64 = 256;
pub const MAX_SKILL_DESCRIPTION_CHARS: u64 = 2_048;
pub const MAX_SKILL_WHEN_TO_USE_CHARS: u64 = 2_048;
pub const MAX_SKILL_RESOURCE_PATH_CHARS: u64 = 512;
pub const MAX_SKILL_CANDIDATES: u64 = 1_024;
pub const MAX_SKILL_DIAGNOSTIC_ID_CHARS: u64 = 128;
/// Diagnostic code of a rejected provider candidate.
pub const SKILL_CANDIDATE_DIAGNOSTIC_CODE: &str = "SKILL_CANDIDATE_REJECTED";
