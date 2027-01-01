//! JSON syntax errors and portable wire formatting.
pub(crate) mod canonical;
mod format;
#[cfg(any(
    feature = "wire-anthropic-messages",
    feature = "wire-gemini-interactions",
    feature = "companion-a2a"
))]
pub(crate) use format::write_with;
pub(crate) mod graph;
pub(crate) mod syntax;

#[cfg(feature = "wire-openai-chat-completions")]
pub(crate) use format::{array_index, write_string};
pub(crate) use format::{js_number, write_value};
