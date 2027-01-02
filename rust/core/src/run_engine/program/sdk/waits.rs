//! Registration belongs to one invocation. Deadlines and cancellation remain independent.
use crate::tool::waits::ProgramWaits;
use std::{
    collections::BTreeMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, Weak},
};

type Listener = Arc<dyn Fn(bool) + Send + Sync>;

#[derive(Default)]
struct State {
    waits: ProgramWaits,
    pending: Option<u32>,
    listeners: BTreeMap<u32, Listener>,
}

/// Notifications from a single program port. Initially active with no listeners.
#[derive(Clone, Default)]
pub struct ProgramWaitEvents(Arc<Mutex<State>>);

/// Drop this handle to stop receiving wait transitions. It does not retain the executor.
#[must_use]
pub struct WaitSubscription {
    owner: Weak<Mutex<State>>,
    id: u32,
}

impl Drop for WaitSubscription {
    fn drop(&mut self) {
        let Some(owner) = self.owner.upgrade() else { return };
        let mut state = owner.lock().unwrap_or_else(|e| e.into_inner());
        state.waits.unsubscribe(self.id);
        let old = state.listeners.remove(&self.id);
        drop(state);
        drop(old);
    }
}

fn notify(listener: &Listener, waiting: bool) {
    let _ignored = catch_unwind(AssertUnwindSafe(|| listener(waiting)));
}

impl State {
    fn update(&mut self, waiting: bool) -> bool {
        match (waiting, self.pending) {
            (true, None) => {
                let ticket = self.waits.begin();
                self.pending = Some(ticket.id);
                ticket.notify
            }
            (false, Some(id)) => {
                self.pending = None;
                self.waits.release(id)
            }
            _ => false,
        }
    }
}

impl ProgramWaitEvents {
    pub(super) fn listen(&self, listener: impl Fn(bool) + Send + Sync + 'static) -> WaitSubscription {
        let listener: Listener = Arc::new(listener);
        let ticket = {
            let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
            let ticket = state.waits.register(0);
            state.listeners.insert(ticket.id, listener.clone());
            ticket
        };
        if ticket.notify {
            notify(&listener, true)
        }
        WaitSubscription {
            owner: Arc::downgrade(&self.0),
            id: ticket.id,
        }
    }

    /// Report the child's current wait state. Repeated reports do not notify twice.
    pub fn update(&self, waiting: bool) {
        if !self.0.lock().unwrap_or_else(|e| e.into_inner()).update(waiting) {
            return;
        }
        let mut id = 0;
        loop {
            let callback = {
                let state = self.0.lock().unwrap_or_else(|e| e.into_inner());
                id = state.waits.next_subscriber(id);
                state.listeners.get(&id).cloned()
            };
            let Some(callback) = callback else { return };
            notify(&callback, waiting);
        }
    }
}
