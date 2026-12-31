//! Classify cancellation before the host touches a running effect.
use super::{Error, LinkId, Member, Team, TeamOptions};
use crate::run_engine::agent::Cancel;
use crate::team::teardown::{self, Drain, Stop};
use std::time::Duration;

pub(super) struct Limits {
    name: String,
    dispose_ms: u64,
    close_ms: u64,
}

pub(in crate::run_engine::session::team_sessions) fn checked(input: Option<u32>) -> Result<u64, Error> {
    let Some(ms) = input else {
        return Ok(u64::from(teardown::DEFAULT_MS));
    };
    if !crate::leaf::valid_timeout(f64::from(ms), false) {
        return Err(Error::config(crate::leaf::TIMEOUT_ERROR));
    }
    Ok(u64::from(ms))
}

impl Limits {
    pub(super) fn new(name: &str, options: &TeamOptions, worker: Option<u32>) -> Result<Self, Error> {
        checked(worker)?;
        checked(options.spawn_timeout_ms)?;
        Ok(Self {
            name: name.to_owned(),
            dispose_ms: checked(options.dispose_timeout_ms)?,
            close_ms: checked(Some(
                options
                    .close_timeout_ms
                    .unwrap_or(super::DEFAULT_WORKER_CLOSE_TIMEOUT_MS),
            ))?,
        })
    }
}

/// An owned worker stops at its close boundary. Cancellation and disposal report timeouts instead.
pub struct CleanupDeadline {
    ms: u64,
    diagnostic: Option<(Drain, String)>,
}

impl CleanupDeadline {
    pub(in crate::run_engine::session::team_sessions) fn member(name: &str, ms: u64) -> Self {
        Self {
            ms,
            diagnostic: Some((Drain::Member, name.to_owned())),
        }
    }
    pub(in crate::run_engine::session::team_sessions) fn team(name: &str, ms: u64) -> Self {
        Self {
            ms,
            diagnostic: Some((Drain::Team, name.to_owned())),
        }
    }

    /// Time left when work is signalled, 30 seconds by default.
    pub fn duration(&self) -> Duration {
        Duration::from_millis(self.ms)
    }

    /// Wait for every transport under one deadline. Only unresolved addresses are reported.
    pub async fn drain(self, pending: Vec<(String, Cancel)>, elapsed: impl Future<Output = ()>) -> Result<(), Error> {
        let work = async {
            for (_, settled) in &pending {
                settled.cancelled().await;
            }
        };
        if teardown::settle(work, elapsed).await.is_ok() {
            return Ok(());
        }
        let states = pending
            .iter()
            .map(|(name, signal)| (name.as_str(), signal.reason().is_some()));
        self.expired(teardown::TeamClose::stalled(states))
    }

    fn expired(self, members: Vec<String>) -> Result<(), Error> {
        if let Some((kind, name)) = self.diagnostic {
            return Err(Error::TeamTimeout {
                code: kind.code().into(),
                message: kind.message(&name, self.ms),
                members,
            });
        }
        Ok(())
    }

    /// Bound a host operation. A worker slot can be released on expiry even without a receipt.
    pub async fn wait<F: Future>(self, work: F, elapsed: impl Future<Output = ()>) -> Result<Option<F::Output>, Error> {
        match teardown::settle(work, elapsed).await {
            Ok(output) => Ok(Some(output)),
            Err(()) => self.expired(Vec::new()).map(|()| None),
        }
    }
}

/// Work affected by explicit member cancellation. An admitted worker task is independent of message delivery.
pub enum MemberCancellation {
    /// There is no message work to cancel.
    Idle,
    /// Interrupt an owned run and keep the member attached.
    Local(Member),
    /// Signal every outstanding send to this one link.
    Linked(LinkId, CleanupDeadline),
}

impl Team {
    /// Report a transport failure even after local members have finished. Cleanup always runs first.
    pub fn disposal_result(transport: Result<(), Error>, members: Result<(), Error>) -> Result<(), Error> {
        teardown::outcome(true, || transport, members)
    }

    /// Reject new attachments once disposal has begun, including after a failed transport drain.
    pub fn check_attachment(&self, disposed: bool) -> Result<(), Error> {
        if disposed {
            let (start, end) = teardown::DISPOSED;
            return Err(Error::config(format!("{start}{}{end}", self.cleanup.name)));
        }
        Ok(())
    }

    /// Select an existing member by its current address. A detached address never cancels its former owner.
    pub fn cancellation(&self, name: &str) -> Result<MemberCancellation, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("team unavailable"))?;
        if let Some(link) = owner.link_named(name) {
            let deadline = CleanupDeadline::member(name, self.cleanup.dispose_ms);
            return Ok(MemberCancellation::Linked(link, deadline));
        }
        let member = self
            .member(name)
            .ok_or_else(|| Error::config(teardown::missing(name)))?;
        let owned = member == Member::lead() || owner.answers_message(member.0);
        Ok(match teardown::stop(false, owned) {
            Stop::Keep => MemberCancellation::Idle,
            Stop::Interrupt | Stop::Close => MemberCancellation::Local(member),
        })
    }

    /// Default reason supplied to local and linked members when the caller gives no reason.
    pub fn cancellation_reason() -> &'static str {
        teardown::CANCEL
    }

    /// Bound cancellation of an owned worker. Expiry frees the slot.
    pub fn worker_deadline(&self) -> CleanupDeadline {
        CleanupDeadline {
            ms: self.cleanup.close_ms,
            diagnostic: None,
        }
    }

    /// One shared transport disposal bound, independent of the number of outstanding sends.
    pub fn disposal_deadline(&self) -> CleanupDeadline {
        CleanupDeadline::team(&self.cleanup.name, self.cleanup.dispose_ms)
    }
}
