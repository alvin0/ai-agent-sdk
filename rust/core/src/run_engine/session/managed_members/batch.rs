//! Validate the entire batch, including intra-batch write conflicts, before reserving slots.
use super::{Fault, ManagedMembers, Registration, Status, WorkerId};

impl ManagedMembers {
    pub(in crate::run_engine::session) fn batch_usable(&self, id: WorkerId) -> bool {
        self.records
            .get(&id)
            .and_then(|worker| worker.result.as_ref())
            .is_some_and(|result| {
                result.structured.is_some() || !crate::provider_http::policy::js_trim(&result.text).is_empty()
            })
    }

    pub(in crate::run_engine::session) fn check_batch(&self, requested: usize) -> Result<(), Fault> {
        self.queue.check_batch(requested)
    }

    pub(in crate::run_engine::session) fn admit_ready_batch(
        &mut self,
        registrations: Vec<Registration>,
    ) -> Result<Vec<WorkerId>, Fault> {
        let names = registrations.iter().map(Registration::name).collect::<Vec<_>>();
        let plans = self.queue.plan_ready_batch(&names)?;
        let warnings = registrations
            .iter()
            .map(|registration| {
                self.scope_matches(
                    registration,
                    self.records
                        .values()
                        .filter(|worker| matches!(worker.status, Status::Pending | Status::Running))
                        .map(|worker| &worker.registration)
                        .chain(registrations.iter().filter(|other| other.name() != registration.name())),
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        registrations
            .into_iter()
            .zip(plans)
            .zip(warnings)
            .map(|((registration, plan), warnings)| self.commit_registration(registration, plan, warnings))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{Fault, ManagedMembers, Registration};
    use crate::run_engine::session::managed_members::ScopePolicy;
    use serde_json::json;

    fn registration(name: &str, path: &str) -> Result<Registration, serde_json::Error> {
        serde_json::from_value(json!({
            "name": name, "agentId": name, "conversationId": name,
            "task": "Check the fixture", "context": "fresh", "writes": [path],
        }))
    }

    #[test]
    fn reserves_no_worker_when_capacity_or_a_sibling_scope_rejects_the_batch() -> Result<(), Box<dyn std::error::Error>>
    {
        let convert = |fault| format!("{fault:?}");
        let mut workers = ManagedMembers::new((1, 1), false, ScopePolicy::Reject).map_err(convert)?;
        let oversized = workers.admit_ready_batch(vec![
            registration("first", "a")?,
            registration("second", "b")?,
            registration("third", "c")?,
        ]);
        assert!(matches!(oversized, Err(Fault::BatchCapacity { requested: 3, .. })));
        let overlap = workers.admit_ready_batch(vec![registration("first", "a")?, registration("second", "a/x")?]);
        assert!(matches!(overlap, Err(Fault::WriteScopeConflict(_))));
        assert!(workers.workers().next().is_none());
        let ids = workers
            .admit_ready_batch(vec![registration("first", "a")?, registration("second", "b")?])
            .map_err(convert)?;
        assert_eq!(
            workers.ready().map_err(convert)?.as_slice(),
            ids.get(..1).ok_or("missing reserved worker")?
        );
        Ok(())
    }
}
