use super::super::Ordered;
use super::super::json::Output;
use super::{Field, HistoryEvent, Layout};

impl HistoryEvent {
    pub(in crate::run_engine::history_log) fn kind(&self) -> &'static str {
        use HistoryEvent::*;
        match self {
            User { .. } => "user",
            Assistant { .. } => "assistant",
            ToolCall { .. } => "tool-call",
            ToolResult { .. } => "tool-result",
            CompactionStart { .. } => "compaction-start",
            CompactionPrune { .. } => "compaction-prune",
            CompactionSummary { .. } => "compaction-summary",
            CompactionEnd { .. } => "compaction-end",
        }
    }
}

pub(super) fn write_field<M: Output>(
    event: &HistoryEvent,
    key: Field,
    keys: &Layout,
    map: &mut M,
) -> Result<(), M::Error> {
    use HistoryEvent::*;
    match (key, event) {
        (Field::Kind, _) => map.field("kind", event.kind()),
        (Field::Message, _) => {
            let message = event
                .message()
                .ok_or_else(|| serde::ser::Error::custom("missing history message"))?;
            map.message(message, &keys.message)
        }
        (Field::Interrupted, Assistant { interrupted, .. }) => map.field("interrupted", interrupted),
        (Field::OmittedImages, Assistant { omitted_images, .. }) => map.field("omittedImages", omitted_images),
        (Field::Usage, Assistant { usage, .. } | CompactionSummary { usage, .. }) => {
            map.field("usage", &usage.as_deref().map(|v| Ordered(v, &keys.usage)))
        }
        (Field::CallId, ToolCall { call_id, .. } | ToolResult { call_id, .. } | CompactionPrune { call_id, .. }) => {
            map.field("callId", call_id)
        }
        (Field::Name, ToolCall { name, .. }) => map.field("name", name),
        (Field::RawArguments, ToolCall { raw_arguments, .. }) => map.field("rawArguments", raw_arguments),
        (Field::Result, ToolResult { result, .. }) => {
            let layout = keys
                .result
                .as_deref()
                .ok_or_else(|| serde::ser::Error::custom("missing result layout"))?;
            map.field("result", &Ordered(result.as_ref(), layout))
        }
        _ => write_compaction(event, key, map),
    }
}

fn write_compaction<M: Output>(event: &HistoryEvent, key: Field, map: &mut M) -> Result<(), M::Error> {
    use HistoryEvent::*;
    match (key, event) {
        (
            Field::CompactionId,
            CompactionStart { compaction_id, .. }
            | CompactionSummary { compaction_id, .. }
            | CompactionEnd { compaction_id, .. },
        ) => map.field("compactionId", compaction_id),
        (Field::At, CompactionStart { at, .. } | CompactionEnd { at, .. }) => map.field("at", at),
        (Field::Trigger, CompactionStart { trigger, .. }) => map.field("trigger", trigger),
        (Field::OriginalSeq, CompactionPrune { original_seq, .. }) => map.field("originalSeq", original_seq),
        (Field::CharsBefore, CompactionPrune { chars_before, .. }) => map.field("charsBefore", chars_before),
        (Field::CharsAfter, CompactionPrune { chars_after, .. }) => map.field("charsAfter", chars_after),
        (Field::Summary, CompactionSummary { summary, .. }) => map.field("summary", summary),
        (Field::ShadowedSeqs, CompactionSummary { shadowed_seqs, .. }) => map.field("shadowedSeqs", shadowed_seqs),
        (
            Field::EstimatedTokensBefore,
            CompactionSummary {
                estimated_tokens_before,
                ..
            },
        ) => map.field("estimatedTokensBefore", estimated_tokens_before),
        (
            Field::EstimatedTokensAfter,
            CompactionSummary {
                estimated_tokens_after, ..
            },
        ) => map.field("estimatedTokensAfter", estimated_tokens_after),
        (Field::Provider, CompactionSummary { provider, .. }) => map.field("provider", provider),
        (Field::Model, CompactionSummary { model, .. }) => map.field("model", model),
        (Field::Status, CompactionEnd { status, .. }) => map.field("status", status),
        (Field::ThresholdTokens, CompactionEnd { threshold_tokens, .. }) => {
            map.field("thresholdTokens", threshold_tokens)
        }
        (
            Field::EstimatedNonCompactableTokens,
            CompactionEnd {
                estimated_non_compactable_tokens,
                ..
            },
        ) => map.field("estimatedNonCompactableTokens", estimated_non_compactable_tokens),
        (Field::BackoffReason, CompactionEnd { backoff_reason, .. }) => map.field("backoffReason", backoff_reason),
        (Field::CooldownSteps, CompactionEnd { cooldown_steps, .. }) => map.field("cooldownSteps", cooldown_steps),
        (Field::Error, CompactionEnd { error, .. }) => map.field("error", error),
        _ => Err(serde::ser::Error::custom("invalid history field order")),
    }
}
