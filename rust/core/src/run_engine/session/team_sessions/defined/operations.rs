//! Addressed commands on a connected team. Only wakes are owned by the team.
use super::super::{
    resident::{AgentMessage, AgentTeamMember, Delivery as Method, LinkedAgentMember},
    timeline::WakeReason,
};
use super::{
    AgentTeamEvent, Cancel, Connected, Delivery, Error, HostOutcome, MemberId, Moment, Response, Roster, Session,
    Stamp, Status, TeamObserver,
};
use crate::team;
use std::time::Duration;

impl Activity {
    /// Whether this event must wait until after the outcome is published.
    pub fn after_settlement(&self, event: &crate::run_engine::agent::Event) -> bool {
        Self::terminal(event)
    }
    /// Is this event delivered only after the answer has been recorded?
    pub fn terminal(event: &crate::run_engine::agent::Event) -> bool {
        event.kind() == team::member_support::TERMINAL
    }
}

/// One live name at the time the roster was read.
#[derive(Debug)]
pub enum AgentTeamAddress {
    /// A session attached to this team.
    Local(AgentTeamMember),
    /// An agent reached through a transport.
    Remote(LinkedAgentMember),
}

impl AgentTeamAddress {
    /// Delivery address, unique within the team.
    pub fn name(&self) -> &str {
        match self {
            Self::Local(m) => &m.name,
            Self::Remote(m) => &m.name,
        }
    }

    /// Role selected when the address was added. A linked agent is always a peer.
    pub fn role(&self) -> &'static str {
        match self {
            Self::Local(m) => m.role,
            Self::Remote(_) => "peer",
        }
    }

    /// Current activity, including a queued wake.
    pub fn status(&self) -> &'static str {
        match self {
            Self::Local(m) => m.status.label(),
            Self::Remote(m) => m.status,
        }
    }
}

/// A message receipt and any initial work it released.
pub enum MessageDispatch {
    /// Hand the message to the addressed port before publishing it.
    Local(Box<super::Injection>),
    /// Wait for the remote reply, under the operation deadline.
    Linked(super::super::resident::LinkedReservation),
}

/// Ownership and observation for a session invocation.
pub struct Activity {
    /// Member receiving the input.
    pub member: String,
    /// Direct runs report to their caller. Only wakes have a team event listener.
    pub observer: TeamObserver,
    /// Interrupted by member cancellation or team disposal.
    pub stop: Cancel,
    /// No team deadline on a direct turn.
    pub deadline: Option<Duration>,
}

impl Connected {
    /// Start or stop collecting team events. Off by default.
    pub fn listen(&mut self, enabled: bool) {
        self.listening = enabled;
        self.timeline.listen(enabled);
        if !enabled {
            self.events.clear();
        }
    }

    /// Take all currently observable events in order.
    pub fn take_events(&mut self) -> Vec<AgentTeamEvent> {
        let mut events = std::mem::take(&mut self.events);
        events.extend(self.timeline.drain(&self.id));
        events
    }

    pub(super) fn publish(&mut self, event: Option<AgentTeamEvent>) {
        if self.listening {
            self.events.extend(self.timeline.drain(&self.id));
            self.events.extend(event);
        }
    }

