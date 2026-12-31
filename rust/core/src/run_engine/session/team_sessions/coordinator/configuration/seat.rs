//! A reset gives the team another lead session. Its workers, mail and board stay.
use super::{Coordinator, Fault, JsonSession, MemberId, TeamRun, WireFault};

impl TeamRun {
    /// Only an idle lead of an open team can be replaced.
    pub(super) fn check_seat(&self) -> Result<(), WireFault> {
        let closing = self.managed.as_ref().is_none_or(|owner| owner.closing);
        let busy = self
            .sessions
            .get(&MemberId::LEAD)
            .is_none_or(|lead| lead.active.is_some() || lead.compaction.is_some());
        if closing || busy || self.driving.contains(&MemberId::LEAD) {
            return Err(WireFault::Run(Fault::AlreadyStarted));
        }
        Ok(())
    }

    /// The coordinator of this lead, and whether the lead joins the team only now.
    pub(super) fn seat(&mut self, fresh: Coordinator) -> (Coordinator, bool) {
        match self.managed.take() {
            Some(mut owner) => {
                owner
                    .timeline
                    .converse(MemberId::LEAD, fresh.lead_conversation_id.as_deref());
                owner.lead_conversation_id = fresh.lead_conversation_id;
                owner.lead_outcome_override = None;
                owner.lead_run.owed = false;
                owner.lead_wake_pending = false;
                (owner, false)
            }
            None => (fresh, true),
        }
    }

    /// The `SessionEnd` hooks of the previous lead can still be at work.
    pub(super) fn take_seat(&mut self, lead: JsonSession) {
        let previous = self.sessions.insert(MemberId::LEAD, Box::new(lead));
        if let Some(host) = previous.and_then(|session| session.lifecycle)
            && host.is_ending()
        {
            self.farewells.push(*host);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn retire_session(&mut self, member: MemberId) {
        self.transferred.remove(&member);
        if let Some(host) = self.sessions.remove(&member).and_then(|session| session.lifecycle)
            && host.awaiting_end()
        {
            self.retired.insert(member, host);
        }
    }

    pub(in crate::run_engine::session::team_sessions) fn finish_lifecycle(
        &mut self,
        member: MemberId,
        receipt: &str,
    ) -> Result<String, WireFault> {
        if let Some(mut host) = self.retired.remove(&member) {
            return host.finish(receipt);
        }
        if member == MemberId::LEAD && !self.farewells.is_empty() {
            return self.farewells.remove(0).finish(receipt);
        }
        self.sessions
            .get_mut(&member)
            .ok_or(WireFault::Run(Fault::CompletionOrder))?
            .finish_lifecycle(receipt)
    }
}
