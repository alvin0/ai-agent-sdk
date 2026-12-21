//! Charge summary usage to the run report and to the compaction operation.
use crate::run_engine::{
    maintenance_rounds::Receipt,
    report::{ModelRecord, OperationTally, Status},
    usage::{Usage, UsageEvidence},
};

#[derive(Default)]
pub(in crate::run_engine::session) struct Accounting {
    reported: Option<Usage>,
    pub(in crate::run_engine::session) operations: OperationTally,
}

impl Accounting {
    pub(super) fn summary(&mut self, model: &ModelRecord) {
        self.reported
            .get_or_insert_with(Usage::default)
            .add(Some(&model.reported));
    }

    pub(super) fn settle(&mut self, receipt: &Receipt) {
        let status = match receipt {
            Receipt::Committed(_) => Status::Success,
            Receipt::Failed => Status::Error,
            Receipt::Skipped => return,
        };
        self.operations.record(status);
    }

    pub(super) fn abort(&mut self) {
        self.operations.record(Status::Aborted);
    }

    pub(in crate::run_engine::session) fn usage(&self) -> Option<UsageEvidence> {
        self.reported.as_ref().map(Usage::finish)
    }
}
