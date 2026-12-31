//! Decisions about the ownership and settlement of outstanding team work.
use futures_util::future::{Either, select};

pub(crate) const DEFAULT_MS: u64 = 30_000;
pub(crate) const CANCEL: &str = "A2A member work cancelled";
#[cfg(feature = "js-glue")]
pub(crate) const CLOSE: &str = "managed worker closed";

pub(crate) fn missing(name: &str) -> String {
    format!("unknown A2A member '{name}'")
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Drain {
    Member,
    Team,
}

impl Drain {
    pub(crate) const fn code(self) -> &'static str {
        match self {
            Self::Member => "TEAM_CANCELLATION_TIMEOUT",
            Self::Team => "TEAM_DISPOSE_TIMEOUT",
        }
    }

    pub(crate) const fn parts(self) -> (&'static str, &'static str) {
        match self {
            Self::Member => ("A2A member '", "' did not cancel within "),
            Self::Team => ("A2A team '", "' did not dispose within "),
        }
    }

    pub(crate) fn message(self, name: &str, timeout: u64) -> String {
        let (subject, verb) = self.parts();
        format!("{subject}{name}{verb}{timeout}ms")
    }
}

/// The operation has priority when it and the timer are ready together.
pub(crate) async fn settle<O: Future, D: Future>(operation: O, deadline: D) -> Result<O::Output, D::Output> {
    match select(std::pin::pin!(operation), std::pin::pin!(deadline)).await {
        Either::Left((value, _)) => Ok(value),
        Either::Right((elapsed, _)) => Err(elapsed),
    }
}

/// The host may own an additional lifecycle effect between interruption and settlement.
#[derive(Default)]
pub struct WorkerClose {
    phase: Phase,
}

#[derive(Default)]
enum Phase {
    #[default]
    Begin,
    Stopping,
    Detached,
    Done,
}

/// One ordered operation. An error terminates the sequence.
pub enum WorkerStep {
    /// Reserve the member first, then interrupt any producer.
    Cancel,
    /// Detach before awaiting the host's end hook.
    EndLifecycle,
    /// Publish closure and release dependencies. Retain until removal when an external host owns the member.
    Settle { retain: bool },
}

impl WorkerClose {
    /// Advance a resident session. With no external lifecycle the engine detaches at settlement.
    pub fn advance(&mut self) -> Option<WorkerStep> {
        let Ok(step) = self.next(false, || Ok::<_, std::convert::Infallible>(false), || Ok(false));
        step
    }

    pub(crate) fn next<E>(
        &mut self,
        lifecycle: bool,
        terminal: impl FnOnce() -> Result<bool, E>,
        external: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Option<WorkerStep>, E> {
        let step = match std::mem::replace(&mut self.phase, Phase::Done) {
            Phase::Done => return Ok(None),
            Phase::Begin => {
                self.phase = Phase::Stopping;
                WorkerStep::Cancel
            }
            _ if terminal()? => return Ok(None),
            Phase::Stopping if lifecycle => {
                self.phase = Phase::Detached;
                WorkerStep::EndLifecycle
            }
            _ => WorkerStep::Settle { retain: external()? },
        };
        Ok(Some(step))
    }
}

#[derive(PartialEq, Eq)]
pub(crate) enum Stop {
    Close,
    Interrupt,
    Keep,
}

/// Explicit cancellation affects message work. Only closure also stops a worker's original task.
pub(crate) fn stop(closing: bool, from_message: bool) -> Stop {
    match (closing, from_message) {
        (true, _) => Stop::Close,
        (_, true) => Stop::Interrupt,
        _ => Stop::Keep,
    }
}

#[cfg(feature = "js-glue")]
pub(crate) enum Close {
    Local,
    Host,
    Both,
    Surface,
}

#[cfg(feature = "js-glue")]
impl Close {
    /// Until a name is published the host has no worker to cancel.
    pub(crate) fn plan<E>(
        named: bool,
        mut external: impl FnMut() -> Result<bool, E>,
        wake: impl FnOnce() -> Result<bool, E>,
    ) -> Result<Self, E> {
        Ok(if !named {
            Self::Local
        } else if external()? && wake()? {
            Self::Host
        } else if external()? {
            Self::Both
        } else {
            Self::Surface
        })
    }
}

#[cfg(feature = "js-glue")]
pub(crate) fn should_remove<E>(external: bool, terminal: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(external && !terminal()?)
}

#[cfg(feature = "js-glue")]
pub(crate) fn progress_listener(enabled: bool, active: bool) -> bool {
    enabled && active
}

/// Ordered shutdown of a team. A caller-owned lead may continue its unrelated run.
#[derive(Clone, Copy)]
pub struct TeamClose {
    owns_lead: bool,
    end_members: bool,
}

/// Outstanding work is signalled before any drain is awaited.
pub enum TeamStep {
    /// Interrupt the lead's team-owned work.
    Lead,
    /// Stop outstanding sends and collect their settlement handles.
    Transport,
    /// Stop local workers and run their teardown hooks if supplied.
    Workers {
        /// A lifecycle or factory installed resources that need release.
        end_members: bool,
    },
}

impl TeamClose {
    #[cfg(feature = "js-glue")]
    pub(crate) fn plan<E>(
        joining: bool,
        waking: impl FnOnce() -> Result<bool, E>,
        resumed: impl FnOnce() -> Result<bool, E>,
        end_members: bool,
    ) -> Result<Self, E> {
        Ok(Self {
            owns_lead: joining || waking()? || resumed()?,
            end_members,
        })
    }

