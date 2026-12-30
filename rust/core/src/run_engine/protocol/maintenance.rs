use crate::model::UsageCounters;
use serde::{Deserialize, Serialize};

/// A summary notification. The application receives integer estimates and the original provider counters.
#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Maintenance<Count = f64, Bill = UsageCounters> {
    /// Selection has completed and the journal contains a start entry.
    CompactionStart {
        /// Identifier shared by both notifications and by the checkpoint.
        compaction_id: String,
        /// Reason for the summary.
        trigger: Trigger,
        /// Prompt cost including pinned messages.
        estimated_input_tokens: Count,
    },
    /// The attempt has committed or failed.
    CompactionEnd {
        /// The identifier of the matching start.
        compaction_id: String,
        /// Reason for the summary.
        trigger: Trigger,
        /// Whether the selected prefix was replaced.
        status: Status,
        /// Journal positions covered by the checkpoint, empty on failure.
        shadowed_seqs: Vec<u64>,
        /// Prompt cost before the attempt.
        estimated_tokens_before: Count,
        /// Prompt cost after replacement, unchanged on failure.
        estimated_tokens_after: Count,
        /// Pressure threshold, absent without a budget or on failure.
        #[serde(skip_serializing_if = "Option::is_none")]
        threshold_tokens: Option<Count>,
        /// Prompt cost outside the selected prefix, absent on failure.
        #[serde(skip_serializing_if = "Option::is_none")]
        estimated_non_compactable_tokens: Option<Count>,
        /// Reason pressure checks were postponed, if any.
        #[serde(skip_serializing_if = "Option::is_none")]
        backoff_reason: Option<Backoff>,
        /// Number of skipped steps, absent without backoff.
        #[serde(skip_serializing_if = "Option::is_none")]
        cooldown_steps: Option<u64>,
        /// Text of the committed summary, absent on failure.
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Error message, absent on success.
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        /// Usage as reported for the summary, absent if unavailable.
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Box<Bill>>,
    },
}

pub(in crate::run_engine) type Trigger = super::CompactionTrigger;
pub(in crate::run_engine) type Status = super::CompactionStatus;
pub(in crate::run_engine) type Backoff = super::CompactionBackoff;
