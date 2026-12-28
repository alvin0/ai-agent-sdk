//! Managed tools and snapshots read the same peer identities as the public roster.
use super::super::waits::Compatibility;
use super::hosted_peers::PeerId;
use super::{Coordinator, Fault, ManagedFault, MemberId, Stamp, WireFault, decode, encode};
use serde_json::{Value, json};

impl Coordinator {
    pub(in crate::run_engine::session::team_sessions) fn external_member(&self, name: &str) -> bool {
        self.hosted.lookup(name).is_some()
    }

    pub(super) fn with_hosted_timeline(&self, packet: String, stamp: &Stamp) -> Result<String, ManagedFault> {
        let peers = self.hosted.timeline();
        if peers.is_empty() {
            return Ok(packet);
        }
        let mut snapshot: Value = decode(&packet)?;
        let members = snapshot
            .get_mut("members")
            .and_then(Value::as_array_mut)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let mut previous = Vec::new();
        for peer in peers {
            if !peer.attached
                && members
                    .iter()
                    .any(|row| row.get("name").is_some_and(|v| v == &peer.metadata.name))
            {
                continue;
            }
            let status = match peer.status {
                _ if peer.attached && self.peer_busy(peer.id) => json!("running"),
                Some(outcome) => json!(outcome),
                None => json!("idle"),
            };
            let mut row = json!({
                "name":peer.metadata.name,"role":"peer","attached":peer.attached,
                "status":status,"activeRuns":0,"runs":0,"modelCalls":0,"durationMs":0,
                "attachedAt":peer.metadata.attached_at.as_ref().unwrap_or(&stamp.at),
            });
            let fields = row.as_object_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
            if let Some(agent) = &peer.metadata.agent_id {
                fields.insert("agentId".into(), json!(agent));
            }
            if let Some(conversation) = peer.conversation {
                fields.insert("conversationId".into(), json!(conversation));
            }
            if peer.metadata.previous {
                previous.push(row);
            } else {
                members.push(row);
            }
        }
        members.splice(..0, previous);
        Ok(encode(&snapshot)?)
    }

    pub(super) fn peer_busy(&self, id: PeerId) -> bool {
        self.linked_sends.active(id).is_some() || self.hosted.get(id).is_some_and(|p| p.wake_active())
    }

    pub(super) fn active_peers(&self, wait: Option<&Compatibility>) -> Vec<String> {
        wait.into_iter()
            .flat_map(|settings| &settings.peers)
            .filter_map(|&(number, _)| PeerId::from_wire(number))
            .filter(|&id| self.peer_busy(id))
            .filter_map(|id| self.hosted.get(id).map(|p| p.metadata.name.clone()))
            .collect()
    }

    pub(in crate::run_engine::session::team_sessions) fn peer_reports(
        &mut self,
        settings: &Compatibility,
        (member, budget): (MemberId, f64),
        agents: &mut Vec<Value>,
    ) -> Result<Vec<Value>, ManagedFault> {
        let mut results = Vec::new();
        for &(number, started_busy) in &settings.peers {
            let Some(id) = PeerId::from_wire(number) else { continue };
            let busy = self.peer_busy(id);
            let Some(peer) = self.hosted.get_mut(id) else { continue };
            let mut view = peer.view(Some(busy));
            view.outcome = None;
            agents.push(serde_json::to_value(view).map_err(WireFault::Output)?);
            // Remote success publishes before the transport leaves the pending set.
            let publishing =
                started_busy && peer.remote() && peer.transport_error.is_none() && settings.names.len() == 1;
            if !busy
                && !publishing
                && let Some(outcome) = &mut peer.outcome
            {
                results.extend(
                    outcome
                        .take_report(member.0, &peer.metadata.name, budget)
                        .map_err(WireFault::Output)?,
                );
            }
        }
        Ok(results)
    }
}
