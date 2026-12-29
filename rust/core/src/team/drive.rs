//! Leases and competing receipts for a worker drive. The host owns pending
//! promises. Only the coordinator can grant or replace a reply slot.
use serde::{Deserialize, Serialize};

pub(crate) const UNAVAILABLE: &str = "Member is unavailable or already has a run command";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
/// A competing wake request.
pub(crate) enum Source {
    Timer,
    Interrupt,
    Abort,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
/// The reply already in the queue.
pub(crate) enum Pending {
    WaitTimer,
    #[serde(other)]
    Completion,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
/// Live team port facts for a single decision.
pub(crate) enum Request {
    Port {
        attached: bool,
    },
    Send {
        attached: bool,
    },
    Redirect {
        attached: bool,
    },
    Free {
        pending: usize,
        busy: bool,
    },
    Remove {
        pending: bool,
        busy: bool,
    },
    Claim {
        source: Source,
        aborted: bool,
        pending: Option<Pending>,
    },
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
/// The permitted drive operation or a refusal.
pub(crate) enum Action {
    Proceed,
    Keep,
    Abort,
    Timer,
    Interrupt,
    Release(Lease),
    Error(&'static str),
}

impl Request {
    /// Decide whether this command can take the reply slot.
    pub(crate) fn resolve(self) -> Action {
        match self {
            Self::Claim {
                source,
                aborted,
                pending,
            } => source.claim(aborted, pending),
            Self::Port { attached: false } => Action::Error("Unknown team member"),
            Self::Send { attached: false } => Action::Error(UNAVAILABLE),
            Self::Redirect { attached: false } => Action::Keep,
            Self::Free { pending, busy } if busy || pending != 0 => Action::Error("Team has pending work"),
            Self::Free { .. } => Action::Release(Lease::released()),
            Self::Remove { pending, busy } if busy || pending => Action::Error("Member has pending work"),
            _ => Action::Proceed,
        }
    }
}

impl Source {
    // A real completion owns the reply slot. Steering and abort can displace
    // a queued timer but cannot take the slot back from a completion.
    fn claim(self, aborted: bool, pending: Option<Pending>) -> Action {
        match (self, pending) {
            (Self::Timer, None) => Action::Timer,
            (Self::Abort, None | Some(Pending::WaitTimer)) => Action::Abort,
            (Self::Interrupt, None | Some(Pending::WaitTimer)) if !aborted => Action::Interrupt,
            _ => Action::Keep,
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
/// Access to the lead and member transports.
pub(crate) struct Lease {
    access: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'static str>,
    enqueue: Gate,
    free: &'static str,
    lookup: bool,
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Gate {
    Accept,
    Reject { message: &'static str },
}

impl Lease {
    /// Initial access for an attached team.
    pub(crate) fn active() -> Self {
        Self {
            access: "allow",
            message: None,
            enqueue: Gate::Accept,
            free: "release",
            lookup: true,
        }
    }

    /// Only the lead may still be accessed.
    pub(crate) fn detached() -> Self {
        Self {
            access: "lead",
            free: "ignore",
            ..Self::active()
        }
    }

    /// All capabilities have been revoked.
    pub(crate) fn released() -> Self {
        Self {
            access: "reject",
            message: Some("Team session ports closed"),
            enqueue: Gate::Reject { message: UNAVAILABLE },
            free: "ignore",
            lookup: false,
        }
    }
}

/// Validate an incoming generation before replacing an existing worker.
#[cfg(any(test, feature = "js-glue"))]
pub(crate) fn register(previous: u32, generation: u32) -> Result<(), &'static str> {
    // A worker that answers a late message can reuse its generation.
    if previous > generation {
        return Err("Stale member capability");
    }
    Ok(())
}

/// A member effect starts once and only while its scope is active.
#[cfg(any(test, feature = "js-glue"))]
pub(crate) fn ready(attached: bool, started: bool, aborted: bool) -> Result<bool, &'static str> {
    if !attached || started {
        return Err("Unknown or started Rust member effect");
    }
    Ok(!aborted)
}

#[cfg(test)]
mod tests {
    use super::{Action, Pending, Request, Source, ready, register};

    #[test]
    fn parked_completion_owns_the_slot() {
        for source in [Source::Timer, Source::Interrupt, Source::Abort] {
            assert_eq!(source.claim(false, Some(Pending::Completion)), Action::Keep);
        }
        assert_eq!(
            Source::Interrupt.claim(false, Some(Pending::WaitTimer)),
            Action::Interrupt
        );
        assert_eq!(Source::Abort.claim(true, Some(Pending::WaitTimer)), Action::Abort);
        assert_eq!(Source::Timer.claim(false, Some(Pending::WaitTimer)), Action::Keep);
        assert_eq!(Source::Interrupt.claim(true, None), Action::Keep);
    }

    #[test]
    fn stale_and_cancelled_generations_do_not_start() {
        assert!(register(2, 1).is_err());
        assert!(register(2, 2).is_ok());
        assert_eq!(ready(true, false, true), Ok(false));
        assert!(ready(false, false, false).is_err());
        assert!(ready(true, true, false).is_err());
    }

    #[test]
    fn a_pending_drive_keeps_its_lease() {
        let release = |pending, busy| Request::Free { pending, busy }.resolve();
        assert!(matches!(release(0, false), Action::Release(_)));
        for (pending, busy) in [(0, true), (1, false)] {
            assert_eq!(release(pending, busy), Action::Error("Team has pending work"));
        }
    }
}
