//! Public projections of the same timeline used to observe a managed team.
pub use super::super::timeline::{
    ActivationSource, NoticeRoute, OperationStatus, RunUsageReport, SpawnRejection, TeamActivation, TeamMemberSnapshot,
    TeamMemberStatus, TeamRole, TeamSettlementStatus, TeamSettlementUsage, TeamSnapshot, TeamTimelineData,
    TeamTimelineEvent, UsageCoverage, YieldReason,
};
use super::{Error, Moment, Team};

impl Team {
    /// Snapshot members and aggregate usage at the supplied instant. No observation is enabled by default.
    pub fn snapshot(&self, now: Moment) -> Result<TeamSnapshot, Error> {
        let owner = self
            .state
            .0
            .managed
            .as_ref()
            .ok_or_else(|| Error::host("team unavailable"))?;
        Ok(owner.timeline.owned(owner.team_id(), &now.into()))
    }

    /// Enable delivery to a timeline subscriber. Turning it off discards unclaimed events.
    pub fn observe(&mut self, enabled: bool) {
        if let Some(owner) = &mut self.state.0.managed {
            owner.timeline.listen(enabled);
        }
    }

    /// Take pending timeline events in sequence order, empty by default.
    pub fn take_timeline(&mut self) -> Vec<TeamTimelineEvent> {
        self.state
            .0
            .managed
            .as_mut()
            .map(|owner| owner.timeline_events())
            .unwrap_or_default()
    }
}
