//! Commissioned producer evidence survives closure and public address reuse.
use super::{Fault, ManagedMembers, Status, Worker, WorkerId};
use crate::team::{Dependency, dependency_page_text, dependency_summary};
use serde::Serialize;
use std::sync::{Arc, Mutex, Weak};

type EvidenceSlot = Mutex<Arc<Evidence>>;

#[derive(Default)]
pub(super) struct Commissioned {
    producers: Vec<Arc<EvidenceSlot>>,
    delivered: bool,
}

pub(super) type Watchers = Weak<EvidenceSlot>;

pub(super) struct Evidence {
    status: Status,
    error: Option<String>,
    result: Option<(String, bool)>,
}

impl Worker {
    fn evidence(&self) -> Arc<Evidence> {
        Arc::new(Evidence {
            status: self.status,
            error: match (self.status, &self.failure_status) {
                (Status::Closed, Some(super::super::host_member_outcome::Status::Cancelled)) => None,
                _ => self.error.clone(),
            },
            result: self.result.as_ref().map(|row| (row.text.clone(), row.succeeded)),
        })
    }

    fn watch_dependency(&mut self) -> Arc<EvidenceSlot> {
        self.evidence.upgrade().unwrap_or_else(|| {
            let evidence = Arc::new(Mutex::new(self.evidence()));
            self.evidence = Arc::downgrade(&evidence);
            evidence
        })
    }

    /// Whether another worker was started with this one as a dependency.
    pub(super) fn watched(&self) -> bool {
        self.evidence.strong_count() > 0
    }

    pub(super) fn awaits(&self, producer: &Self) -> bool {
        let producer = producer.evidence.upgrade();
        producer.is_some_and(|slot| {
            self.dependencies
                .producers
                .iter()
                .any(|other| Arc::ptr_eq(other, &slot))
        })
    }

    pub(super) fn publish_dependency_evidence(&self) {
        if let Some(slot) = self.evidence.upgrade() {
            *slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.evidence();
        }
    }
}

#[derive(Debug, PartialEq)]
pub(in crate::run_engine::session) enum PageFault {
    Uncommissioned,
    Offset,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine::session) struct Page<'a> {
    name: &'a str,
    status: Status,
    succeeded: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    text: String,
    next_offset: Option<u64>,
}

impl ManagedMembers {
    pub(super) fn commission(&mut self, ids: Vec<WorkerId>) -> Result<Commissioned, Fault> {
        let producers = ids
            .into_iter()
            .map(|id| self.worker_mut(id).map(Worker::watch_dependency))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Commissioned {
            producers,
            delivered: false,
        })
    }

    pub(in crate::run_engine::session) fn has_dependencies(&self, worker: WorkerId) -> bool {
        self.worker(worker)
            .is_some_and(|worker| !worker.dependencies.producers.is_empty())
    }

    pub(in crate::run_engine::session) fn dependency_context(
        &self,
        worker: WorkerId,
        budget: usize,
    ) -> Result<Option<String>, Fault> {
        let worker = self.worker(worker).ok_or(Fault::UnknownWorker)?;
        if worker.dependencies.delivered || worker.dependencies.producers.is_empty() {
            return Ok(None);
        }
        let evidence = worker
            .dependencies
            .producers
            .iter()
            .map(|slot| snapshot(slot))
            .collect::<Vec<_>>();
        let rows = worker
            .registration
            .depends_on
            .iter()
            .zip(evidence.iter())
            .map(|(name, producer)| Dependency {
                name,
                text: producer.result.as_ref().map_or("", |(text, _)| text.as_str()),
                error: producer.error.as_deref(),
                closed_without_result: producer.result.is_none() && producer.status == Status::Closed,
            });
        Ok(dependency_summary(rows, budget))
    }

    pub(in crate::run_engine::session) fn delivered_dependencies(&mut self, worker: WorkerId) -> Result<(), Fault> {
        self.worker_mut(worker)?.dependencies.delivered = true;
        Ok(())
    }

    pub(in crate::run_engine::session) fn dependency_page<'a>(
        &self,
        worker: WorkerId,
        (name, offset): (&'a str, u64),
        budget: usize,
    ) -> Result<Page<'a>, PageFault> {
        let worker = self.worker(worker).ok_or(PageFault::Uncommissioned)?;
        let index = worker
            .registration
            .depends_on
            .iter()
            .position(|candidate| candidate == name)
            .ok_or(PageFault::Uncommissioned)?;
        let evidence = worker
            .dependencies
            .producers
            .get(index)
            .map(|slot| snapshot(slot))
            .ok_or(PageFault::Uncommissioned)?;
        let (text, succeeded) = evidence
            .result
            .as_ref()
            .map_or(("", false), |(text, success)| (text.as_str(), *success));
        let (text, next_offset) = dependency_page_text(text, offset, budget).ok_or(PageFault::Offset)?;
        Ok(Page {
            name,
            status: evidence.status,
            succeeded,
            error: evidence.error.clone(),
            text,
            next_offset,
        })
    }
}