    /// Default cancellation cause for a disposal, shared by local and linked work.
    pub fn disposal_reason() -> &'static str {
        crate::team::teardown::DISPOSE
    }

    /// Announce the completion of disposal after all pending work or the deadline.
    pub fn disposed(&mut self) {
        self.disposal = team::membership::clear().collect();
        self.advance_disposal();
    }

    /// Resume after draining the notification queue. Returns true when listeners should be released.
    /// Calls with no outstanding disposal have no effect.
    pub fn advance_disposal(&mut self) -> bool {
        use team::membership::Clear;
        let mut release = false;
        while let Some(step) = self.disposal.pop_front() {
            match step {
                Clear::Roster => self.peers = Default::default(),
                Clear::Disposed => {
                    self.publish(Some(AgentTeamEvent::TeamDisposed(self.id.clone())));
                    break;
                }
                Clear::Mailbox => self.mailbox = Default::default(),
                Clear::Coordination => self.graph = Default::default(),
                Clear::Release => {
                    self.listen(false);
                    release = true;
                }
            }
        }
        release
    }

    /// Active addresses in registration order. Detached members are absent.
    pub fn members(&self) -> Result<Vec<AgentTeamAddress>, Error> {
        let local = self
            .members
            .values()
            .map(|m| Ok(AgentTeamAddress::Local(m.metadata().attachment())));
        local
            .chain(self.peers.all().map(|id| self.peer(id).map(AgentTeamAddress::Remote)))
            .collect()
    }

    pub(super) fn local_named(&self, name: &str) -> Result<u32, Error> {
        self.roster
            .require(name, true)
            .map_err(|prefix| Error::tool(format!("{prefix}{name}'")))
    }

    /// Queue an application message. A quiet delivery never starts the recipient.
    pub fn address(
        &mut self,
        (from, target): (&str, &str),
        message: AgentMessage,
        (method, now): (Method, Moment),
    ) -> Result<MessageDispatch, Error> {
        self.active()?;
        let sender = self.local_named(from)?;
        let delivery = match method {
            Method::Quiet => Delivery::Quiet,
            Method::Wake => Delivery::Wakeup,
        };
        let input = message.checked(self.max_message_bytes, 1)?;
        if let Some(id) = self.peers.link_named(target) {
            return self
                .remote(sender, (id, target), (input, delivery, now))
                .map(MessageDispatch::Linked);
        }
        self.send(sender, (target, input), (delivery, now))
            .map(MessageDispatch::Local)
    }

    /// Wake a local session. Already scheduled sessions consume the new request on their next turn.
    pub fn wake(&mut self, name: &str, reason: WakeReason, now: Moment) -> Result<Option<u32>, Error> {
        self.active()?;
        let slot = self.local_named(name)?;
        self.timeline.woken(MemberId(slot), reason);
        let limit = self.limits.operation_timeout_ms;
        Ok(self.member(slot)?.request(&now, limit).then_some(slot))
    }

    /// Whether all admitted work on this address has settled.
    pub fn idle(&self, name: &str) -> Result<bool, Error> {
        if let Some(id) = self.peers.link_named(name) {
            return Ok(!self.peers.busy(id));
        }
        Ok(self.local(self.lookup(name)?)?.idle())
    }

    /// Set a caller-owned result without changing the worker's conversation or triggering a wake.
    pub fn record_outcome(&mut self, name: &str, outcome: HostOutcome, now: Moment) -> Result<(), Error> {
        self.record_outcome_with_usage(name, (outcome, None), now)
    }

    /// Publish the result and any explicit run evidence in a single transition.
    /// With no report the last idle run supplies the bill.
    pub fn record_outcome_with_usage(
        &mut self,
        name: &str,
        (outcome, usage): (HostOutcome, Option<super::super::timeline::TeamSettlementUsage>),
        now: Moment,
    ) -> Result<(), Error> {
        self.active()?;
        let slot = self.local_named(name)?;
        let member = self.member(slot)?;
        let status = outcome.status();
        member.error = outcome.error().map(str::to_owned);
        member.outcome = Some(outcome);
        self.timeline.host_outcome(MemberId(slot), (status, usage), &now.into());
        Ok(())
    }

    /// Latest retained answer, absent until a run or external publication provides one.
    pub fn member_outcome(&self, name: &str) -> Result<Option<HostOutcome>, Error> {
        let slot = self.local_named(name)?;
        Ok(self.local(slot)?.outcome.as_ref().map(HostOutcome::detached))
    }

    /// Detach a local member only while its session and wake queue are idle.
    pub fn detach(&mut self, name: &str, now: Moment) -> Result<u32, Error> {
        self.detach_port(name, now, false)
    }

    /// Check the host's live running bit as well as any pending team-owned work.
    pub fn detach_port(&mut self, name: &str, now: Moment, running: bool) -> Result<u32, Error> {
        self.active()?;
        let slot = self.local_named(name)?;
        let member = self.local(slot)?;
        if !Roster::can_detach(running || member.running, || Ok::<_, Error>(member.wake.is_some()))? {
            return Err(Error::tool(format!("{}{name}'", Roster::BUSY)));
        }
        use crate::team::membership::{self, Departure};
        let stamp = now.into();
        for step in membership::detach(Some(MemberId(slot))) {
            match step {
                Departure::Remove => {
                    self.roster.remove(name, true, Some(slot));
                    self.members.remove(&slot);
                }
                Departure::Archive(member) => self.timeline.detach(member),
                Departure::Closed => self.timeline.member_closed(MemberId(slot), &stamp),
            }
        }
        Ok(slot)
    }

    /// Admit one direct turn or scheduled wake. A wake already covered by another run does nothing.
    pub fn start(&mut self, slot: u32, wake: bool) -> Result<Option<Activity>, Error> {
        Ok(match self.admission(slot, wake)? {
            super::Admission::Start(action) => Some(action),
            super::Admission::Pending | super::Admission::Covered | super::Admission::Answered => None,
        })
    }

    /// Settle the admitted run before notifying observers. Retain only a genuinely unanswered wake.
    pub fn settle(
        &mut self,
        slot: u32,
        answer: &Result<Response, Error>,
        (session, now): (Option<&Session>, Moment),
    ) -> Result<(), Error> {
        let unanswered = session.is_none_or(|s| s.state.has_unanswered_input());
        self.conclude(slot, Reply::Direct(answer), (unanswered, now))
    }

    /// Accept a session port's answer. Retain a full SDK response only for terminal event delivery.
    pub fn settle_port(
        &mut self,
        slot: u32,
        answer: Result<HostOutcome, Error>,
        end: (Option<Response>, Moment),
    ) -> Result<(), Error> {
        self.conclude(slot, Reply::Port(answer, end.0.map(Box::new)), (true, end.1))
    }

    fn conclude(&mut self, slot: u32, answer: Reply<'_>, (unanswered, now): (bool, Moment)) -> Result<(), Error> {
        let member = self.member(slot)?;
        member.running = false;
        let wake = member.through.take();
        if wake.is_some() {
            use crate::team::wake::Cancellation;
            let stopped = member.stopped() || matches!(answer.error(), Some(Error::Cancelled { .. }));
            if let Some(cancel) = Cancellation::resolve(stopped, answer.error().is_some()) {
                self.interrupt_queue(slot, cancel.clear_error);
                return Ok(());
            }
        }
        let record = member.consume(wake, !member.input.is_empty() || unanswered);
        if !record && !member.options.external {
            return Ok(());
        }
        let (outcome, response) = answer.into_parts();
        if !record {
            member.last = Some(outcome);
            return Ok(());
        }
        let failure = outcome.error().map(str::to_owned);
        let name = member.name.clone();
        member.error = failure.clone();
        member.outcome = Some(outcome);
        let status = if failure.is_some() {
            Status::Failed
        } else {
            Status::Completed
        };
        self.timeline
            .run_ended(MemberId(slot), (status, false), Some(&Stamp::from(now)));
        if wake.is_some() {
            self.publish(Some(match failure {
                Some(message) => AgentTeamEvent::MemberRunError(name, message),
                None => AgentTeamEvent::MemberRunEnd(name, response),
            }));
        }
        Ok(())
    }
}

enum Reply<'a> {
    Direct(&'a Result<Response, Error>),
    Port(Result<HostOutcome, Error>, Option<Box<Response>>),
}

impl Reply<'_> {
    fn error(&self) -> Option<&Error> {
        match self {
            Self::Direct(answer) => answer.as_ref().err(),
            Self::Port(answer, _) => answer.as_ref().err(),
        }
    }
    fn into_parts(self) -> (HostOutcome, Option<Box<Response>>) {
        match self {
            Self::Direct(answer) => (HostOutcome::from_response(answer), None),
            Self::Port(Ok(outcome), response) => (outcome, response),
            Self::Port(Err(error), _) => (HostOutcome::failed(error.to_string()), None),
        }
    }
}
