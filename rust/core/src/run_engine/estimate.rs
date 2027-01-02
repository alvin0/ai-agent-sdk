//! Deterministic estimates used for context planning and output clipping. Never used as billed usage.
use super::{
    agent::{Error, ToolSchema},
    compaction_cost,
};
use crate::model::{ContentBlock, Message};
use std::sync::Arc;

/// Estimate the total prompt, including framing, optional instructions and advertised tools.
/// Pass no system text and an empty schema slice when only messages are sent.
pub fn estimate_context_tokens(
    system: Option<&str>,
    messages: &[Arc<Message>],
    tools: &[ToolSchema],
) -> Result<u64, Error> {
    count(
        compaction_cost::costs(system, messages.iter().map(Arc::as_ref), tools),
        0,
    )
}

/// Estimate one message including its framing, without the surrounding prompt.
pub fn estimate_message_tokens(message: &Message) -> Result<u64, Error> {
    count(
        compaction_cost::costs::<ToolSchema>(None, std::iter::once(message), &[]),
        1,
    )
}

fn count(costs: Result<Vec<f64>, compaction_cost::Fault>, index: usize) -> Result<u64, Error> {
    let costs = costs.map_err(|e| match e {
        compaction_cost::Fault::Encoding(error) => Error::from(error),
        compaction_cost::Fault::Size => Error::config("context estimate is too large"),
        compaction_cost::Fault::InvalidBlock => Error::config("invalid context token cost program"),
    })?;
    costs
        .get(index)
        .copied()
        .filter(|&cost| cost >= 0.0 && crate::accounting::is_safe_integer(cost))
        .map(|cost| crate::composition::observation_counter(cost, 0.0))
        .ok_or_else(|| Error::config("context estimate is outside the supported token range"))
}

/// Estimate tool text at four UTF-16 units per token, rounding up.
pub fn estimate_text_tokens(text: &str) -> usize {
    crate::tool::result::text_tokens(text.encode_utf16().count())
}

/// Estimate just the text blocks of a tool result. Each text block rounds up independently.
pub fn estimate_text_block_tokens(blocks: &[ContentBlock]) -> usize {
    let Ok(total) = text_blocks(
        blocks,
        |block| Ok::<_, std::convert::Infallible>(block.kind.as_str()),
        |block| {
            Ok(block
                .fields
                .get("text")
                .and_then(|text| text.as_str())
                .map_or(0, estimate_text_tokens))
        },
    );
    total
}

/// Count each text block separately. Non-text blocks never require a read of the payload.
pub(crate) fn text_blocks<B, T, K, E>(
    blocks: impl IntoIterator<Item = B>,
    kind: impl Fn(&B) -> Result<K, E>,
    measure: impl Fn(&B) -> Result<T, E>,
) -> Result<T, E>
where
    T: Default + std::ops::AddAssign,
    K: AsRef<str>,
{
    let mut total = T::default();
    for block in blocks {
        if kind(&block)?.as_ref() == "text" {
            total += measure(&block)?;
        }
    }
    Ok(total)
}

/// An output preview and the estimated size before inserting any omission marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TruncatedText {
    /// Text kept from each end, separated by a marker only when shortened.
    pub text: String,
    /// Estimated tokens in the uncut input.
    pub original_tokens: u32,
}

/// Keep the two ends of oversized tool text. The budget excludes the omission marker.
/// Retains at least the first character of nonempty input even with a zero budget.
pub fn truncate_middle_to_tokens(text: &str, max_tokens: u32) -> TruncatedText {
    let (text, original_tokens) = crate::agent_loop::output::truncate_text(text, max_tokens);
    TruncatedText { text, original_tokens }
}
