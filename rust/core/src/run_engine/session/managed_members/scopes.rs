//! Which workers write the same files, and which ones wait for each other because of it.
use super::{AdmissionPlan, Fault, ManagedMembers, Registration, ScopePolicy, Status, Trigger, WorkerId};

impl ManagedMembers {
    pub(super) fn check_scopes(&self, request: &Registration, plan: &AdmissionPlan) -> Result<Vec<String>, Fault> {
        let ancestors = self.queue.ancestors(plan);
        self.scope_matches(
            request,
            self.records
                .iter()
                .filter(|(id, row)| !ancestors.contains(id) && matches!(row.status, Status::Pending | Status::Running))
                .map(|(_, worker)| &worker.registration),
        )
    }

    pub(super) fn scope_matches<'a>(
        &self,
        request: &Registration,
        active: impl Iterator<Item = &'a Registration>,
    ) -> Result<Vec<String>, Fault> {
        if self.scopes == ScopePolicy::Off || request.writes.is_empty() {
            return Ok(Vec::new());
        }
        let mut warnings = Vec::new();
        for other in active {
            let conflicts = request
                .writes
                .iter()
                .filter(|scope| other.writes.iter().any(|other| scopes_overlap(scope, other)))
                .map(String::as_str)
                .collect::<Vec<_>>();
            if conflicts.is_empty() {
                continue;
            }
            let name = other.name.as_str();
            let detail = format!("'{name}' also writes {}", conflicts.join(", "));
            if self.scopes == ScopePolicy::Reject {
                return Err(Fault::WriteScopeConflict(format!(
                    "worker '{}' would write files another running worker writes: {detail}. \
                     Add '{name}' to dependsOn so it runs after, or narrow the scopes \
                     — or omit writes entirely if this worker only reads.",
                    request.name,
                )));
            }
            warnings.push(detail);
        }
        Ok(warnings)
    }

    /// A producer runs again. A worker that has not started waits for this run too when another
    /// producer still holds it, or when both write the same files. A run that only answers a late
    /// message holds just the second kind.
    pub(super) fn hold_dependents(&mut self, producer: WorkerId, late: bool) {
        let Some(worker) = self.worker(producer).filter(|worker| worker.watched()) else {
            return;
        };
        let clash = |other: &Registration| {
            self.scopes == ScopePolicy::Reject
                && other.writes.iter().any(|mine| {
                    worker
                        .registration
                        .writes
                        .iter()
                        .any(|theirs| scopes_overlap(mine, theirs))
                })
        };
        let waiting = self
            .records
            .iter()
            .filter(|(id, other)| {
                let waits = other.status == Status::Pending && other.trigger == Trigger::Task;
                waits && other.awaits(worker) && (clash(&other.registration) || (!late && self.queue.held(**id)))
            })
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        for id in waiting {
            self.queue.hold(id, producer);
        }
    }
}

fn scopes_overlap(left: &str, right: &str) -> bool {
    let prefix = |path: &str, part: &str| path.strip_prefix(part).is_some_and(|rest| rest.starts_with('/'));
    left == right || prefix(left, right) || prefix(right, left)
}
