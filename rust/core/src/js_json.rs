//! JSON syntax errors and portable wire formatting.
pub(crate) mod canonical;
mod format;
#[cfg(feature = "wire-anthropic-messages")]
pub(crate) use format::write_with;
pub(crate) mod graph;
pub(crate) mod syntax;

#[cfg(feature = "wire-openai-chat-completions")]
pub(crate) use format::{array_index, write_string};
pub(crate) use format::{js_number, write_value};
