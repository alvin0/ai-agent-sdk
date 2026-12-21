//! JSON syntax errors and portable wire formatting.
mod format;
pub(crate) mod graph;
pub(crate) mod syntax;

#[cfg(feature = "wire-openai-chat-completions")]
pub(crate) use format::{array_index, write_string};
pub(crate) use format::{js_number, write_value};
