//! Read one generation at a time. The host owns the handles and signals changes.
use super::super::member_support;

/// Work owned by a member or a whole group at the instant the host polls.
#[derive(Default)]
pub struct Work {
    /// A member has an active turn. Defaults to false.
    pub running: bool,
    /// A worker factory still owns an admission slot. Defaults to false.
    pub preparing: bool,
    /// Delivery has started but has not settled yet. Defaults to false.
    pub delivering: bool,
}

impl Work {
    /// A pending setup and a live turn both hold a worker, even before its first token.
    pub fn busy(&self) -> bool {
        self.running || self.preparing || self.delivering
    }

    /// After awaiting work, recheck that the same generation is still current.
    pub fn idle(&self, caught_up: bool) -> bool {
        let Ok(idle) = member_support::idle::<std::convert::Infallible>(
            self.delivering,
            || Ok(self.running),
            || Ok(self.preparing),
            || Ok(caught_up),
        );
        idle
    }
}

/// The lead keeps its own session even when it also has a hosted handle.
pub(crate) enum Route {
    /// Use the lead session.
    Lead,
    /// Delegate to a linked transport.
    Hosted,
    /// Use the local worker lease.
    Worker,
}

impl Route {
    /// Resolve an address before idle, steering and cancellation.
    pub fn resolve(lead: bool, hosted: bool) -> Self {
        match (lead, hosted) {
            (true, _) => Self::Lead,
            (_, true) => Self::Hosted,
            _ => Self::Worker,
        }
    }
}

/// An admission owns the pending slot until the factory completes. An ordinary wake
/// must not replace it, even if more input arrived while the factory was running.
pub(crate) fn preserve_setup<E>(releasing: bool, held: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(!releasing && held()?)
}

/// Closing takes priority over starting a new join. Once delivery has begun it
/// must finish before the lead can decide if another model turn is needed.
pub(crate) enum Quiet {
    /// Join the existing disposal.
    Closing,
    /// Observe active turns, setups and deliveries until the next change.
    Drain,
    /// Resume the lead join in the coordinator.
    Synthesize,
}

impl Work {
    /// Select a source of progress for a group wait.
    pub(crate) fn quiet(&self, closing: bool) -> Quiet {
        if closing {
            Quiet::Closing
        } else if self.busy() {
            Quiet::Drain
        } else {
            Quiet::Synthesize
        }
    }
}
