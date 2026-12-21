//! Project the retained outcome stored with the worker identity.
use super::{ManagedFault, MemberId, TeamRun, WorkerTerminal, worker_id};
use crate::run_engine::{Fault, wire::WireFault};
use serde_json::{Value, json};

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn retained_result_page(
        &mut self,
        sender: MemberId,
        (args, public): (&Value, bool),
    ) -> Result<Value, ManagedFault> {
        let target = args
            .get("target")
            .and_then(Value::as_str)
            .ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let managed = self.managed.as_mut().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let Some(member) = managed.address(target) else {
            if public && let Some(peer) = managed.hosted.result_at(target) {
                return managed.hosted_result_page(target, peer, args);
            }
            let kind = if public { "A2A member" } else { "worker" };
            let (id, retired) = managed
                .members
                .archived(target)
                .ok_or_else(|| unavailable(format!("unknown {kind} '{target}'")))?;
            let page = retired
                .retained_page(args)
                .map_err(|fault| unavailable(fault.message))?;
            managed.claim_result(sender, id)?;
            return Ok(page);
        };
        if member == MemberId::LEAD {
            let running = member == sender
                || self
                    .sessions
                    .get(&member)
                    .is_some_and(|session| session.active.is_some());
            return managed.lead_result_page(args, running);
        }
        let id = worker_id(member)?;
        let worker = managed
            .members
            .worker(id)
            .ok_or_else(|| unavailable(format!("unknown A2A member '{target}'")))?;
        let page = worker.retained_page(args).map_err(|fault| unavailable(fault.message))?;
        if !worker.has_host_outcome() {
            managed.claim_result(sender, id)?;
        }
        Ok(page)
    }
}

impl super::Coordinator {
    fn lead_result_page(&self, args: &Value, running: bool) -> Result<Value, ManagedFault> {
        let status = if running { "running" } else { "idle" };
        let mut metadata = serde_json::Map::from_iter([
            ("name".into(), json!(self.lead_name)),
            ("agentId".into(), json!(self.lead_agent_id)),
            ("kind".into(), json!("local")),
            ("role".into(), json!("lead")),
            ("status".into(), json!(status)),
            ("deliveries".into(), json!(["quiet", "wakeup"])),
        ]);
        if let Some(id) = &self.lead_conversation_id {
            metadata.insert("conversationId".into(), json!(id));
        }
        if let Some(override_outcome) = self.lead_outcome_override.as_ref() {
            return override_outcome
                .page(args, Value::Object(metadata))
                .map_err(|fault| unavailable(fault.message));
        }
        let outcome = self
            .last_lead_outcome
            .as_ref()
            .map_or(Value::Null, WorkerTerminal::outcome);
        crate::team::result_page::render_value(args, &outcome, Value::Object(metadata), None)
            .map_err(|fault| unavailable(fault.message))
    }

    fn hosted_result_page(
        &self,
        target: &str,
        peer: &super::hosted_peers::Peer,
        args: &Value,
    ) -> Result<Value, ManagedFault> {
        let running = self
            .hosted
            .lookup(target)
            .and_then(|id| peer.remote().then(|| self.linked_sends.active(id).is_some()));
        let mut metadata = serde_json::to_value(peer.view(running)).map_err(WireFault::Output)?;
        metadata
            .as_object_mut()
            .ok_or(WireFault::Run(Fault::InvalidConfig))?
            .remove("outcome");
        let page = match peer.outcome.as_ref() {
            Some(outcome) => outcome.page(args, metadata),
            None => crate::team::result_page::render_value(args, &Value::Null, metadata, None),
        };
        page.map_err(|fault| unavailable(fault.message))
    }

    fn claim_result(&mut self, sender: MemberId, id: super::WorkerId) -> Result<(), ManagedFault> {
        if sender == MemberId::LEAD && self.members.result(id).is_some() {
            let settlement = self
                .members
                .settlement_id(id)
                .ok_or(super::RosterFault::UnknownWorker)?;
            self.notices.claim(settlement);
            self.lead_received.insert(settlement).map_err(WireFault::Run)?;
        }
        Ok(())
    }
}

fn unavailable(message: String) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_RESULT_PAGE",
        message,
    }
}
