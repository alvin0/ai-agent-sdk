//! Public local roster projection without materializing worker records in JS.
use super::hosted_peers;
use super::{Fault, JsonSession, ManagedFault, MemberId, TeamRun, WireFault, decode, encode};
use crate::run_engine::session::managed_members::MemberView;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize)]
#[serde(untagged)]
enum PublicMember<'a> {
    Managed(MemberView<'a>),
    Hosted(hosted_peers::View<'a>),
}

#[derive(serde::Deserialize)]
struct Activity {
    id: hosted_peers::PeerId,
    running: Option<bool>,
}

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn members_view(
        &self,
        activity: Option<&str>,
    ) -> Result<String, ManagedFault> {
        let facts: Vec<Activity> = activity.map(decode).transpose()?.unwrap_or_default();
        let facts: BTreeMap<_, _> = facts
            .into_iter()
            .filter_map(|row| row.running.map(|value| (row.id, value)))
            .collect();
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut entries = self
            .views(None, true)?
            .into_iter()
            .map(PublicMember::Managed)
            .collect::<Vec<_>>();
        entries.extend(owner.hosted.members().map(|(id, peer)| {
            let active_send = || owner.linked_sends.active(id).is_some();
            let running = peer_running(peer, active_send, facts.get(&id).copied());
            PublicMember::Hosted(peer.view(running))
        }));
        Ok(encode(&entries)?)
    }

    pub(in crate::run_engine::session::team_sessions) fn model_roster(
        &self,
        member: MemberId,
        session: &JsonSession,
    ) -> Result<serde_json::Value, ManagedFault> {
        let current = (member == MemberId::LEAD).then_some(session);
        let views = self.views(current, false)?;
        Ok(serde_json::to_value(views).map_err(WireFault::Output)?)
    }

    fn views<'a>(
        &'a self,
        supplied_lead: Option<&'a JsonSession>,
        include_outcome: bool,
    ) -> Result<Vec<MemberView<'a>>, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let lead = supplied_lead
            .or_else(|| self.sessions.get(&MemberId::LEAD))
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut view = MemberView::lead(
            (
                &managed.lead_name,
                &managed.lead_agent_id,
                managed.lead_conversation_id.as_deref(),
                managed.lead_description.as_deref(),
            ),
            lead.active.is_some() || lead.compaction.is_some() || lead.lifecycle_pending.is_some(),
        );
        if include_outcome && let Some(outcome) = managed.lead_outcome_override.as_ref() {
            view.apply_host_outcome(outcome);
        }
        Ok(std::iter::once(view)
            .chain(
                managed
                    .members
                    .workers()
                    .filter_map(|worker| worker.member_view(include_outcome)),
            )
            .collect())
    }
}

fn peer_running(
    peer: &hosted_peers::Peer,
    active_send: impl FnOnce() -> bool,
    host_running: Option<bool>,
) -> Option<bool> {
    if peer.remote() {
        Some(active_send())
    } else {
        peer.wake_active().then_some(true).or(host_running)
    }
}
