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
            CompactionSummary(_) => "compaction-summary",
            CompactionEnd(_) => "compaction-end",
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
        (Field::Usage, Assistant { usage, .. } | CompactionSummary(crate::run_engine::SummaryRecord { usage, .. })) => {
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
            | CompactionSummary(crate::run_engine::SummaryRecord { compaction_id, .. })
            | CompactionEnd(crate::run_engine::EndRecord { compaction_id, .. }),
        ) => map.field("compactionId", compaction_id),
        (Field::At, CompactionStart { at, .. } | CompactionEnd(crate::run_engine::EndRecord { at, .. })) => {
            map.field("at", at)
        }
        (Field::Trigger, CompactionStart { trigger, .. }) => map.field("trigger", trigger),
        (Field::OriginalSeq, CompactionPrune { original_seq, .. }) => map.field("originalSeq", original_seq),
        (Field::CharsBefore, CompactionPrune { chars_before, .. }) => map.field("charsBefore", chars_before),
        (Field::CharsAfter, CompactionPrune { chars_after, .. }) => map.field("charsAfter", chars_after),
        (Field::Summary, CompactionSummary(crate::run_engine::SummaryRecord { summary, .. })) => {
            map.field("summary", summary)
        }
        (Field::ShadowedSeqs, CompactionSummary(crate::run_engine::SummaryRecord { shadowed_seqs, .. })) => {
            map.field("shadowedSeqs", shadowed_seqs)
        }
        (
            Field::EstimatedTokensBefore,
            CompactionSummary(crate::run_engine::SummaryRecord {
                estimated_tokens_before,
                ..
            }),
        ) => map.field("estimatedTokensBefore", estimated_tokens_before),
        (
            Field::EstimatedTokensAfter,
            CompactionSummary(crate::run_engine::SummaryRecord {
                estimated_tokens_after, ..
            }),
        ) => map.field("estimatedTokensAfter", estimated_tokens_after),
        (Field::Provider, CompactionSummary(crate::run_engine::SummaryRecord { provider, .. })) => {
            map.field("provider", provider)
        }
        (Field::Model, CompactionSummary(crate::run_engine::SummaryRecord { model, .. })) => map.field("model", model),
        (Field::Status, CompactionEnd(crate::run_engine::EndRecord { status, .. })) => map.field("status", status),
        (Field::ThresholdTokens, CompactionEnd(crate::run_engine::EndRecord { threshold_tokens, .. })) => {
            map.field("thresholdTokens", threshold_tokens)
        }
        (
            Field::EstimatedNonCompactableTokens,
            CompactionEnd(crate::run_engine::EndRecord {
                estimated_non_compactable_tokens,
                ..
            }),
        ) => map.field("estimatedNonCompactableTokens", estimated_non_compactable_tokens),
        (Field::BackoffReason, CompactionEnd(crate::run_engine::EndRecord { backoff_reason, .. })) => {
            map.field("backoffReason", backoff_reason)
        }
        (Field::CooldownSteps, CompactionEnd(crate::run_engine::EndRecord { cooldown_steps, .. })) => {
            map.field("cooldownSteps", cooldown_steps)
        }
        (Field::Error, CompactionEnd(crate::run_engine::EndRecord { error, .. })) => map.field("error", error),
        _ => Err(serde::ser::Error::custom("invalid history field order")),
    }
}
