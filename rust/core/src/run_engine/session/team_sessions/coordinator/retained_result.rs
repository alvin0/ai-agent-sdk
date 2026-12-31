//! Project the retained outcome stored with the worker identity.
use super::{ManagedFault, MemberId, TeamRun, worker_id};
use crate::{
    run_engine::{Fault, wire::WireFault},
    team::managed_catalog::Surface,
};
use serde_json::Value;

impl TeamRun {
    /// One page of a result. Reading it does not take the report from the lead.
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
        // The short tools know only the workers of the team.
        let workers_only = !public && matches!(managed.model_tool_surface, Surface::Lean);
        let noun = if workers_only { "worker" } else { "A2A member" };
        let unknown = || unavailable(format!("unknown {noun} '{target}'"));
        let Some(member) = managed.address(target) else {
            if !workers_only && let Some(page) = managed.peers.peer_page(target, args) {
                return page;
            }
            let (_, retired) = managed.members.archived(target).ok_or_else(unknown)?;
            return retired.retained_page(args).map_err(|fault| unavailable(fault.message));
        };
        if member == MemberId::LEAD && workers_only {
            return Err(unknown());
        }
        if member == MemberId::LEAD {
            let running = member == sender
                || self
                    .sessions
                    .get(&member)
                    .is_some_and(|session| session.active.is_some());
            return managed.lead_result_page(args, running);
        }
        let id = worker_id(member)?;
        let worker = managed.members.worker(id).ok_or_else(unknown)?;
        worker.retained_page(args).map_err(|fault| unavailable(fault.message))
    }
}

impl super::Coordinator {
    fn lead_result_page(&self, args: &Value, running: bool) -> Result<Value, ManagedFault> {
        let metadata = serde_json::to_value(self.lead_view(running)).map_err(WireFault::Output)?;
        let page = match (&self.lead_outcome_override, &self.lead_run.outcome) {
            (Some(outcome), _) => outcome.page(args, metadata),
            (None, Some(run)) => {
                let outcome = serde_json::to_value(run.outcome()).map_err(WireFault::Output)?;
                crate::team::result_page::render_value(args, &outcome, metadata, run.structured.as_ref())
            }
            (None, None) => crate::team::result_page::render_value(args, &Value::Null, metadata, None),
        };
        page.map_err(|fault| unavailable(fault.message))
    }
}
impl super::linked_transport::Peers {
    pub(in crate::run_engine::session::team_sessions) fn peer_page(
        &self,
        target: &str,
        args: &Value,
    ) -> Option<Result<Value, ManagedFault>> {
        Some(self.hosted_result_page(target, self.hosted.result_at(target)?, args))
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
        page.map_err(|fault| match fault.name {
            "TypeError" => ManagedFault::Argument {
                code: "TEAM_RESULT_TYPE",
                message: fault.message,
            },
            _ => unavailable(fault.message),
        })
    }
}

fn unavailable(message: String) -> ManagedFault {
    ManagedFault::Argument {
        code: "TEAM_RESULT_PAGE",
        message,
    }
}
