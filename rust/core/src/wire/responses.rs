//! OpenAI Responses item lifecycles and request replay decisions.

use core::fmt;

const SUMMARY: u32 = 1;
const CONTENT: u32 = 2;
const PART_SUPPLIED: u32 = 4;
const PART_CHANGED: u32 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponsesError {
    TooManyItems,
    UnknownItem,
    InvalidItemKind,
    InvalidReasoningDelta,
}

impl fmt::Display for ResponsesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::TooManyItems => "too many Responses output items",
            Self::UnknownItem => "unknown Responses output item index",
            Self::InvalidItemKind => "invalid Responses output item kind",
            Self::InvalidReasoningDelta => "invalid Responses reasoning delta flags",
        })
    }
}

impl std::error::Error for ResponsesError {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum ReasoningKind {
    #[default]
    None,
    Summary,
    Content,
    Mixed,
}

impl ReasoningKind {
    fn merge(self, incoming: Self) -> Self {
        if self == Self::None || self == incoming {
            incoming
        } else {
            Self::Mixed
        }
    }
}

#[derive(Debug, Default)]
struct Item {
    summary_part_supplied: bool,
    content_part_supplied: bool,
    reasoning: ReasoningKind,
}

/// Per-stream decisions. The adapter retains parsed wire values and text.
#[derive(Debug)]
pub struct ResponsesStream {
    items: Vec<Item>,
    json_output: bool,
    saw_text: bool,
    saw_tool_call: bool,
}

impl ResponsesStream {
    #[must_use]
    pub fn new(json_output: bool) -> Self {
        Self {
            items: Vec::new(),
            json_output,
            saw_text: false,
            saw_tool_call: false,
        }
    }

    /// Allocate the first-seen position of an accepted, distinct item.
    pub fn open(&mut self, kind: u32) -> Result<u32, ResponsesError> {
        if kind > 3 {
            return Err(ResponsesError::InvalidItemKind);
        }
        let index = u32::try_from(self.items.len()).map_err(|_| ResponsesError::TooManyItems)?;
        self.items.push(Item::default());
        self.saw_tool_call |= kind == 2;
        Ok(index)
    }

    /// Allocate a synthesized text block after the caller verified JSON recovery.
    pub fn recover_text(&mut self) -> Result<u32, ResponsesError> {
        self.open(0)
    }

    /// Observe a reasoning delta and return whether it starts a new paragraph.
    /// The adapter supplies strict JS equality against the previous raw part key.
    pub fn reasoning_delta(&mut self, index: u32, flags: u32) -> Result<bool, ResponsesError> {
        if flags & !(SUMMARY | CONTENT | PART_SUPPLIED | PART_CHANGED) != 0 {
            return Err(ResponsesError::InvalidReasoningDelta);
        }
        let item = self.items.get_mut(index as usize).ok_or(ResponsesError::UnknownItem)?;
        let supplied = flags & PART_SUPPLIED != 0;
        let changed = flags & PART_CHANGED != 0;
        let (kind, previous) = match flags & (SUMMARY | CONTENT) {
            SUMMARY => (ReasoningKind::Summary, &mut item.summary_part_supplied),
            CONTENT => (ReasoningKind::Content, &mut item.content_part_supplied),
            _ => return Err(ResponsesError::InvalidReasoningDelta),
        };
        let separator = *previous && supplied && changed;
        if kind == ReasoningKind::Summary || supplied {
            *previous = supplied;
        }
        item.reasoning = item.reasoning.merge(kind);
        Ok(separator)
    }

    /// A completed answer with content prevents JSON recovery from reasoning.
    pub fn finish_text(&mut self, nonempty: bool) {
        self.saw_text |= nonempty;
    }

    /// Completion bits: tool calls (1) and eligible JSON recovery (2).
    #[must_use]
    pub fn complete(&self) -> u32 {
        u32::from(self.saw_tool_call) | (u32::from(self.json_output && !self.saw_tool_call && !self.saw_text) << 1)
    }

    /// Choose authoritative text and label. Inputs are presence flags for done
    /// summary (1), accumulated deltas (2), and done raw content (4).
    /// The low two result bits are the text source (0 raw, 1 summary, 2 delta).
    /// The next two are the label (0 unlabelled, 1 summary, 2 raw content).
    pub fn reasoning_done(&self, index: u32, flags: u32) -> Result<u32, ResponsesError> {
        let item = self.items.get(index as usize).ok_or(ResponsesError::UnknownItem)?;
        if flags & 1 != 0 {
            return Ok(1 | (1 << 2));
        }
        let source = if flags & 2 != 0 { 2 } else { 0 };
        let label = match item.reasoning {
            ReasoningKind::Summary => 1,
            ReasoningKind::Content => 2,
            ReasoningKind::None if flags & 4 != 0 => 2,
            ReasoningKind::None | ReasoningKind::Mixed => 0,
        };
        Ok(source | (label << 2))
    }
}

/// Content replay flags are id (1), encryption (2), stored summary (4), and
/// stored raw content (8). Result: omit (0), stored content (1), or block fallback (2).
#[must_use]
pub fn replay_content(flags: u32) -> u32 {
    if flags & 1 == 0 {
        0
    } else if flags & 8 != 0 {
        1
    } else if flags & 6 != 0 {
        0
    } else {
        2
    }
}

/// Summary replay flags are nonempty stored summary (1), selected raw content
/// (2), and stored raw content (4). Result: empty (0), stored summary (1), or fallback (2).
#[must_use]
pub fn replay_summary(flags: u32) -> u32 {
    if flags & 1 != 0 {
        1
    } else if flags & 6 != 0 {
        0
    } else {
        2
    }
}

/// Provider input includes both cache buckets, deducted in wire accounting order.
#[must_use]
pub fn uncached_input(input: f64, cache_read: f64, cache_write: f64) -> f64 {
    input - cache_read - cache_write
}

/// Output format disposition: omit (0), plain text (1), schema (2), unsupported schema (3).
#[must_use]
pub fn output_format(text: bool, supported: bool) -> u32 {
    match (text, supported) {
        (true, false) => 0,
        (true, true) => 1,
        (false, true) => 2,
        (false, false) => 3,
    }
}

#[cfg(test)]
mod tests;

mod binding;
mod request;
mod translate;

pub use super::codec::stringify;
use super::codec::{js_string, list, put, string, truthy, utf16};
pub use crate::model::WireError;
pub use binding::{BindingTranslator, metadata_json, serialize_json};
pub use request::serialize;
pub use translate::Translator;

use serde_json::{Value, json};

pub const ENDPOINT_PATH: &str = "/responses";

pub fn default_dialect() -> Value {
    json!({
        "sampling": true,
        "maxOutputTokens": true,
        "structuredOutputs": true,
        "store": false,
        "include": ["reasoning.encrypted_content"],
        "reasoningSummary": "auto",
    })
}