    /// Reserve a private lead and all attached sessions. A resident lead belongs to the team.
    pub fn resident(resources: bool) -> Self {
        Self {
            owns_lead: true,
            end_members: resources,
        }
    }

    /// No pending operation can hold up disposal in this case.
    pub fn immediate(self, transport: bool, running: bool) -> bool {
        !transport && !running && !self.end_members
    }

    /// Issue cancellation in order without waiting between steps.
    pub fn steps(self) -> impl Iterator<Item = TeamStep> {
        self.owns_lead.then_some(TeamStep::Lead).into_iter().chain([
            TeamStep::Transport,
            TeamStep::Workers {
                end_members: self.end_members,
            },
        ])
    }

    pub(crate) fn stalled<'a>(members: impl Iterator<Item = (&'a str, bool)>) -> Vec<String> {
        let mut names = Vec::new();
        for (name, stopped) in members {
            if !stopped && !names.iter().any(|one| one == name) {
                names.push(name.to_owned());
            }
        }
        names
    }
}

pub(crate) const PROPAGATE: &str = "transport";

/// A rejected transport owns the public failure. Rejected teardown hooks cannot replace its error.
pub(crate) fn outcome<E>(
    propagate: bool,
    transport: impl FnOnce() -> Result<(), E>,
    cleanup: Result<(), E>,
) -> Result<(), E> {
    if propagate {
        transport()?;
    }
    cleanup
}

#[cfg(feature = "js-glue")]
pub(crate) enum LeadEnd {
    Detached,
    Close,
    WaitForIdle,
}

#[cfg(feature = "js-glue")]
impl LeadEnd {
    pub(crate) fn plan<E>(registry: bool, active: impl FnOnce() -> Result<bool, E>) -> Result<Self, E> {
        Ok(if !registry {
            Self::Detached
        } else if active()? {
            Self::WaitForIdle
        } else {
            Self::Close
        })
    }
}

#[cfg(feature = "js-glue")]
pub(crate) enum Cleanup {
    Host,
    Pending,
    Clear,
}

#[cfg(feature = "js-glue")]
impl Cleanup {
    pub(crate) fn handle(shared: bool, pending: bool) -> Self {
        match (shared, pending) {
            (true, _) => Self::Host,
            (_, true) => Self::Pending,
            _ => Self::Clear,
        }
    }
}

pub(crate) const DISPOSED: (&str, &str) = ("A2A team '", "' is disposed");

#[cfg(feature = "js-glue")]
pub(crate) fn needs_timer<E>(remote: bool, has_wakes: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(remote || has_wakes()?)
}

#[cfg(feature = "js-glue")]
pub(crate) fn remote_idle<E>(same: bool, empty: impl FnOnce() -> Result<bool, E>) -> Result<bool, E> {
    Ok(same && empty()?)
}

#[cfg(feature = "js-glue")]
pub(crate) enum GroupStep {
    Cancel,
    End,
}

#[cfg(feature = "js-glue")]
pub(crate) enum MemberEnd {
    EndLifecycle,
    Keep(&'static str),
}

#[cfg(feature = "js-glue")]
impl TeamClose {
    /// Fail the cancellation immediately on rejection. Hook failures during teardown are isolated.
    pub(crate) fn group() -> [(GroupStep, &'static str); 2] {
        [(GroupStep::Cancel, "all"), (GroupStep::End, "allSettled")]
    }

    /// Deliver cancellation only for members whose setup reached the external host.
    pub(crate) fn notify<'a, I: 'a, T, E>(
        external: bool,
        members: &'a [I],
        mut prepared: impl FnMut(&'a I) -> Result<bool, E>,
        mut send: impl FnMut(&'a I) -> Result<T, E>,
    ) -> Result<Vec<T>, E> {
        let mut pending = Vec::new();
        if !external {
            return Ok(pending);
        }
        for member in members {
            if prepared(member)? {
                pending.push(send(member)?);
            }
        }
        Ok(pending)
    }

    /// Only an explicit transfer of a session preserves a row after disposal.
    /// A transport detach during normal closure does not transfer ownership.
    pub(crate) fn member(transferred: bool) -> MemberEnd {
        if transferred {
            MemberEnd::Keep("closed")
        } else {
            MemberEnd::EndLifecycle
        }
    }
}
