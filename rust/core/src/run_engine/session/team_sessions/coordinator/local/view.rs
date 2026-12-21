//! Project worker activity from the same roster row as the public snapshot.
use super::{Fault, ManagedFault, MemberId, Serialize, Status, TeamRun, WireFault, Worker, encode, member_id};

#[derive(Serialize)]
struct View<'a> {
    active: bool,
    lease: &'static str,
    member: MemberId,
    worker: &'a Worker,
}

impl TeamRun {
    pub(in crate::run_engine) fn worker_at(&self, name: &str) -> Result<String, ManagedFault> {
        let managed = self.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        let view = managed
            .members
            .lookup(name)
            .and_then(|id| managed.members.worker(id).map(|worker| (id, worker)))
            .map(|(id, worker)| {
                let active = matches!(managed.members.status(id), Some(Status::Pending | Status::Running));
                member_id(id).map(|member| View {
                    member,
                    worker,
                    active,
                    lease: crate::run_engine::team_decisions::worker_lease([active, false]),
                })
            })
            .transpose()?;
        Ok(encode(&view)?)
    }
}
