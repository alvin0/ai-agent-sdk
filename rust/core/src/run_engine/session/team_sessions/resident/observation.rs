//! Public projections of the same timeline used to observe a managed team.
pub use super::super::timeline::{
    ActivationSource, NoticeRoute, OperationStatus, RunUsageReport, SpawnRejection, TeamActivation, TeamMemberSnapshot,
    TeamMemberStatus, TeamRole, TeamSettlementStatus, TeamSettlementUsage, TeamSnapshot, TeamTimelineData,
    TeamTimelineEvent, UsageCoverage, YieldReason,
};
use super::{Error, Moment, Team};
mod runtime;
pub use runtime::{RuntimeAgentTeamEvent, TeamOperationFailure};

pub use super::super::coordinator::wake_deadlines::{WakeClock, WakeTimer};

/// Result of a member timer. Dropped and superseded clocks never interrupt another run.
pub enum WakeExpiry {
    /// No further host work.
    Done,
    /// Notify the application that a pending wake ended.
    Notify(Box<AgentTeamEvent>),
    /// Cancel the active follow-up task.
    Interrupt(super::Member),
}
impl Team {
    /// Take queued mailbox timers. No timers are created without an operation limit.
    pub fn take_wake_timers(&mut self) -> Vec<WakeTimer> {
        self.state
            .0
            .managed
            .as_mut()
            .map(|owner| owner.take_timers())
            .unwrap_or_default()
    }

    /// Report a fired clock. A stale receipt produces no event.
    pub fn wake_elapsed(&mut self, clock: WakeClock, now: Moment) -> Result<(WakeExpiry, super::Batch), Error> {
        use super::super::coordinator::wake_deadlines::Expiry;
        let stamp = now.into();
        let action = match self.state.0.elapsed(clock, &stamp)? {
            Expiry::Wake(name) => WakeExpiry::Notify(Box::new(AgentTeamEvent::MemberRunCancelled(name))),
            Expiry::Interrupt(id) => WakeExpiry::Interrupt(self.current(id)),
            Expiry::Done => WakeExpiry::Done,
        };
        let mut batch = self.finish(super::batch::Output::default(), Vec::new())?;
        self.join_lead(&mut batch, &stamp, false)?;
        Ok((action, batch))
    }

    /// Snapshot members and aggregate usage at the supplied instant. No observation is enabled by default.
    pub fn snapshot(&self, now: Moment) -> Result<TeamSnapshot, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.peer_snapshot(&now.into())?)
    }

    /// Enable delivery to a timeline subscriber. Turning it off discards unclaimed events.
    pub fn observe(&mut self, enabled: bool) {
        if let Some(owner) = &mut self.state.0.managed {
            owner.timeline.listen(enabled);
        }
    }
}

pub use super::super::{
    coordinator::progress_delivery::{ProgressEffect, ProgressReceipt, TeamProgressState},
    progress::{
        Limits as TeamProgressOptions, ScheduleId as TeamProgressSchedule, Stop as TeamProgressStopReason,
        Ticket as TeamProgressTicket,
        projection::{TeamProgressEvent, TeamProgressMember, TeamProgressPhase},
    },
};

/// Explicit host stop reasons. The other outcomes are chosen by the scheduler.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TeamProgressHostStopReason {
    /// Stopped by the application. This is the default.
    #[default]
    Host,
    /// The lead finished.
    RunEnded,
    /// The run was cancelled.
    Aborted,
}

impl From<TeamProgressHostStopReason> for TeamProgressStopReason {
    fn from(reason: TeamProgressHostStopReason) -> Self {
        match reason {
            TeamProgressHostStopReason::Host => Self::Host,
            TeamProgressHostStopReason::RunEnded => Self::RunEnded,
            TeamProgressHostStopReason::Aborted => Self::Aborted,
        }
    }
}

impl Team {
    /// Read progress without arming a new schedule.
    pub fn progress_updates(&self, now: Moment) -> Result<TeamProgressState, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.progress_state(&now.into()))
    }

    /// Take the pending timer and observer work. Empty until scheduling begins.
    pub fn take_progress(&mut self) -> Vec<ProgressEffect> {
        self.state
            .0
            .managed
            .as_mut()
            .map(|o| o.take_progress_effects())
            .unwrap_or_default()
    }

    /// Return a timer or observer receipt and check for new effects with [Self::take_progress].
    pub fn resume_progress(&mut self, receipt: ProgressReceipt, now: Moment) -> Result<(), Error> {
        let owner = self
            .state
            .0
            .managed
            .as_mut()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.process_progress(receipt, &now.into())?)
    }

    /// Reserve the result of a delegated worker until its event sink has drained.
    /// By default a run has no asynchronous sink and needs no receipt.
    pub fn observe_worker(&mut self, member: super::Member) -> Result<(), Error> {
        self.check(member)?;
        self.state.observe_run(member.0, None)?;
        Ok(())
    }

    /// Acknowledge the last event. Returns whether the worker handle is settled and
    /// the work released by this receipt, including any responses owed to the lead.
    pub fn worker_observed(&mut self, member: super::Member, now: Moment) -> Result<(bool, super::Batch), Error> {
        self.worker_delivery(member, now, false)
    }

    /// Acknowledge worker event delivery and report whether the worker deadline
    /// elapsed during callbacks. Use [Self::worker_observed] when there was no deadline.
    pub fn worker_delivery(
        &mut self,
        member: super::Member,
        now: Moment,
        expired: bool,
    ) -> Result<(bool, super::Batch), Error> {
        self.check(member)?;
        let stamp: crate::run_engine::session::Stamp = now.into();
        let code = expired.then(|| super::WORKER_TIMEOUT_CODE.to_owned());
        let ready = self.state.observe_run(member.0, Some((stamp.clone(), code)))?;
        let mut batch = self.finish(super::batch::Output::default(), ready)?;
        self.join_lead(&mut batch, &stamp, false)?;
        Ok((self.settled(member), batch))
    }

    pub(super) fn settled(&self, member: super::Member) -> bool {
        member == super::Member::lead()
            || !self
                .state
                .0
                .managed
                .as_ref()
                .is_some_and(|owner| owner.awaiting_wake(member.0))
    }

    /// The current address for a resident member.
    pub fn address(&self, member: super::Member) -> Option<&str> {
        self.entries.get(&member.0).map(|row| row.name.as_str())
    }
}
use super::{AgentMessageRecord, Member};
use crate::run_engine::agent::Response;
pub use crate::run_engine::session::managed_members::{AgentTeamMember, MemberStatus as AgentTeamMemberStatus};
use std::sync::Arc;

