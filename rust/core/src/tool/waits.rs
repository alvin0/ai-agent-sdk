//! Program wait tickets and active-time deadlines.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub struct ProgramWaits {
    counter: u32,
    waits: BTreeSet<u32>,
    subscribers: BTreeSet<u32>,
    timers: BTreeMap<u32, Timer>,
}

struct Timer {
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
        let first = self.waits.is_empty();
        let id = self.next_id();
        self.waits.insert(id);
        if first { f64::from(id) } else { -f64::from(id) }
    }

    pub fn release(&mut self, id: u32) -> bool {
        self.waits.remove(&id) && self.waits.is_empty()
    }

    /// Add a new listener, or check the current status for a duplicate registration.
    pub fn subscribe(&mut self, id: u32) -> f64 {
        let id = if id == 0 {
            let id = self.next_id();
            self.subscribers.insert(id);
            id
        } else {
            id
        };
        if self.waits.is_empty() {
            -f64::from(id)
        } else {
            f64::from(id)
        }
    }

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

    pub fn timer(&mut self, remaining: f64, now: f64) -> u32 {
        let id = self.next_id();
        self.timers.insert(
            id,
            Timer {
                remaining,
                started: now,
            },
        );
        id
    }

    /// A nonnegative value rearms the timer, -1 cancels, -2 cancels and expires, and NaN leaves it alone.
    pub fn timer_event(&mut self, id: u32, waiting: bool, now: f64) -> f64 {
        let Some(timer) = self.timers.get_mut(&id) else {
            return f64::NAN;
        };
        if waiting {
            timer.remaining -= now - timer.started;
            return if timer.remaining <= 0.0 { -2.0 } else { -1.0 };
        }
        if timer.remaining > 0.0 {
            timer.started = now;
            timer.remaining.ceil()
        } else {
            f64::NAN
        }
    }

    pub fn drop_timer(&mut self, id: u32) {
        self.timers.remove(&id);
    }
}

pub fn activity_transition(direct: bool, current: bool, waiting: bool) -> Option<bool> {
    let next = direct || waiting;
    (next != current).then_some(next)
}
