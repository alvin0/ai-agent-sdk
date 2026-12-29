//! No mutex guard or permit registration crosses a user callback.
use super::{CloseReport, Observers, RuntimeUsage};
use crate::{Cancel, Error, Report, core::composition::Admission};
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

pub(super) struct Gate {
    state: Mutex<State>,
    drained: Notify,
    closed: watch::Sender<Option<CloseReport>>,
}

impl Gate {
    pub(super) fn new(observers: Option<Arc<Observers>>) -> Self {
        Self {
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

    pub(super) fn check(&self) -> Result<(), Error> {
        if !self.lock().admission.accepting() {
            return Err(closed());
        }
        Ok(())
    }

    pub(super) fn acquire(&self) -> Result<Permit<'_>, Error> {
        let mut state = self.lock();
        let id = state.next.checked_add(1).ok_or_else(closed)?;
        if !state.admission.acquire() {
            return Err(closed());
        }
        state.next = id;
        let cancel = Cancel::new();
        state.permits.insert(id, cancel.clone());
        Ok(Permit {
            gate: self,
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
            self.closed.send_replace(Some(done));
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
            if let Some(done) = *receiver.borrow_and_update() {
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
        self.closed.send_replace(Some(report));
    }
}

fn closed() -> Error {
    Error::Cancelled {
        reason: "runtime is not accepting operations".into(),
    }
}

pub(super) struct Permit<'a> {
    gate: &'a Gate,
    id: u64,
    cancel: Cancel,
    pub(super) observers: Option<Arc<Observers>>,
}

impl Permit<'_> {
    pub(super) fn signal(&self) -> Cancel {
        self.cancel.clone()
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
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
