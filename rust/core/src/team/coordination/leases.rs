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
pub enum Route {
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

    /// Apply an external hold without replacing a worker setup lease.
    pub fn pending<T, E>(
        self,
        clearing: bool,
        worker: impl FnOnce() -> Result<T, E>,
        held: impl FnOnce(&T) -> Result<bool, E>,
    ) -> Result<Pending<T>, E> {
        if let Self::Worker = self {
            let member = worker()?;
            if clearing {
                return Ok(Pending::Release(member));
            }
            if held(&member)? {
                return Ok(Pending::KeepSetup);
            }
        }
        Ok(Pending::Replace)
    }
}

/// Update to the pending handle for a member.
pub enum Pending<T> {
    /// An admission already owns this slot.
    KeepSetup,
    /// Release the current turn before clearing the hold.
    Release(T),
    /// Install the supplied handle or clear the hold.
    Replace,
}

/// What remains to do after checking a member's attachment.
pub enum Detach<T> {
    /// Return an ended lead to the caller for reuse.
    Reuse,
    /// Disable further calls to the live lead.
    DetachLead,
    /// The linked transport completed the operation.
    Unlinked,
    /// Give the caller ownership of this local worker.
    Transfer(T),
    /// No active attachment matched.
    NotAttached,
}

impl<T> Detach<T> {
    /// Release linked ownership first. Local lookup is skipped for a remote or lead session.
    pub fn plan<E>(
        lead: bool,
        terminal: bool,
        unlink: impl FnOnce() -> Result<bool, E>,
        local: impl FnOnce() -> Result<Option<T>, E>,
    ) -> Result<Self, E> {
        Ok(match (lead, terminal) {
            (true, true) => Self::Reuse,
            (true, false) => Self::DetachLead,
            _ if unlink()? => Self::Unlinked,
            _ => local()?.map_or(Self::NotAttached, Self::Transfer),
        })
    }
}

/// A join observes changes in the owner of a lease, not a count of settled promises.
pub struct Group<T> {
    active: Vec<T>,
}

impl<T> Group<T> {
    /// Record a handle in roster order. A missing lease invalidates the entire group.
    pub fn observe(&mut self, pending: Option<T>, work: Work) -> Result<(), MissingWorker> {
        let handle = pending.ok_or(MissingWorker)?;
        if work.busy() {
            self.active.push(handle);
        }
        Ok(())
    }

    /// Park on the next change only when neither member work nor mail can wake the caller.
    pub fn wait<E>(mut self, delivering: bool, change: impl FnOnce() -> Result<T, E>) -> Result<Vec<T>, E> {
        if self.active.is_empty() && !delivering {
            self.active.push(change()?);
        }
        Ok(self.active)
    }
}

impl<T> Default for Group<T> {
    fn default() -> Self {
        Self { active: Vec::new() }
    }
}

/// At least one worker lost its lease before the group could wait on it.
#[derive(Debug)]
pub struct MissingWorker;

/// Prefer a pending close to fresh work. Mail must settle before synthesis.
pub enum Quiet {
    /// Report a detached lead.
    Detached,
    /// Await the existing disposal task.
    Closing,
    /// Use the caller's implementation of idle.
    Public,
    /// Finish current work and recheck before synthesizing.
    Drain,
    /// Resume the lead join in the engine.
    Synthesize,
}

/// Snapshot for a quiet wait. Defaults to an attached lead with no outstanding work.
#[derive(Default)]
pub struct Join {
    /// The host detached the lead.
    pub detached: bool,
    /// Disposal is running.
    pub closing: bool,
    /// An external idle operation is installed.
    pub custom: bool,
    /// Work which must finish first.
    pub work: Work,
}

impl Join {
    /// Select one operation in precedence order.
    pub fn next(self) -> Quiet {
        if self.detached {
            Quiet::Detached
        } else if self.closing {
            Quiet::Closing
        } else if self.custom {
            Quiet::Public
        } else if self.work.busy() {
            Quiet::Drain
        } else {
            Quiet::Synthesize
        }
    }
}
