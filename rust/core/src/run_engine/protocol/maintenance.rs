use crate::model::UsageCounters;
use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Maintenance {
    CompactionStart {
        compaction_id: String,
        trigger: Trigger,
        estimated_input_tokens: f64,
    },
    CompactionEnd {
        compaction_id: String,
        trigger: Trigger,
        status: Status,
        shadowed_seqs: Vec<u64>,
        estimated_tokens_before: f64,
        estimated_tokens_after: f64,
        #[serde(skip_serializing_if = "Option::is_none")]
        threshold_tokens: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        estimated_non_compactable_tokens: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        backoff_reason: Option<Backoff>,
        #[serde(skip_serializing_if = "Option::is_none")]
        cooldown_steps: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        usage: Option<Box<UsageCounters>>,
    },
}

pub(in crate::run_engine) type Trigger = super::CompactionTrigger;
pub(in crate::run_engine) type Status = super::CompactionStatus;
pub(in crate::run_engine) type Backoff = super::CompactionBackoff;