fn snapshot(slot: &EvidenceSlot) -> Arc<Evidence> {
    Arc::clone(&slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
}

#[cfg(test)]
mod tests {
    use super::{ManagedMembers, PageFault};
    use crate::run_engine::session::managed_queue::AdmissionKind;
    use crate::run_engine::{
        Reason,
        session::managed_members::{Registration, ScopePolicy, WorkerTerminal},
    };
    use serde_json::json;

    fn registration(name: &str, depends_on: &[&str]) -> serde_json::Result<Registration> {
        serde_json::from_value(json!({
            "name": name, "agentId": name, "conversationId": name, "task": "Fixture",
            "context": "fresh", "dependsOn": depends_on,
        }))
    }

    #[test]
    fn commissioned_evidence_survives_address_reuse() -> Result<(), Box<dyn std::error::Error>> {
        let fault = |fault| format!("{fault:?}");
        let mut team = ManagedMembers::new((1, 2), false, ScopePolicy::Reject).map_err(fault)?;
        let original = team
            .admit(registration("producer", &[])?, AdmissionKind::Direct)
            .map_err(fault)?;
        team.ready().map_err(fault)?;
        let consumer = team
            .admit(registration("consumer", &["producer"])?, AdmissionKind::Queued)
            .map_err(fault)?;
        team.settle(
            original,
            WorkerTerminal {
                reason: Reason::Completed,
                error: None,
                text: "a😀éend".into(),
                completed: true,
                yielded: false,
                timeout_ms: None,
                structured: None,
            },
        )
        .map_err(fault)?;
        team.close(original).map_err(fault)?;
        team.remove(original).map_err(fault)?;
        team.admit(registration("producer", &[])?, AdmissionKind::Queued)
            .map_err(fault)?;
        assert!(team.dependency_context(consumer, 5).map_err(fault)?.is_some());
        team.delivered_dependencies(consumer).map_err(fault)?;
        assert_eq!(team.dependency_context(consumer, 5).map_err(fault)?, None);
        let page = team
            .dependency_page(consumer, ("producer", 0), 5)
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(
            serde_json::to_value(page)?,
            json!({
                "name":"producer","status":"closed","succeeded":true,"text":"a😀","nextOffset":3,
            })
        );
        let page = team
            .dependency_page(consumer, ("producer", 3), 4)
            .map_err(|error| format!("{error:?}"))?;
        assert_eq!(page.text, "éen");
        assert_eq!(page.next_offset, Some(6));
        assert!(matches!(
            team.dependency_page(consumer, ("producer", 2), 5),
            Err(PageFault::Offset)
        ));
        assert!(matches!(
            team.dependency_page(consumer, ("unrelated", 0), 5),
            Err(PageFault::Uncommissioned)
        ));
        Ok(())
    }
}
