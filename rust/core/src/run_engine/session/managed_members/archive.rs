//! Retain results by execution identity when a public address is released.
use super::{ManagedMembers, Worker, WorkerId};
use std::collections::{BTreeMap, VecDeque};

const MAX_ARCHIVE: usize = 256;

#[derive(Default)]
pub(super) struct Archive {
    records: BTreeMap<WorkerId, Worker>,
    addresses: BTreeMap<String, WorkerId>,
    order: VecDeque<WorkerId>,
}

impl Archive {
    pub(super) fn keep(&mut self, id: WorkerId, mut worker: Worker) {
        if worker.result.is_none() && worker.error.is_none() {
            return;
        }
        worker.registration.task = String::new();
        worker.registration.writes = Vec::new();
        worker.registration.depends_on = Vec::new();
        worker.dependencies = super::dependencies::Commissioned::default();
        worker.warnings = Vec::new();
        self.addresses.insert(worker.registration.name.clone(), id);
        self.records.insert(id, worker);
        self.order.push_back(id);
        if self.order.len() > MAX_ARCHIVE
            && let Some(old) = self.order.pop_front()
            && let Some(worker) = self.records.remove(&old)
            && self.addresses.get(&worker.registration.name) == Some(&old)
        {
            self.addresses.remove(&worker.registration.name);
        }
    }

    pub(super) fn by_id(&self, id: WorkerId) -> Option<&Worker> {
        self.records.get(&id)
    }

    fn by_name(&self, name: &str) -> Option<(WorkerId, &Worker)> {
        let id = *self.addresses.get(name)?;
        self.by_id(id).map(|worker| (id, worker))
    }
}

impl ManagedMembers {
    pub(in crate::run_engine::session) fn archived(&self, name: &str) -> Option<(WorkerId, &Worker)> {
        self.archive.by_name(name)
    }
}
