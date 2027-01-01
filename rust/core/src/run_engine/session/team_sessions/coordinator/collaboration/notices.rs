//! Deliver what the task board says to a member. The text is a line of the team, not mail of another member.
use super::super::{
    JsonSession, ManagedFault, MemberId, RosterFault, Stamp, Status, TeamRun, model_input::completed, worker_id,
};
use super::unavailable;
use crate::model::Message;
use serde_json::{Value, json};

impl TeamRun {
    pub(super) fn publish_offers(
        &mut self,
        notices: Vec<(MemberId, String)>,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        for (member, text) in notices {
            let owner = self.managed.as_mut().ok_or_else(unavailable)?;
            let message = owner.team_message(&text)?;
            // A member that cannot take the notice still finds the state of the task on the board.
            let _ = self.accept_notice(member, message, stamp);
        }
        Ok(())
    }

    /// A tool of the member itself holds its session, so its own notices wait for the end of that call.
    pub(in crate::run_engine::session::team_sessions) fn take_own_notices(&mut self, session: &mut JsonSession) {
        let shared = self.managed.as_mut().and_then(|owner| owner.collaboration.as_mut());
        for message in shared
            .map(|shared| std::mem::take(&mut shared.own_notices))
            .unwrap_or_default()
        {
            let _ = session.inject_message(message);
        }
    }

    fn accept_notice(&mut self, member: MemberId, message: Message, stamp: &Stamp) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let resting = if member == MemberId::LEAD {
            None
        } else {
            let worker = worker_id(member)?;
            let status = owner.members.status(worker).ok_or(RosterFault::UnknownWorker)?;
            if status == Status::Closed || owner.members.is_closing(worker) {
                return Err(RosterFault::UnknownWorker.into());
            }
            let current = owner.members.generation(worker).ok_or(RosterFault::UnknownWorker)?;
            if !completed(status) {
                owner.late_mail(member, stamp)?;
                None
            } else if owner.members.check_followup(worker).is_ok() {
                Some(current)
            } else {
                // Delivery succeeded even when the wake would exceed capacity or overlap another writer.
                let session = self.sessions.get_mut(&member).ok_or_else(unavailable)?;
                session.inject_message(message)?;
                return Ok(());
            }
        };
        match (self.sessions.get_mut(&member), resting) {
            (Some(session), Some(current)) => owner.rest_input(session, (member, current), (message, stamp))?,
            (Some(session), None) => {
                session.inject_message(message)?;
            }
            (None, _) => {
                let shared = owner.collaboration.as_mut().ok_or_else(unavailable)?;
                shared.own_notices.push(message);
            }
        }
        // The lead continues its current run. Only an admitted worker wake owes a settlement.
        if crate::team::board_tools::wake_after_injection(member == MemberId::LEAD) {
            owner.note_work();
        }
        Ok(())
    }

    pub(in crate::run_engine::session::team_sessions::coordinator) fn reoffer(
        &mut self,
        member: MemberId,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        let owner = self.managed.as_mut().ok_or_else(unavailable)?;
        let name = owner.member_name(member)?.to_owned();
        let Some(shared) = owner.collaboration.as_mut() else {
            return Ok(());
        };
        let board = shared
            .board
            .apply("snapshot", &Value::Null)
            .map_err(|_| unavailable())?;
        let offers = owner.offer_work("closed", &json!({"name":name,"board":board}));
        self.publish_offers(offers, stamp)
    }
}
