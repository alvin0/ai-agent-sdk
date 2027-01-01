//! Public local roster projection without materializing worker records in JS.
use super::hosted_peers;
use super::{Fault, JsonSession, ManagedFault, MemberId, TeamRun, WireFault, decode, encode};
use crate::run_engine::session::managed_members::{MemberView, Worker};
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

impl super::Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn conversation(&self, member: MemberId) -> Option<&str> {
        if member == MemberId::LEAD {
            return self.lead_conversation_id.as_deref();
        }
        self.members
            .worker_identity(super::worker_id(member).ok()?)
            .map(|(_, _, id)| id)
    }

    pub(super) fn join_team(
        &mut self,
        (member, worker): (MemberId, super::WorkerId),
        (agent_id, conversation): (&str, Option<String>),
        at: &super::Stamp,
    ) -> Result<(), ManagedFault> {
        self.members.join(worker, agent_id.to_owned(), conversation)?;
        let (_, _, id) = self
            .members
            .worker_identity(worker)
            .ok_or(super::RosterFault::UnknownWorker)?;
        self.timeline.converse(member, Some(id));
        self.timeline.set_agent(member, agent_id);
        if self.expects_task(member) {
            self.announce((member, worker))?;
            self.timeline.join(member);
        } else {
            self.accept_spawn((member, worker), Some(at))?;
        }
        Ok(())
    }

    pub(super) fn accept_spawn(
        &mut self,
        (member, worker): (MemberId, super::WorkerId),
        at: Option<&super::Stamp>,
    ) -> Result<(), ManagedFault> {
        if self.timeline.preparing(member) {
            self.announce((member, worker))?;
        }
        self.catalog_disclosed = true;
        let held = self.members.held(worker);
        self.timeline.accept_spawn(member, at, held);
        Ok(())
    }

    /// Observers read about a worker and its task when it joins the team.
    pub(super) fn announce(&mut self, (member, worker): (MemberId, super::WorkerId)) -> Result<(), ManagedFault> {
        if self.timeline.observing() {
            let worker = self.members.worker(worker).ok_or(super::RosterFault::UnknownWorker)?;
            let view = worker.attached_view().attachment();
            self.timeline.worker_joined(member, view);
        }
        Ok(())
    }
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
        Ok(encode(&self.roster(None, true, &facts)?)?)
    }

    fn roster<'a>(
        &'a self,
        current: Option<&'a JsonSession>,
        outcomes: bool,
        facts: &BTreeMap<hosted_peers::PeerId, bool>,
    ) -> Result<Vec<PublicMember<'a>>, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut entries = self
            .views(current, outcomes)?
            .into_iter()
            .map(PublicMember::Managed)
            .collect::<Vec<_>>();
        let mut peers: Vec<_> = owner.peers.hosted.members().collect();
        peers.sort_by_key(|(_, peer)| peer.remote());
        entries.extend(peers.into_iter().map(|(id, peer)| {
            let active_send = || owner.peers.linked_sends.active(id).is_some();
            let running = peer_running(peer, active_send, facts.get(&id).copied());
            let mut view = peer.view(running);
            if !outcomes {
                view.outcome = None;
            }
            PublicMember::Hosted(view)
        }));
        Ok(entries)
    }

    pub(in crate::run_engine::session::team_sessions) fn model_roster(
        &self,
        member: MemberId,
        session: &JsonSession,
    ) -> Result<serde_json::Value, ManagedFault> {
        let current = (member == MemberId::LEAD).then_some(session);
        let views = self.roster(current, false, &BTreeMap::new())?;
        Ok(serde_json::to_value(views).map_err(WireFault::Output)?)
    }

    pub(in crate::run_engine::session::team_sessions) fn views<'a>(
        &'a self,
        supplied_lead: Option<&'a JsonSession>,
        include_outcome: bool,
    ) -> Result<Vec<MemberView<'a>>, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let lead = supplied_lead
            .or_else(|| self.sessions.get(&MemberId::LEAD).map(Box::as_ref))
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut view =
            managed.lead_view(lead.active.is_some() || lead.compaction.is_some() || lead.lifecycle_pending.is_some());
        if include_outcome {
            match (&managed.lead_outcome_override, &managed.lead_run.outcome) {
                (Some(outcome), _) => view.apply_host_outcome(outcome),
                (None, Some(outcome)) => view.apply_run_outcome(outcome),
                (None, None) => {}
            }
        }
        Ok(std::iter::once(view)
            .chain(
                managed
                    .members
                    .workers()
                    .filter(|&(id, _)| {
                        super::member_id(id).is_ok_and(|member| {
                            !managed.timeline.awaits_admission(member) && !managed.timeline.detached(member)
                        })
                    })
                    .filter_map(|(_, worker)| worker.member_view(include_outcome)),
            )
            .collect())
    }
}

impl super::Coordinator {
    pub(super) fn attached_workers(&self) -> impl Iterator<Item = &Worker> {
        self.members
            .workers()
            .filter(|&(id, _)| {
                !self.members.draining(id)
                    && super::member_id(id).is_ok_and(|member| !self.timeline.awaits_admission(member))
            })
            .map(|(_, worker)| worker)
    }

    pub(super) fn lead_view(&self, running: bool) -> MemberView<'_> {
        MemberView::lead(
            (
                &self.lead_name,
                &self.lead_agent_id,
                self.lead_conversation_id.as_deref(),
                self.lead_description.as_deref(),
            ),
            (running || self.wakes_lead(), self.lead_run.failure.as_deref()),
        )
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
