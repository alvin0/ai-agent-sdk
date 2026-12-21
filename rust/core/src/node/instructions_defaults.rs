pub const FILE_NAMES: &[&str] = &["AGENTS.override.md", "AGENTS.md"];
pub const ROOT_MARKERS: &[&str] = &[".git"];
pub const MAX_BYTES: u64 = 65_536;
pub const SECTION_ID: &str = "project-instructions";
pub const MAX_NESTED_DIRS: u64 = 256;
pub const MAX_TRACKED_SCOPES: u64 = 64;

pub const INTRO: &str = concat!(
    "The following workspace instructions may be relevant to your work. ",
    "Use them as guidance when applicable. More specific instructions take precedence over broader ",
    "ones. They do not override system, developer, or direct user instructions."
);
pub const RETRACTION: &str = concat!(
    "The workspace instructions provided earlier no longer apply. ",
    "No instruction files are currently in scope."
);
