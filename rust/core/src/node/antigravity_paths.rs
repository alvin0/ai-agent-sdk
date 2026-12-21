//! Where the Node Antigravity credential store looks for its auth file.

/// Environment variable that overrides the Antigravity auth file path.
pub const ANTIGRAVITY_AUTH_PATH_ENV: &str = "AI_AGENT_SDK_ANTIGRAVITY_AUTH";
/// Antigravity auth file path, relative to the working directory, when nothing overrides it.
pub const DEFAULT_ANTIGRAVITY_AUTH_PATH: &str = ".providers/.antigravity/auth.json";
