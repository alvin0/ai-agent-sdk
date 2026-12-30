//! History events retain shared messages. Only counts differ between a wire event and the public SDK.
use super::{CompactionBackoff, CompactionStatus, CompactionTrigger, ToolResult};
use crate::model::{Message, UsageCounters};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Event stored at one durable sequence position. Message visibility is controlled separately.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum HistoryEvent<C = f64, B = UsageCounters> {
    /// Input from a user or the application.
    User {
        /// Original input with a unique ID.
        message: Arc<Message>,
    },
    /// Reply from a model, possibly interrupted.
    Assistant {
        /// Recorded reply, including all tool calls.
        message: Arc<Message>,
        /// Omit for completed replies. Only true is accepted when present.
        #[serde(skip_serializing_if = "Option::is_none")]
        interrupted: Option<bool>,
        /// Number of dropped images, absent when none were dropped.
        #[serde(skip_serializing_if = "Option::is_none")]
        omitted_images: Option<u32>,
        /// Reported usage, absent when unknown.
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Box<B>>,
    },
    /// A summary attempt was admitted.
    CompactionStart {
        /// Unique attempt ID.
        compaction_id: String,
        /// Why the attempt started.
        trigger: CompactionTrigger,
        /// UTC ISO timestamp with milliseconds.
        at: String,
    },
    /// Earlier tool text was shortened.
    CompactionPrune {
        /// ID of the affected tool call.
        call_id: String,
        /// One-based journal position before pruning.
        original_seq: u32,
        /// Original length in UTF-16 code units.
        chars_before: u32,
        /// Length remaining after pruning.
        chars_after: u32,
    },
    /// A checkpoint covers a set of currently visible positions.
    CompactionSummary(SummaryRecord<C, B>),
    /// Terminal outcome of a summary attempt.
    CompactionEnd(EndRecord<C>),
    /// One tool invocation without another copy of the assistant message.
    ToolCall {
        /// Unique invocation ID.
        call_id: String,
        /// Registered name.
        name: String,
        /// Original arguments before decoding.
        raw_arguments: String,
    },
    /// One tool reply with its model-facing message.
    ToolResult {
        /// ID of the corresponding call.
        call_id: String,
        /// A user message containing the matching result block.
        message: Arc<Message>,
        /// The application's reply.
        result: Arc<ToolResult>,
        /// Optional field paths preserved by JavaScript. Leave absent for native results.
        #[serde(skip_serializing_if = "Option::is_none")]
        undefined_fields: Option<Arc<Vec<Vec<String>>>>,
    },
}

impl<C, B> HistoryEvent<C, B> {
    pub(in crate::run_engine) fn convert<T, U>(self, count: fn(C) -> T, bill: fn(B) -> U) -> HistoryEvent<T, U> {
        let usage_map = |u: Box<B>| Box::new(bill(*u));
        match self {
            Self::User { message } => HistoryEvent::User { message },
            Self::Assistant {
                message,
                interrupted,
                omitted_images,
                usage,
            } => HistoryEvent::Assistant {
                message,
                interrupted,
                omitted_images,
                usage: usage.map(usage_map),
            },
            Self::CompactionStart {
                compaction_id,
                trigger,
                at,
            } => HistoryEvent::CompactionStart {
                compaction_id,
                trigger,
                at,
            },
            Self::CompactionPrune {
                call_id,
                original_seq,
                chars_before,
                chars_after,
            } => HistoryEvent::CompactionPrune {
                call_id,
                original_seq,
                chars_before,
                chars_after,
            },
            Self::CompactionSummary(summary) => HistoryEvent::CompactionSummary(summary.convert(count, bill)),
            Self::CompactionEnd(end) => HistoryEvent::CompactionEnd(end.convert(count)),
            Self::ToolCall {
                call_id,
                name,
                raw_arguments,
            } => HistoryEvent::ToolCall {
                call_id,
                name,
                raw_arguments,
            },
            Self::ToolResult {
                call_id,
                message,
                result,
                undefined_fields,
            } => HistoryEvent::ToolResult {
                call_id,
                message,
                result,
                undefined_fields,
            },
        }
    }
}

/// A checkpoint covers a set of currently visible positions.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SummaryRecord<C, B> {
    /// ID of the matching start record.
    pub compaction_id: String,
    /// Nonempty handoff for the next model.
    pub summary: String,
    /// Unique earlier message positions.
    pub shadowed_seqs: Vec<u32>,
    /// Input estimate before the checkpoint.
    pub estimated_tokens_before: C,
    /// Input estimate after the checkpoint.
    pub estimated_tokens_after: C,
    /// Summary provider key.
    pub provider: String,
    /// Summary model key.
    pub model: String,
    /// Provider usage, absent when unknown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Box<B>>,
}

/// Terminal outcome of a summary attempt.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndRecord<C> {
    /// ID of the matching start record.
    pub compaction_id: String,
    /// Completion requires an earlier matching summary.
    pub status: CompactionStatus,
    /// UTC ISO timestamp with milliseconds.
    pub at: String,
    /// Positive pressure threshold when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub threshold_tokens: Option<C>,
    /// Estimated fixed input cost when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_non_compactable_tokens: Option<C>,
    /// Reason to defer a subsequent attempt, absent without a cooldown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backoff_reason: Option<CompactionBackoff>,
    /// Positive step count, absent without a backoff reason.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cooldown_steps: Option<u32>,
    /// Nonempty message for a failure only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl<C, B> SummaryRecord<C, B> {
    fn convert<T, U>(self, count: fn(C) -> T, bill: fn(B) -> U) -> SummaryRecord<T, U> {
        SummaryRecord {
            compaction_id: self.compaction_id,
            summary: self.summary,
            shadowed_seqs: self.shadowed_seqs,
            provider: self.provider,
            model: self.model,
            estimated_tokens_before: count(self.estimated_tokens_before),
            estimated_tokens_after: count(self.estimated_tokens_after),
            usage: self.usage.map(|u| Box::new(bill(*u))),
        }
    }
}

impl<C> EndRecord<C> {
    fn convert<T>(self, count: fn(C) -> T) -> EndRecord<T> {
        EndRecord {
            compaction_id: self.compaction_id,
            status: self.status,
            at: self.at,
            threshold_tokens: self.threshold_tokens.map(count),
            estimated_non_compactable_tokens: self.estimated_non_compactable_tokens.map(count),
            backoff_reason: self.backoff_reason,
            cooldown_steps: self.cooldown_steps,
            error: self.error,
        }
    }
}
