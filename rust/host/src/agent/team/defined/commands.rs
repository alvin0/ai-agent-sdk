//! Operations on a named team. Locks never span waits for observer or transport work.
use super::super::{
    AgentMemberOutcome, AgentMessage, AgentTeamAddress, Delivery, SendAgentMessageResult, SendMessageOptions,
    TeamWakeReason,
};
use super::{AgentTeam, AgentTeamSession, DefinedAgentTeamMember, Error, resident};
use crate::Cancel;

use crate::agent::team::WaitReservation;
impl AgentTeam {
    /// Reserve the caller's wait on all targets until the returned guard is dropped.
    /// Repeated reservations are independent. A cycle fails with `TEAM_WAIT_CYCLE`.
    /// This does not suspend the caller or start work on any member.
    pub fn begin_wait(
        &self,
        sender: &str,
        targets: impl IntoIterator<Item = impl Into<String>>,
    ) -> Result<WaitReservation, Error> {
        let targets = targets.into_iter().map(Into::into).collect::<Vec<_>>();
        self.0.shared.state().core.begin_wait(sender, &targets)
    }

    /// Stable team identifier supplied at creation.
    pub fn id(&self) -> &str {
        &self.0.shared.id
    }

    /// Limit on a framed message in bytes. Defaults to 65,536.
    pub fn message_byte_limit(&self) -> u32 {
        self.0.shared.state().core.message_byte_limit()
    }

    /// Open one member. Use [Self::define] to attach several sessions atomically.
    pub async fn attach(&self, member: DefinedAgentTeamMember) -> Result<AgentTeamSession, Error> {
        let group = self.define([member]).open().await?;
        let (name, _) = group
            .members
            .first()
            .ok_or(Error::Team(super::super::TeamError::Detached))?;
        group.session(name)
    }

    /// An owned snapshot of the attached local and remote addresses.
    pub async fn members(&self) -> Result<Vec<AgentTeamAddress>, Error> {
        self.0.shared.state().core.members()
    }

    /// Deliver quiet context. No wake is requested by default.
    pub async fn send_message(
        &self,
        from: &str,
        to: &str,
        message: impl Into<AgentMessage>,
    ) -> Result<SendAgentMessageResult, Error> {
        self.send_message_with_options(
            (from, to),
            message,
            SendMessageOptions {
                delivery: Delivery::Quiet,
                cancel: Cancel::new(),
            },
        )
        .await
    }

    /// Deliver an input requesting a response. Local receipt is independent of completion.
    pub async fn followup(
        &self,
        from: &str,
        to: &str,
        message: impl Into<AgentMessage>,
    ) -> Result<SendAgentMessageResult, Error> {
        let options = SendMessageOptions {
            delivery: Delivery::Wake,
            cancel: Cancel::new(),
        };
        self.send_message_with_options((from, to), message, options).await
    }

    /// Deliver a message with explicit delivery and caller cancellation.
    pub async fn send_message_with_options(
        &self,
        addresses: (&str, &str),
        message: impl Into<AgentMessage>,
        options: SendMessageOptions,
    ) -> Result<SendAgentMessageResult, Error> {
        let shared = &self.0.shared;
        if let Some(reason) = options.cancel.reason() {
            return Err(Error::Cancelled { reason: reason.into() });
        }
        let action = shared
            .state()
            .core
            .address(addresses, message.into(), (options.delivery, shared.now()))?;
        shared.publish();
        shared.changed.send_replace(());
        match action {
            resident::MessageDispatch::Linked(start) => shared.send(start, options.cancel).await,
            resident::MessageDispatch::Accepted(receipt, slot) => {
                if let Some(slot) = slot {
                    shared.wake(slot);
                }
                Ok(receipt)
            }
        }
    }

    /// Start a wake with the default host activation reason.
    pub async fn wake(&self, name: &str) -> Result<(), Error> {
        self.wake_with_reason(name, TeamWakeReason::Host).await
    }

    /// Run pending input and record an explicit activation cause.
    pub async fn wake_with_reason(&self, name: &str, reason: TeamWakeReason) -> Result<(), Error> {
        let shared = &self.0.shared;
        let next = shared.state().core.wake(name, reason, shared.now())?;
        if let Some(slot) = next {
            shared.wake(slot);
        }
        Ok(())
    }

    /// Wait for queued and running work. Dropping the wait does not cancel a member.
    pub async fn when_idle(&self, name: &str) -> Result<(), Error> {
        let shared = &self.0.shared;
        let mut changed = shared.changed.subscribe();
        while !shared.state().core.idle(name)? {
            let _ = changed.changed().await;
        }
        Ok(())
    }

    /// Cancel team-owned work on an address, bounded by the disposal timeout.
    pub async fn cancel(&self, name: &str) -> Result<(), Error> {
        self.cancel_with_reason(name, resident::Team::cancellation_reason())
            .await
    }

    /// Cancel with a reason for the interrupted operation. Caller-owned direct turns are unaffected.
    pub async fn cancel_with_reason(&self, name: &str, reason: &str) -> Result<(), Error> {
        let shared = &self.0.shared;
        let remote = shared.state().core.link_cancellation(name);
        if let Some((link, deadline)) = remote {
            let pending = shared
                .state()
                .links
                .stop(Some(link), reason)
                .into_iter()
                .map(|stop| (name.into(), stop))
                .collect();
            let timer = tokio::time::sleep(deadline.duration());
            return deadline.drain(pending, timer).await;
        }
        let deadline = shared.state().core.cancel(name, reason)?;
        shared.changed.send_replace(());
        if let Some((deadline, done)) = deadline {
            let timer = tokio::time::sleep(deadline.duration());
            deadline.wait(done.cancelled(), timer).await?;
        }
        Ok(())
    }

    /// Release an idle local address. Outstanding runs must finish or be cancelled first.
    pub async fn detach(&self, name: &str) -> Result<(), Error> {
        let shared = &self.0.shared;
        let port = {
            let mut state = shared.state();
            let slot = state.core.detach(name, shared.now())?;
            state.ports.remove(&slot)
        };
        drop(port);
        shared.publish();
        shared.changed.send_replace(());
        Ok(())
    }
}

impl AgentTeam {
    /// Read a local member's last result. Initially absent.
    pub async fn member_outcome(&self, name: &str) -> Result<Option<AgentMemberOutcome>, Error> {
        self.0.shared.state().core.member_outcome(name)
    }

    /// Publish an external result for a local member. No additional usage is assumed.
    pub async fn record_outcome(&self, name: &str, outcome: AgentMemberOutcome) -> Result<(), Error> {
        self.record_outcome_with_usage(name, outcome, None).await
    }

    /// Supply the external run id and usage for this result. Each run is reported once.
    /// Omit the bill to use the most recent idle run, as in [Self::record_outcome].
    pub async fn record_outcome_with_usage(
        &self,
        name: &str,
        outcome: AgentMemberOutcome,
        usage: impl Into<Option<super::super::TeamSettlementUsage>>,
    ) -> Result<(), Error> {
        let usage = usage.into();
        let shared = &self.0.shared;
        shared
            .state()
            .core
            .record_outcome_with_usage(name, (outcome, usage), shared.now())?;
        shared.publish();
        shared.changed.send_replace(());
        Ok(())
    }
}
