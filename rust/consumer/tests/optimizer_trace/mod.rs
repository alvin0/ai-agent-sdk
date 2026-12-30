//! Preserve tool-result ordering while normalizing the large fixture log.
use super::log;
use ai_agent_sdk::{Content, Message};
use std::sync::Arc;

/// Compare every text block, abbreviating only exact copies of the original log.
pub(super) fn state(messages: &[Arc<Message>]) -> Vec<String> {
    messages
        .iter()
        .flat_map(|m| m.blocks())
        .filter_map(|block| match block {
            Content::ToolResult { blocks, .. } => Some(blocks),
            _ => None,
        })
        .flatten()
        .filter_map(|child| match child.view() {
            Content::Text(text) if text == log() => Some("raw".to_owned()),
            Content::Text(text) => Some(text.to_owned()),
            _ => None,
        })
        .collect()
}
