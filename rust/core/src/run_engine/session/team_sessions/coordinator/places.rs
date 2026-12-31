//! The places of the team. Its member limit counts the lead, the workers with a slot and the linked members.
use super::{Coordinator, ManagedFault, MemberId};

impl Coordinator {
    fn place_limit(&self) -> usize {
        self.delivery.max_members.map_or_else(
            || self.members.observed_capacity().1.saturating_add(1),
            |count| usize::try_from(count).unwrap_or(usize::MAX),
        )
    }

    /// The places that are taken now, and all places.
    pub(super) fn places(&self) -> (usize, usize) {
        (self.timeline.held_slots(), self.place_limit())
    }

    pub(super) fn no_place(&self) -> ManagedFault {
        let (team, limit) = (&self.identity.team_id, self.place_limit());
        ManagedFault::Argument {
            code: "TEAM_MEMBER_LIMIT",
            message: format!("A2A team '{team}' reached its {limit}-member limit"),
        }
    }

    pub(super) fn check_place(&self) -> Result<(), ManagedFault> {
        let (taken, limit) = self.places();
        if taken.saturating_add(self.peers.hosted.members().count()) < limit {
            return Ok(());
        }
        Err(self.no_place())
    }

    /// A worker that has given its slot back takes one again when a message or the application wakes it.
    pub(super) fn check_wake(&self, member: MemberId) -> Result<(), ManagedFault> {
        if self.timeline.holds_slot(member) {
            return Ok(());
        }
        self.check_place()
    }
}