/// A control-plane publication for an application observing its team.
#[derive(Debug)]
#[non_exhaustive]
pub enum AgentTeamEvent {
    /// Ordered event from the coordinator.
    Timeline(Arc<TeamTimelineEvent>),
    /// Scheduled update or stop notification.
    Progress(TeamProgressEvent),
    /// A local member joined the team.
    MemberAttached(AgentTeamMember),
    /// A remote agent acquired a team address.
    MemberLinked(super::LinkedAgentMember),
    /// The target accepted an input.
    MessageAccepted(AgentMessageRecord),
    /// The team started an inbox run on behalf of this member.
    MemberRunStart(String),
    /// An inbox run returned a response.
    MemberRunEnd(String, Option<Box<Response>>),
    /// The team cancelled a member run.
    MemberRunCancelled(String),
    /// The member failed to return a response.
    MemberRunError(String, String),
    /// The team finished disposing its members.
    TeamDisposed(String),
}

/// Which observer receives a member's run events.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TeamObserver {
    /// Initial lead runs belong to the caller.
    Caller,
    /// The team is waking its lead.
    Agent,
    /// A delegated worker is running.
    Worker,
}

impl Team {
    /// Resolve observer ownership before dispatching the run.
    pub fn observer(&self, member: Member, prompt: bool) -> TeamObserver {
        if member != Member::lead() {
            if self
                .state
                .0
                .managed
                .as_ref()
                .is_some_and(|owner| owner.answers_message(member.0))
            {
                return TeamObserver::Agent;
            }
            return TeamObserver::Worker;
        }
        if prompt && self.join.wake.is_none() {
            return TeamObserver::Caller;
        }
        TeamObserver::Agent
    }

    /// Observe the control plane, including the initial lead attachment.
    pub fn observe_team(&mut self) {
        if let Some(owner) = &mut self.state.0.managed {
            owner.start_observer();
        }
    }

    /// Consume all publications in control-plane order, empty before observation.
    pub fn take_events(&mut self) -> Vec<AgentTeamEvent> {
        self.state
            .0
            .managed
            .as_mut()
            .map(|o| o.timeline_events())
            .unwrap_or_default()
    }
}

impl TeamObserver {
    /// Publish team-owned starts only.
    pub fn start(self, member: &str) -> Option<AgentTeamEvent> {
        (self == Self::Agent).then(|| AgentTeamEvent::MemberRunStart(member.into()))
    }

    /// Publish the answer, failure or cancellation of the team-owned wake.
    pub fn end(self, member: &str, result: &Result<Response, Error>) -> Option<AgentTeamEvent> {
        if self != Self::Agent {
            return None;
        }
        Some(match result {
            Ok(response) => {
                let Ok(failure) = crate::team::member_support::wake_error(response);
                match failure {
                    Some(message) => AgentTeamEvent::MemberRunError(member.into(), message),
                    None => AgentTeamEvent::MemberRunEnd(member.into(), Some(Box::new(response.clone()))),
                }
            }
            Err(Error::Cancelled { .. }) => AgentTeamEvent::MemberRunCancelled(member.into()),
            Err(error) => AgentTeamEvent::MemberRunError(member.into(), error.to_string()),
        })
    }
}

/// Default bound for each asynchronous observer delivery.
pub const DEFAULT_OBSERVER_MS: u32 = crate::team::defaults::OBSERVER_MS;

impl TeamObserver {
    /// A terminal worker can release its slot without losing events already queued
    /// for the observer. Active work still owes its cancellation notifications.
    pub const fn release_delivery(self, terminal: bool) -> bool {
        terminal && matches!(self, Self::Worker)
    }

    /// Disposal lets already pending end callbacks finish independently. Cancellation still
    /// owes any end callbacks that it starts, up to the per-event observer timeout.
    pub const fn detach_previous(self, disposing: bool) -> bool {
        disposing && matches!(self, Self::Worker)
    }

    /// Check that an explicit bound fits in a whole number of timer-safe milliseconds.
    pub fn timeout(value: Option<std::time::Duration>) -> Result<std::time::Duration, Error> {
        let timeout = value.unwrap_or_else(|| std::time::Duration::from_millis(u64::from(DEFAULT_OBSERVER_MS)));
        crate::run_engine::agent::Event::observer_timeout(Some(timeout))
    }
}
