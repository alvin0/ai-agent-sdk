//! Buffer application maintenance notices until the corresponding step or retry decision.
use super::CompactionEvent;
use crate::run_engine::{Completion, protocol::Maintenance};
use std::sync::{Arc, Mutex};

/// A turn hook's ordered maintenance events. Empty by default.
#[derive(Default, Clone)]
pub struct HookEvents(Arc<Mutex<Vec<Maintenance>>>);

impl HookEvents {
    /// Append a compaction notification to the current hook response.
    pub fn emit(&self, event: CompactionEvent) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(event.into());
    }

    /// Deliver buffered events on success. Failures discard them.
    pub fn finish(self, mut completion: Completion) -> Completion {
        if let Completion::StepDecision { events, .. } | Completion::RetryDecision { events, .. } = &mut completion {
            events.append(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()));
        }
        completion
    }
}

fn count(input: u64) -> f64 {
    serde_json::Number::from(input).as_f64().unwrap_or_default()
}

impl From<CompactionEvent> for Maintenance {
    fn from(event: CompactionEvent) -> Self {
        match event {
            CompactionEvent::CompactionStart {
                compaction_id,
                trigger,
                estimated_input_tokens,
            } => Self::CompactionStart {
                compaction_id,
                trigger,
                estimated_input_tokens: count(estimated_input_tokens),
            },
            CompactionEvent::CompactionEnd {
                compaction_id,
                trigger,
                status,
                shadowed_seqs,
                estimated_tokens_before,
                estimated_tokens_after,
                threshold_tokens,
                estimated_non_compactable_tokens,
                backoff_reason,
                cooldown_steps,
                summary,
                error,
                usage,
            } => Self::CompactionEnd {
                compaction_id,
                trigger,
                status,
                shadowed_seqs,
                estimated_tokens_before: count(estimated_tokens_before),
                estimated_tokens_after: count(estimated_tokens_after),
                threshold_tokens: threshold_tokens.map(count),
                estimated_non_compactable_tokens: estimated_non_compactable_tokens.map(count),
                backoff_reason,
                cooldown_steps,
                summary,
                error,
                usage: usage.map(|item| Box::new((*item).into())),
            },
        }
    }
}
