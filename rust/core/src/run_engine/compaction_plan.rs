//! Select and finalize one compaction checkpoint over a Rust-owned transcript.
use super::{CompactionBackoff, CompactionTrigger as Trigger, history_surface::Sequence};
use crate::{
    memory::{CompactionBudgetInput, compactable_prefix_length, resolve_compaction_budget},
    model::{Message, UsageCounters},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

pub(super) struct Row<'a> {
    pub(super) sequence: Sequence,
    pub(super) message: &'a Message,
    pub(super) input_tokens: f64,
}

pub(super) struct Plan {
    trigger: Trigger,
    threshold: Option<f64>,
    shadowed: Vec<Sequence>,
    before: f64,
    selected: f64,
}

#[derive(Debug, PartialEq)]
pub(super) enum Fault {
    InvalidEstimate,
    InvalidHistory,
    NoSavings { selected: f64, checkpoint: f64 },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Summary {
    pub(super) summary: String,
    pub(super) provider: String,
    pub(super) model: String,
    pub(super) usage: Option<Box<UsageCounters>>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Checkpoint {
    pub(super) compaction_id: String,
    pub(super) trigger: Trigger,
    pub(super) summary: String,
    pub(super) shadowed_seqs: Vec<Sequence>,
    pub(super) estimated_tokens_before: f64,
    pub(super) estimated_tokens_after: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) threshold_tokens: Option<f64>,
    pub(super) estimated_non_compactable_tokens: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) backoff_reason: Option<CompactionBackoff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) cooldown_steps: Option<u32>,
    pub(super) provider: String,
    pub(super) model: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) usage: Option<Box<UsageCounters>>,
}

impl Plan {
    pub(super) fn estimated_before(&self) -> f64 {
        self.before
    }

    pub(super) fn shadowed(&self) -> &[Sequence] {
        &self.shadowed
    }
    pub(super) fn select(
        trigger: Trigger,
        rows: &[Row<'_>],
        budget: CompactionBudgetInput,
    ) -> Result<Option<Self>, Fault> {
        if rows.iter().any(|row| !valid_estimate(row.input_tokens)) || !valid_estimate(budget.total_tokens) {
            return Err(Fault::InvalidEstimate);
        }
        if rows.len() < 2 {
            return Ok(None);
        }
        let resolved = resolve_compaction_budget(budget);
        let threshold = resolved.map(|[threshold, _]| threshold);
        if trigger == Trigger::Pressure
            && crate::memory::compactor::below_pressure(budget.total_tokens, threshold, true)
        {
            return Ok(None);
        }
        let last = (trigger == Trigger::ContextOverflow).then(|| rows.last().map_or(1., |row| row.input_tokens));
        let retained = crate::memory::compactor::retained(budget.total_tokens, resolved.map(|[_, n]| n), last);
        let split = prefix(rows, retained)?;
        let selected = rows.get(..split).ok_or(Fault::InvalidHistory)?;
        if selected.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            trigger,
            threshold,
            shadowed: selected.iter().map(|row| row.sequence).collect(),
            before: budget.total_tokens,
            selected: selected.iter().map(|row| row.input_tokens).sum(),
        }))
    }

    pub(super) fn commit(
        self,
        compaction_id: String,
        summary: Summary,
        checkpoint_tokens: f64,
    ) -> Result<Checkpoint, Fault> {
        if !valid(checkpoint_tokens) {
            return Err(Fault::InvalidEstimate);
        }
        let estimated_tokens_after = crate::memory::compactor::projected(self.before, self.selected, checkpoint_tokens)
            .ok_or(Fault::NoSavings {
                selected: self.selected,
                checkpoint: checkpoint_tokens,
            })?;
        let estimated_non_compactable_tokens = (self.before - self.selected).max(0.);
        let backoff_reason = self.pressure_backoff(estimated_tokens_after, estimated_non_compactable_tokens);
        let cooldown_steps = backoff_reason
            .as_ref()
            .map(|_| crate::memory::compactor::PRESSURE_BACKOFF_STEPS);
        Ok(Checkpoint {
            compaction_id,
            trigger: self.trigger,
            summary: summary.summary,
            shadowed_seqs: self.shadowed,
            estimated_tokens_before: self.before,
            estimated_tokens_after,
            threshold_tokens: self.threshold,
            estimated_non_compactable_tokens,
            backoff_reason,
            cooldown_steps,
            provider: summary.provider,
            model: summary.model,
            usage: summary.usage,
        })
    }

    fn pressure_backoff(&self, after: f64, non_compactable: f64) -> Option<CompactionBackoff> {
        if self.trigger != Trigger::Pressure {
            return None;
        }
        let threshold = self.threshold?;
        match crate::memory::compaction_pressure_backoff(threshold, self.before, after, non_compactable) {
            1 => Some(CompactionBackoff::UnreachableThreshold),
            2 => Some(CompactionBackoff::LowSavings),
            _ => None,
        }
    }
}

fn tool_words(rows: &[Row<'_>]) -> Result<Vec<u32>, Fault> {
    let mut ids = HashMap::new();
    let mut words = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let index = u32::try_from(index).map_err(|_| Fault::InvalidHistory)?;
        for block in &row.message.content {
            let (kind, key) = match block.kind.as_str() {
                "tool-call" => (0, "id"),
                "tool-result" => (1, "toolCallId"),
                _ => continue,
            };
            let id = block
                .fields
                .get(key)
                .and_then(Value::as_str)
                .ok_or(Fault::InvalidHistory)?;
            let next = u32::try_from(ids.len()).map_err(|_| Fault::InvalidHistory)?;
            let id = *ids.entry(id).or_insert(next);
            words.extend([index, id, kind]);
        }
    }
    Ok(words)
}

// Unknown input image details make the aggregate indeterminate. The
// checkpoint itself is text and still requires a finite token count.
fn valid_estimate(value: f64) -> bool {
    value.is_nan() || valid(value)
}

fn valid(value: f64) -> bool {
    value >= 0.0 && crate::accounting::is_safe_integer(value)
}

pub(super) fn prefix(rows: &[Row<'_>], retained: f64) -> Result<usize, Fault> {
    let estimates = rows.iter().map(|row| row.input_tokens).collect::<Vec<_>>();
    let paired = tool_words(rows)?;
    let split = compactable_prefix_length(&estimates, &paired, retained).map_err(|_| Fault::InvalidHistory)?;
    usize::try_from(split).map_err(|_| Fault::InvalidHistory)
}
