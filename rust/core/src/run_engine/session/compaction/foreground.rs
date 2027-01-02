//! Standalone maintenance borrows the same per-turn state as automatic session maintenance.
use super::{Attempt, Checkpoint, Compacted, JournalLoan, MaintenanceCheckpoint, MaintenanceReceipt, Summarizing};
use crate::{
    model::Message,
    run_engine::{
        CompactionTrigger,
        agent::{Cancel, Error, Moment, Usage},
        maintenance_rounds::Next,
    },
};
use std::{sync::Arc, time::Duration};

/// A start or end notification, including the provider's original counters on success.
pub type CompactionEvent = crate::run_engine::protocol::Maintenance<u64, Usage>;

/// Context for a pressure check or request recovery. Construct one per work step.
pub struct CompactionStep {
    /// Turn identifier. A new turn resets the overflow allowance.
    pub turn: u32,
    /// Step within the turn.
    pub step: u32,
    /// Foreground time limit, shortened by the configured summary timeout.
    pub timeout: Duration,
    /// Fixed context to include before history. Use an empty vector for none.
    pub pinned_messages: Vec<Arc<Message>>,
    /// Caller cancellation. A fresh signal permits work by default.
    pub cancel: Cancel,
}

impl Checkpoint {
    pub(super) fn receipt(&self) -> MaintenanceReceipt {
        MaintenanceReceipt::Committed(MaintenanceCheckpoint {
            after: self.estimated_tokens_after,
            threshold: self.threshold_tokens,
            backoff_steps: self.cooldown_steps,
        })
    }
}

fn count(n: f64) -> u64 {
    crate::composition::observation_counter(n, 0.)
}

#[derive(Default)]
pub(super) struct Progress {
    start: Option<Attempt>,
    completed: Option<CompactionEvent>,
    receipt: Option<MaintenanceReceipt>,
}

impl Progress {
    pub(super) fn committed(&mut self, attempt: &Attempt, checkpoint: &Checkpoint) {
        self.completed = Some(attempt.completed_with(checkpoint, count, |raw| raw.into()));
        self.receipt = Some(checkpoint.receipt());
    }
}

fn message(error: &Error) -> String {
    match error {
        Error::Model { message, .. } | Error::Limit { message, .. } | Error::Tool { message, .. } => message.clone(),
        _ => error.to_string(),
    }
}

impl<'a> Summarizing<'a> {
    pub(super) fn report_to(&mut self, progress: &'a mut Progress) {
        let Some(active) = self.session.compaction.as_ref() else {
            return;
        };
        if active.attempt.trigger != CompactionTrigger::Manual {
            progress.start = Some(active.attempt.clone());
            self.progress = Some(progress);
        }
    }

    /// Start notification for a standalone pressure or recovery operation. Manual calls do not emit one.
    pub fn notification(&self) -> Option<CompactionEvent> {
        let attempt = self.progress.as_ref()?.start.as_ref()?;
        Some(attempt.start_with(count(attempt.before)))
    }

    /// Preserve the actual provider or deadline failure in the journal before releasing the stream.
    pub fn fail(self, at: Moment, error: Error) -> Error {
        self.cancel.cancel(message(&error));
        let _ = self.session.abort_maintenance(&at.at, &message(&error));
        error
    }
}

impl CompactionTrigger {
    pub(crate) fn context_overflow(code: Option<&str>) -> bool {
        code == Some(crate::leaf::CONTEXT_WINDOW_EXCEEDED_CODE)
    }
}

impl JournalLoan<'_> {
    /// Begin pressure maintenance or recover the supplied request error. Only a window error is retried.
    pub fn maintain(&mut self, step: &CompactionStep, failure: Option<&Error>) -> Next {
        if step.cancel.reason().is_some() {
            return Next::Dispatch;
        }
        let Some(rounds) = self.state.maintenance.as_mut() else {
            return Next::Dispatch;
        };
        match failure {
            None => rounds.pressure(step.turn),
            Some(Error::Model { code, .. }) if CompactionTrigger::context_overflow(Some(code)) => {
                rounds.overflow(step.turn)
            }
            _ => Next::Dispatch,
        }
    }

    /// Take the end event exactly once, after committing or recording failure.
    pub fn notification(&mut self, failure: Option<&Error>) -> Option<CompactionEvent> {
        let attempt = self.progress.start.take()?;
        self.progress
            .completed
            .take()
            .or_else(|| Some(attempt.failure_with(&message(failure?), count(attempt.before))))
    }

    /// Apply a summary receipt to the session's cooldown and per-turn retry state.
    pub fn advance(&mut self, result: Result<Option<Compacted>, Error>, signal: &Cancel) -> Result<Next, Error> {
        let receipt = match result {
            Err(Error::Model { ref code, .. }) if code == "LIFECYCLE_HOOK_STOP" => {
                return result.map(|_| Next::Dispatch);
            }
            Err(_) => MaintenanceReceipt::Failed,
            Ok(None) => MaintenanceReceipt::Skipped,
            Ok(Some(_)) if signal.reason().is_some() => MaintenanceReceipt::Failed,
            Ok(Some(_)) => self
                .progress
                .receipt
                .take()
                .ok_or_else(|| Error::host("missing checkpoint receipt"))?,
        };
        self.progress = Progress::default();
        self.state
            .maintenance
            .as_mut()
            .and_then(|rounds| rounds.complete(receipt))
            .ok_or_else(|| Error::host("no pending compaction"))
    }
}

impl crate::run_engine::agent::RequestTemplate {
    /// Notifications never veto compaction. Wait at most the teardown interval (30 seconds by default).
    pub fn observer_window(&self) -> Option<Duration> {
        self.definition
            .compaction
            .as_ref()
            .map(|policy| policy.teardown_timeout)
    }
}

impl Checkpoint {
    pub(super) fn report(self, usage: Usage, authoritative: bool) -> Compacted {
        Compacted {
            id: self.compaction_id,
            trigger: self.trigger,
            estimated_tokens_before: count(self.estimated_tokens_before),
            estimated_tokens_after: count(self.estimated_tokens_after),
            threshold_tokens: self.threshold_tokens.map(count),
            estimated_non_compactable_tokens: count(self.estimated_non_compactable_tokens),
            backoff_reason: self.backoff_reason,
            cooldown_steps: self.cooldown_steps,
            provider: self.provider,
            model: self.model,
            shadowed_seqs: self.shadowed_seqs.iter().map(|seq| seq.value()).collect(),
            summary: self.summary,
            usage,
            authoritative,
            replaced: self.shadowed_seqs.len(),
        }
    }
}
