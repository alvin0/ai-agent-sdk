//! Standalone access to the same lead joins, wait interruptions and recorded settlements.
use super::{super::synthesis::Step, AgentMemberOutcome, AgentTeamMemberStatus, Batch, Error, Member, Team};
use crate::run_engine::{
    agent::Moment,
    session::{Stamp, managed_members::MemberView},
};

/// Next action for a join with no caller prompt.
pub enum Quiet {
    /// Join disposal and return the same result, even after close.
    Closing,
    /// Await a change in the outstanding member work.
    Wait,
    /// Consume the committed lead inbox without appending another prompt.
    Wake,
    /// No outstanding work or synthesis.
    Settled,
}

use crate::team::coordination::{
    WaitReservation,
    leases::{self, Route, Work},
};
impl Quiet {
    /// Wait for a team notification or the caller's cancellation. No work belongs to this wait.
    /// When both are ready, report cancellation before checking for new work.
    pub async fn observe<F: Future>(cancel: &crate::run_engine::agent::Cancel, notice: F) -> Result<F::Output, Error> {
        match crate::team::teardown::settle(cancel.cancelled(), notice).await {
            Ok(reason) => Err(Error::Cancelled {
                reason: reason.to_owned(),
            }),
            Err(next) => Ok(next),
        }
    }
}

impl Team {
    /// The lead controls visible on the next request. An ended team offers no controls.
    pub fn control_catalog(&self, closed: bool) -> Vec<crate::run_engine::agent::ToolSchema> {
        use crate::team::coordination::control::Catalog;
        match Catalog::for_lead(closed) {
            Catalog::Empty => Vec::new(),
            Catalog::Active => self
                .state
                .0
                .managed
                .iter()
                .flat_map(|owner| owner.model_tools(super::MemberId::LEAD))
                .map(crate::run_engine::agent::ToolSchema::from)
                .collect(),
        }
    }

    /// Reserve all targets together. A cycle never acquires a partial reservation.
    pub fn begin_wait(&self, sender: &str, targets: &[String]) -> Result<WaitReservation, Error> {
        self.state
            .0
            .reserve_wait(sender, targets)?
            .ok_or_else(WaitReservation::cycle)
    }

    pub(super) fn bind_steering(
        &mut self,
        member: Member,
        effect: crate::run_engine::EffectId,
    ) -> Option<crate::run_engine::agent::Cancel> {
        if member != Member::lead() || self.state.0.waits.parked_effect(member.0) != Some(effect) {
            return None;
        }
        let signal = crate::run_engine::agent::Cancel::new();
        self.join.steering = Some(signal.clone());
        Some(signal)
    }

    /// Record an external result. The scheduler assigns a fresh settlement order to a worker.
    pub fn record_outcome(&mut self, name: &str, outcome: AgentMemberOutcome, now: Moment) -> Result<(), Error> {
        self.record_outcome_with_usage(name, (outcome, None), now)
    }

    /// Publish the result and any explicit run evidence in a single transition.
    /// With no report the last idle run supplies the bill.
    pub fn record_outcome_with_usage(
        &mut self,
        name: &str,
        (outcome, usage): (AgentMemberOutcome, Option<super::super::timeline::TeamSettlementUsage>),
        now: Moment,
    ) -> Result<(), Error> {
        self.state
            .0
            .external_outcome(name.to_owned(), (outcome, usage), now.into())?;
        Ok(())
    }

    fn retained(&self, name: &str) -> Result<MemberView<'_>, Error> {
        self.state
            .0
            .views(None, true)?
            .into_iter()
            .find(|member| member.named(name))
            .ok_or_else(|| Error::tool(format!("unknown local A2A member '{name}'")))
    }

    /// Roster status including pending admission and externally recorded failures.
    pub fn member_status(&self, name: &str) -> Result<AgentTeamMemberStatus, Error> {
        Ok(self.retained(name)?.status())
    }

    /// The last published result, absent until settlement. Does not claim it for any member.
    pub fn member_outcome(&self, name: &str) -> Result<Option<AgentMemberOutcome>, Error> {
        Ok(self.retained(name)?.into_result())
    }

    /// Inject a user instruction. Only a parked lead wait is interrupted.
    pub fn steer(&mut self, text: String, now: Moment) -> Result<(bool, Batch), Error> {
        let stamp = Stamp::from(now);
        let (accepted, wake) = self.state.steer_input(text, &stamp, self.join.steering.as_ref())?;
        let mut batch = Batch::default();
        if self.join.steering.is_some() {
            return Ok((accepted, batch));
        }
        if self.join.waiting.is_some() {
            self.join_lead(&mut batch, &stamp, false)?;
        } else if wake {
            batch.ready.push(Member::lead());
        }
        Ok((accepted, batch))
    }

    /// Poll one member, including setup and work admitted since the last wakeup.
    pub fn idle(&self, name: &str, work: impl FnOnce(Member) -> Work) -> Result<bool, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or(Error::Team(crate::run_engine::agent::TeamError::Closed))?;
        let link = owner.link_busy(name);
        let local = owner.address(name);
        match Route::resolve(local == Some(super::super::MemberId::LEAD), link.is_some()) {
            Route::Hosted => Ok(!link.unwrap_or_default()),
            Route::Lead => Ok(work(Member::lead()).idle(true)),
            Route::Worker => {
                let id = local.ok_or_else(|| Error::Tool {
                    code: "TEAM_UNKNOWN_MEMBER".into(),
                    message: format!("unknown A2A member '{name}'"),
                })?;
                Ok(work(self.current(id)).idle(!owner.pending(id)))
            }
        }
    }

    /// Join in-flight work before checking whether this lead still owes an answer.
    pub fn when_quiet(&mut self, pending: bool, now: Moment) -> Result<Quiet, Error> {
        self.join_work(
            Work {
                running: pending,
                ..Work::default()
            },
            now,
        )
    }

    /// Join from a host snapshot. Never start synthesis while a turn, setup or delivery is in flight.
    pub fn join_work(&mut self, work: Work, now: Moment) -> Result<Quiet, Error> {
        self.join_group(work, false, now)
    }

    /// Await disposal before considering active work. A lead turn may only start after the group drains.
    pub fn join_group(&mut self, work: Work, closing: bool, now: Moment) -> Result<Quiet, Error> {
        match work.quiet(closing) {
            leases::Quiet::Closing => return Ok(Quiet::Closing),
            leases::Quiet::Drain => return Ok(Quiet::Wait),
            leases::Quiet::Synthesize => {}
        }
        match self.state.quiet_step(&now.into())? {
            Step::WaitForMembers { .. } | Step::WaitForLead => Ok(Quiet::Wait),
            Step::Wake { id, .. } => {
                self.join.wake = Some(id);
                Ok(Quiet::Wake)
            }
            Step::Failed { message } => Err(Error::host(crate::team::coordination::synthesis_failure(&message))),
            Step::Closed => Err(Error::Team(crate::run_engine::agent::TeamError::Closed)),
            Step::Finished | Step::Exhausted { .. } => Ok(Quiet::Settled),
        }
    }
}
