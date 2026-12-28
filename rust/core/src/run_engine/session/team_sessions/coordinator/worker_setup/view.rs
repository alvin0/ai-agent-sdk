//! What a worker with a factory shows, and who it is for its hooks.
use super::super::{
    Coordinator, JsonSession, ManagedFault, MemberId, RosterFault, TeamRun, WireFault, WorkerId, capture_task,
    worker_id,
};
use crate::run_engine::Fault;

impl TeamRun {
    pub(in crate::run_engine::session::team_sessions) fn setup_worker_view(
        &self,
        member: MemberId,
    ) -> Result<serde_json::Value, ManagedFault> {
        let owner = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let worker = owner
            .members
            .worker(worker_id(member)?)
            .ok_or(RosterFault::UnknownWorker)?;
        Ok(serde_json::to_value(worker).map_err(WireFault::Output)?)
    }
}

impl Coordinator {
    pub(super) fn install_worker_identity(
        &self,
        candidate: &mut JsonSession,
        worker: WorkerId,
        agent_id: &str,
    ) -> Result<(), ManagedFault> {
        let request = self.members.resolved_request(worker)?;
        capture_task(candidate, &request.task)?;
        if let Some(host) = &mut candidate.lifecycle {
            host.worker = Some(crate::run_engine::lifecycle_hooks::session::Worker {
                agent_id: agent_id.to_owned(),
                agent_type: request.role.unwrap_or_else(|| "worker".to_owned()),
                task: Some(request.task),
            });
        }
        Ok(())
    }
}
