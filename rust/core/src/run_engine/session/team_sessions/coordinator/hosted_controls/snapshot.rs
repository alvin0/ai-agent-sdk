//! Fold remote members into the same roster on the wire and in the resident team.
use super::super::super::resident::{TeamMemberSnapshot, TeamMemberStatus, TeamRole, TeamSnapshot};
use super::super::{Coordinator, ManagedFault, Stamp, hosted_peers::TimelinePeer};
use crate::run_engine::session::host_member_outcome::Status;

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn peer_snapshot(
        &self,
        stamp: &Stamp,
    ) -> Result<TeamSnapshot, ManagedFault> {
        let mut snapshot = self.timeline.owned(self.team_id(), stamp);
        self.peers.extend_snapshot(&mut snapshot, stamp)?;
        Ok(snapshot)
    }
}
impl super::super::linked_transport::Peers {
    pub(in crate::run_engine::session::team_sessions) fn extend_snapshot(
        &self,
        snapshot: &mut TeamSnapshot,
        stamp: &Stamp,
    ) -> Result<(), ManagedFault> {
        self.extend_members(
            &mut snapshot.members,
            |row, name| row.name == name,
            |peer, status| {
                Ok(TeamMemberSnapshot {
                    name: peer.metadata.name.clone(),
                    agent_id: peer.metadata.agent_id.clone().unwrap_or_default(),
                    conversation_id: peer.conversation.map(str::to_owned),
                    role: TeamRole::Peer,
                    attached: peer.attached,
                    attached_at: peer.metadata.attached_at.clone().unwrap_or_else(|| stamp.at.clone()),
                    started_at: None,
                    settled_at: None,
                    duration_ms: 0.0,
                    runs: 0,
                    active_runs: 0,
                    model_calls: 0,
                    status,
                    usage: None,
                })
            },
        )
    }

    pub(super) fn extend_members<T>(
        &self,
        members: &mut Vec<T>,
        matches: impl Fn(&T, &str) -> bool,
        row: impl Fn(TimelinePeer<'_>, TeamMemberStatus) -> Result<T, ManagedFault>,
    ) -> Result<(), ManagedFault> {
        let mut previous = Vec::new();
        for peer in self.hosted.timeline() {
            if !peer.attached && members.iter().any(|member| matches(member, &peer.metadata.name)) {
                continue;
            }
            let status = match peer.status {
                _ if peer.attached && self.peer_busy(peer.id) => TeamMemberStatus::Running,
                Some(Status::Completed) => TeamMemberStatus::Completed,
                Some(Status::Failed) => TeamMemberStatus::Failed,
                Some(Status::Timeout) => TeamMemberStatus::Timeout,
                Some(Status::Cancelled) => TeamMemberStatus::Cancelled,
                None => TeamMemberStatus::Idle,
            };
            if peer.metadata.previous {
                previous.push(row(peer, status)?);
            } else {
                members.push(row(peer, status)?);
            }
        }
        members.splice(..0, previous);
        Ok(())
    }
}
