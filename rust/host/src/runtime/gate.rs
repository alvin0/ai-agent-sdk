//! No mutex guard or permit registration crosses a user callback.
use super::{CloseReport, Observers, RuntimeUsage, observer::Active};
use crate::{Cancel, Error, Report, core::composition::Admission};
use crate::{
    Clock,
    core::{
        observation::{EmbeddingSummary, RunStatus},
        run_engine::agent::{Packet, Receipts, RunInput},
    },
    embedding::{EmbeddingError, EmbeddingMany},
};
use std::sync::atomic::{AtomicU64, Ordering};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};
use tokio::sync::{Notify, watch};

#[derive(Default)]
struct State {
    admission: Admission,
    observers: Option<Arc<Observers>>,
    usage: RuntimeUsage,
    next: u64,
    permits: HashMap<u64, Cancel>,
}

/// Admission and completion shared by all resources of one runtime.
pub(crate) struct Gate {
    pub(crate) logger: Option<crate::observability::Logger>,
    lost: AtomicU64,
    state: Mutex<State>,
    drained: Notify,
    closed: watch::Sender<Option<CloseReport>>,
    installed: super::failover::Installed,
}

impl Gate {
    pub(super) fn new(
        observers: Option<Arc<Observers>>,
        logger: Option<crate::observability::Logger>,
        installed: super::failover::Installed,
    ) -> Self {
        Self {
            logger,
            installed,
            lost: AtomicU64::default(),
            state: Mutex::new(State {
                observers,
                ..State::default()
            }),
            drained: Notify::new(),
            closed: watch::Sender::new(None),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(super) fn usage(&self) -> RuntimeUsage {
        self.lock().usage
    }

    pub(super) fn record(&self, report: &Report) {
        self.lock().usage.record(report);
    }

    /// Count events refused by observers.
    pub(super) fn lost(&self) -> u64 {
        self.lost.load(Ordering::Relaxed)
    }

    /// Refuse creation of new resources after close.
    pub(crate) fn check(&self) -> Result<(), Error> {
        if !self.lock().admission.accepting() {
            return Err(closed());
        }
        Ok(())
    }

    /// Register an operation and its deadline signal.
    pub(crate) fn acquire(self: &Arc<Self>) -> Result<Permit, Error> {
        let mut state = self.lock();
        let id = state.next.checked_add(1).ok_or_else(closed)?;
        if !state.admission.acquire() {
            return Err(closed());
        }
        state.next = id;
        let cancel = Cancel::new();
        state.permits.insert(id, cancel.clone());
        Ok(Permit {
            gate: self.clone(),
            observed: None,
            run_id: None,
            id,
            cancel,
            observers: state.observers.clone(),
        })
    }

    fn needs_timer(&self) -> bool {
        let mut state = self.lock();
        if !state.admission.begin_close() {
            return false;
        }
        // Outstanding leases retain their senders until their final report.
        state.observers = None;
        if let Some(done) = state.admission.finish(false) {
            drop(state);
            self.publish(done);
            return false;
        }
        true
    }

    pub(super) async fn close(self: &Arc<Self>, limit: Duration) -> CloseReport {
        let mut receiver = self.closed.subscribe();
        if self.needs_timer() {
            // The initiating caller may stop polling. The first deadline still applies.
            let gate = self.clone();
            let wait = tokio::time::timeout(limit, async move { gate.drained.notified().await });
            let gate = self.clone();
            tokio::spawn(async move {
                let expired = wait.await.is_err();
                gate.finish(expired);
            });
        }
        loop {
            if let Some(done) = receiver.borrow_and_update().clone() {
                return done;
            }
            // The sender is held by self for the entire wait.
            let _ = receiver.changed().await;
        }
    }

    fn finish(&self, expired: bool) {
        let (report, pending) = {
            let mut state = self.lock();
            let Some(report) = state.admission.finish(expired) else {
                return;
            };
            (report, std::mem::take(&mut state.permits))
        };
        for token in pending.into_values() {
            token.cancel("runtime close deadline reached");
        }
        self.publish(report);
    }

    fn publish(&self, mut report: CloseReport) {
        report.components = self.installed.close();
        self.closed.send_replace(Some(report));
    }
}

fn closed() -> Error {
    Error::Cancelled {
        reason: "runtime is not accepting operations".into(),
    }
}

/// A single admitted operation, released on every terminal path.
pub(crate) struct Permit {
    gate: Arc<Gate>,
    id: u64,
    cancel: Cancel,
    observers: Option<Arc<Observers>>,
    observed: Option<Active>,
    run_id: Option<String>,
}

impl Permit {
    /// Return the cancellation token owned by this operation.
    pub(crate) fn signal(&self) -> Cancel {
        self.cancel.clone()
    }

    /// Publish the opening event before invoking any model.
    pub(crate) fn start_run(&mut self, input: &RunInput) {
        self.run_id = Some(input.run_id.clone());
        self.observed = self
            .observers
            .take()
            .and_then(|sinks| sinks.run(input, &self.gate.lost));
    }

    /// Observe the dispatch without changing the host work queue.
    pub(crate) fn dispatch(&mut self, packet: &Packet) {
        if let Some(active) = &mut self.observed {
            active.dispatch(packet, &self.gate.lost);
        }
    }

    /// Observe the terminal receipts before the turn resumes.
    pub(crate) fn complete(&mut self, receipts: &Receipts) {
        if let Some(active) = &mut self.observed {
            active.complete(receipts, &self.gate.lost);
        }
    }

    /// Account for this operation once and publish the final event.
    pub(crate) fn finish_run(mut self, report: Option<&Report>, status: RunStatus, clock: &dyn Clock) {
        let current = report.filter(|report| self.run_id.as_ref() == Some(&report.run_id));
        if let Some(report) = current {
            self.gate.record(report);
        }
        if let Some(active) = self.observed.take() {
            active.run(clock, (status, current), &self.gate.lost);
        }
    }

    /// Publish the opening event before entering the embedding driver.
    pub(super) fn start_embedding(&mut self) {
        self.observed = self.observers.take().and_then(|sinks| sinks.embedding(&self.gate.lost));
    }

    /// Publish the sanitized result of the entire batch.
    pub(super) fn finish_embedding(mut self, result: &Result<EmbeddingMany, EmbeddingError>) {
        let Some(active) = self.observed.take() else { return };
        let outcome = match result {
            Ok(value) => {
                let usage = &value.usage;
                let tokens = usage.tokens.as_ref();
                (
                    RunStatus::Success,
                    Some(EmbeddingSummary {
                        input_tokens: tokens.and_then(|u| u.input_tokens),
                        total_tokens: tokens.and_then(|u| u.total_tokens),
                        provider_attempts: usage.provider_attempts,
                        batches: usage.batches,
                    }),
                )
            }
            Err(EmbeddingError::Cancelled(_)) => (RunStatus::Aborted, None),
            Err(_) => (RunStatus::Error, None),
        };
        active.embedding(outcome, &self.gate.lost);
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        if self.run_id.is_none()
            && let Some(active) = self.observed.take()
        {
            active.embedding((RunStatus::Aborted, None), &self.gate.lost);
        }
        let wake = {
            let mut state = self.gate.lock();
            state.permits.remove(&self.id);
            state.admission.release()
        };
        if wake {
            self.gate.drained.notify_one();
        }
    }
}
