//! Program wait tickets and active-time deadlines.

use std::collections::{BTreeMap, BTreeSet};

/// Outstanding waits, listeners and pauseable wall timers. Empty by default.
#[derive(Default)]
pub struct ProgramWaits {
    counter: u32,
    waits: BTreeSet<u32>,
    subscribers: BTreeSet<u32>,
    timers: BTreeMap<u32, ProgramTimer>,
}

/// A registered waiter or listener and the notification due now.
pub struct Ticket {
    /// Opaque token, valid only on its original port.
    pub id: u32,
    /// Notify the host of the waiting state now.
    pub notify: bool,
}

impl Ticket {
    fn signed(self) -> f64 {
        let number = f64::from(self.id);
        if self.notify { number } else { -number }
    }
}

/// A timer operation issued when a human wait starts or ends.
pub enum TimerAction {
    /// Resume the timer after this many milliseconds.
    Arm(f64),
    /// Suspend the timer for the duration of the wait.
    Pause,
    /// The remaining budget expired before this wait.
    Expire,
    /// No timer is active.
    Ignore,
}

/// Remaining work time, excluding user and approval waits.
pub struct ProgramTimer {
    paused: bool,
    remaining: f64,
    started: f64,
}

impl ProgramWaits {
    fn next_id(&mut self) -> u32 {
        self.counter += 1;
        self.counter
    }

    /// A positive ticket marks the transition from running to waiting.
    pub fn start(&mut self) -> f64 {
        self.begin().signed()
    }

    /// Begin a wait. Notify the host only on the first outstanding wait.
    pub fn begin(&mut self) -> Ticket {
        let first = self.waits.is_empty();
        let id = self.next_id();
        self.waits.insert(id);
        Ticket { id, notify: first }
    }

    /// End one wait, returning true only for the last release.
    pub fn release(&mut self, id: u32) -> bool {
        self.waits.remove(&id) && self.waits.is_empty()
    }

    /// Add a new listener, or check the current status for a duplicate registration.
    pub fn subscribe(&mut self, id: u32) -> f64 {
        self.register(id).signed()
    }

    /// Register a listener. Zero requests a new ID.
    pub fn register(&mut self, id: u32) -> Ticket {
        let id = if id == 0 {
            let id = self.next_id();
            self.subscribers.insert(id);
            id
        } else {
            id
        };
        Ticket {
            id,
            notify: !self.waits.is_empty(),
        }
    }

    /// Remove a registered listener.
    pub fn unsubscribe(&mut self, id: u32) {
        self.subscribers.remove(&id);
    }

    /// Advance after invoking a callback, allowing synchronous reentrant changes.
    pub fn next_subscriber(&self, id: u32) -> u32 {
        use std::ops::Bound::{Excluded, Unbounded};
        self.subscribers
            .range((Excluded(id), Unbounded))
            .next()
            .copied()
            .unwrap_or_default()
    }

    /// Begin a wall timer with the supplied remaining milliseconds.
    pub fn timer(&mut self, remaining: f64, now: f64) -> u32 {
        let id = self.next_id();
        self.timers.insert(id, ProgramTimer::new(remaining, now));
        id
    }

    /// A nonnegative value rearms the timer, -1 cancels, -2 cancels and expires, and NaN leaves it alone.
    pub fn timer_event(&mut self, id: u32, waiting: bool, now: f64) -> f64 {
        match self.advance(id, waiting, now) {
            TimerAction::Arm(delay) => delay,
            TimerAction::Expire => -2.0,
            TimerAction::Pause => -1.0,
            TimerAction::Ignore => f64::NAN,
        }
    }

    /// Suspend, expire or rearm one timer on a transition.
    pub fn advance(&mut self, id: u32, waiting: bool, now: f64) -> TimerAction {
        self.timers
            .get_mut(&id)
            .map_or(TimerAction::Ignore, |timer| timer.transition(waiting, now))
    }

    /// Retire a timer, ignoring later transitions.
    pub fn drop_timer(&mut self, id: u32) {
        self.timers.remove(&id);
    }
}

impl ProgramTimer {
    /// Start measuring active work in milliseconds.
    pub fn new(remaining: f64, started: f64) -> Self {
        Self {
            remaining,
            started,
            paused: false,
        }
    }

    /// Apply the current state, skipping repeated observations from the same wait.
    pub fn observe(&mut self, waiting: bool, now: f64) -> TimerAction {
        if waiting == self.paused {
            return TimerAction::Ignore;
        }
        self.transition(waiting, now)
    }

    fn transition(&mut self, waiting: bool, now: f64) -> TimerAction {
        self.paused = waiting;
        if waiting {
            self.remaining -= now - self.started;
            return if self.remaining <= 0.0 {
                TimerAction::Expire
            } else {
                TimerAction::Pause
            };
        }
        if self.remaining > 0.0 {
            self.started = now;
            TimerAction::Arm(self.remaining.ceil())
        } else {
            TimerAction::Ignore
        }
    }
}

/// Change activity only when the active person changes.
pub fn activity_transition(direct: bool, current: bool, waiting: bool) -> Option<bool> {
    let next = direct || waiting;
    (next != current).then_some(next)
}
