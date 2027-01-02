/// Candidate names in descending priority.
pub const FILE_NAMES: &[&str] = &["AGENTS.override.md", "AGENTS.md"];
/// Markers of a project boundary.
pub const ROOT_MARKERS: &[&str] = &[".git"];
/// Default total UTF-8 budget.
pub const MAX_BYTES: u64 = 65_536;
/// Default project section id.
pub const SECTION_ID: &str = "project-instructions";
/// Default number of nested directories per conversation.
pub const MAX_NESTED_DIRS: u64 = 256;
/// Default number of recently accessed conversations.
pub const MAX_TRACKED_SCOPES: u64 = 64;

/// Default text before the first instruction.
pub const INTRO: &str = concat!(
    "The following workspace instructions may be relevant to your work. ",
    "Use them as guidance when applicable. More specific instructions take precedence over broader ",
    "ones. They do not override system, developer, or direct user instructions."
);
/// Default notice when the last file disappears.
pub const RETRACTION: &str = concat!(
    "The workspace instructions provided earlier no longer apply. ",
    "No instruction files are currently in scope."
);
