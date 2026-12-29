//! Borrowed views leave provider-specific metadata in its original message.
use crate::model::{ContentBlock, Message};
use serde_json::Value;

/// A conversation participant.
#[derive(Debug, Copy, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Role<'a> {
    /// Application instruction.
    System,
    /// User input, including tool result messages.
    User,
    /// Model output.
    Assistant,
    /// A protocol with a separate tool role.
    Tool,
    /// An unrecognized role, preserved verbatim.
    Other(&'a str),
}

/// A typed view of an open provider block.
#[derive(Debug)]
#[non_exhaustive]
pub enum Content<'a> {
    /// Text visible to the model.
    Text(&'a str),
    /// A reasoning block.
    Reasoning(&'a str),
    /// An image with its source metadata.
    Image(&'a ContentBlock),
    /// A document with its source metadata.
    Document(&'a ContentBlock),
    /// An invocation with decoded arguments.
    ToolCall {
        id: &'a str,
        name: &'a str,
        arguments: Value,
    },
    /// All rendered blocks of a tool response.
    ToolResult {
        id: &'a str,
        is_error: bool,
        blocks: Vec<ContentBlock>,
    },
    /// An extension or incomplete block. All original fields are retained.
    Other(&'a ContentBlock),
}

impl Message {
    /// Borrow the message's role without copying its metadata.
    pub fn role(&self) -> Role<'_> {
        match self.role.as_str() {
            "system" => Role::System,
            "user" => Role::User,
            "assistant" => Role::Assistant,
            "tool" => Role::Tool,
            other => Role::Other(other),
        }
    }

    /// Iterate over typed views of the original blocks.
    pub fn blocks(&self) -> impl Iterator<Item = Content<'_>> {
        self.content.iter().map(ContentBlock::view)
    }
}

impl ContentBlock {
    /// View a known block, preserving the source of an unknown one.
    pub fn view(&self) -> Content<'_> {
        self.known().unwrap_or(Content::Other(self))
    }

    fn known(&self) -> Option<Content<'_>> {
        let text = |key| self.fields.get(key)?.as_str();
        Some(match self.kind.as_str() {
            "text" => Content::Text(text("text")?),
            "reasoning" => Content::Reasoning(text("text")?),
            "image" => Content::Image(self),
            "document" => Content::Document(self),
            "tool-call" => Content::ToolCall {
                id: text("id")?,
                name: text("name")?,
                arguments: crate::run_engine::arguments::read(text("arguments")?).ok()?,
            },
            "tool-result" => Content::ToolResult {
                id: text("toolCallId")?,
                is_error: self.fields.get("isError").and_then(Value::as_bool).unwrap_or(false),
                blocks: self
                    .fields
                    .get("content")?
                    .as_array()?
                    .iter()
                    .map(|value| serde::Deserialize::deserialize(value).ok())
                    .collect::<Option<_>>()?,
            },
            _ => return None,
        })
    }
}

impl Role<'_> {
    /// Stable role name for logs, including an unrecognized provider role.
    pub const fn kind(&self) -> &str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Assistant => "assistant",
            Self::Tool => "tool",
            Self::Other(role) => role,
        }
    }
}

impl Content<'_> {
    /// Stable block name for logs, including an extension's original name.
    pub fn kind(&self) -> &str {
        match self {
            Self::Text(_) => "text",
            Self::Reasoning(_) => "reasoning",
            Self::Image(_) => "image",
            Self::Document(_) => "document",
            Self::ToolCall { .. } => "tool-call",
            Self::ToolResult { .. } => "tool-result",
            Self::Other(block) => &block.kind,
        }
    }
}
