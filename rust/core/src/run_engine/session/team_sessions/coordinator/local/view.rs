//! Project worker activity from the same roster row as the public snapshot.
use super::{Fault, ManagedFault, MemberId, Serialize, Status, TeamRun, WireFault, Worker, encode};

#[derive(Serialize)]
struct View<'a> {
    active: bool,
    hold: bool,
    lease: &'static str,
    member: MemberId,
    worker: &'a Worker,
}

impl TeamRun {
    pub(in crate::run_engine) fn worker_at(&self, name: &str) -> Result<String, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let view = managed
            .worker_address(name)
            .and_then(|(id, member)| managed.members.worker(id).map(|worker| (id, member, worker)))
            .map(|(id, member, worker)| {
                let active = matches!(managed.members.status(id), Some(Status::Pending | Status::Running));
                let awaited = worker.awaited();
                View {
                    member,
                    worker,
                    active,
                    hold: managed.members.status(id) == Some(Status::Pending),
                    lease: crate::run_engine::team_decisions::worker_lease([awaited, false]),
                }
            });
        Ok(encode(&view)?)
    }
}
