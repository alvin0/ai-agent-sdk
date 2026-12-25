//! Publish a worker's pending activation at the next team boundary.
use super::{Coordinator, Generation, ManagedFault, MemberId};
use crate::run_engine::session::managed_members::Followup;
use serde::Serialize;

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session::team_sessions) struct Activation {
    pub(super) member: MemberId,
    pub(super) generation: Generation,
    /// The team starts this run for a message. An input of the lead is not a wake.
    pub(super) wake: bool,
}

impl Coordinator {
    pub(super) fn commit_followup(
        &mut self,
        (member, permit): (MemberId, Followup),
        model_followup: bool,
    ) -> Result<Activation, ManagedFault> {
        let generation = self.members.commit_followup(permit)?;
        self.timeline.pending_activation(member, model_followup);
        let wake = !model_followup;
        if wake {
            self.woken.insert(member);
        }
        Ok(Activation {
            member,
            generation,
            wake,
        })
    }
}
