//! Decisions for projecting tool errors to the model and across program boundaries.

pub const RESPOND: &str = "respond-to-model";
pub const FATAL: &str = "fatal";
pub const PRIVATE_PROGRAM_FAILURE: &str = "The program call failed";
pub const DEFAULT_CONTENT_PREFIX: &str = "Error: ";
pub const CODE_PREFIX: &str = "[";
pub const CODE_SEPARATOR: &str = "] ";

pub fn disposition(fatal: bool) -> &'static str {
    if fatal { FATAL } else { RESPOND }
}

pub fn hide_exception(public_only: bool, explicitly_respond: bool) -> bool {
    public_only && !explicitly_respond
}

pub fn usable_rendering(text: &str) -> bool {
    !text.trim_matches(super::arguments::is_whitespace).is_empty()
}

pub fn default_rendering(code: &str, message: &str) -> String {
    format!("{CODE_PREFIX}{code}{CODE_SEPARATOR}{message}")
}
