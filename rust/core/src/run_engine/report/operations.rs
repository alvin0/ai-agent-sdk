//! Count observed operations without changing the run's terminal evidence.
use super::{Delivery, ModelRecord, Status};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::run_engine) struct OperationTally {
    total: u64,
    success: u64,
    error: u64,
    aborted: u64,
    rejected: u64,
    unknown: u64,
}

impl OperationTally {
    pub(in crate::run_engine) const fn total(&self) -> u64 {
        self.total
    }

    pub(in crate::run_engine) fn record_successes(&mut self, count: u64) {
        self.total += count;
        self.success += count;
    }

    pub(in crate::run_engine) fn reject_uncommitted_successes(
        &mut self,
        count: u64,
    ) -> Result<(), super::super::Fault> {
        self.success = self
            .success
            .checked_sub(count)
            .ok_or(super::super::Fault::CompletionOrder)?;
        self.error += count;
        Ok(())
    }

    pub(in crate::run_engine) fn record(&mut self, status: Status) {
        self.total += 1;
        match status {
            Status::Success => self.success += 1,
            Status::Error => self.error += 1,
            Status::Aborted => self.aborted += 1,
            Status::Rejected => self.rejected += 1,
            Status::Unknown => self.unknown += 1,
        }
    }
}

#[derive(Default, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(in crate::run_engine) struct OperationCounts {
    turn: OperationTally,
    model_call: OperationTally,
    provider_attempt: OperationTally,
    pub(in crate::run_engine) tool: OperationTally,
    compaction: OperationTally,
    hook: OperationTally,
    user_input: OperationTally,
    skill: OperationTally,
    memory: OperationTally,
    credential: OperationTally,
    integration: OperationTally,
}

impl OperationCounts {
    /// Team-internal observation receives each operation's start and end. The
    /// underlying disabled port rejects those captures, including the run pair.
    pub(in crate::run_engine) fn detached_team_delivery(&self) -> Delivery {
        let operations = [
            &self.turn,
            &self.model_call,
            &self.tool,
            &self.provider_attempt,
            &self.compaction,
            &self.hook,
            &self.user_input,
            &self.skill,
            &self.memory,
            &self.credential,
            &self.integration,
        ];
        let rejected_critical = operations
            .iter()
            .map(|operation| operation.total)
            .sum::<u64>()
            .saturating_add(1)
            .saturating_mul(2);
        Delivery::detached_team(rejected_critical)
    }

    pub(in crate::run_engine) fn report(
        status: Status,
        model_calls: &[ModelRecord],
        [tool, hook, memory, user_input, compaction]: [OperationTally; 5],
    ) -> Self {
        let mut counts = Self {
            tool,
            hook,
            memory,
            user_input,
            compaction,
            ..Self::default()
        };
        counts.turn.record(status);
        counts.skill.record(Status::Success);
        counts.add_models(model_calls);
        counts
    }

    pub(in crate::run_engine) fn maintenance(model_calls: &[ModelRecord], status: Status) -> Self {
        let mut counts = Self::default();
        counts.compaction.record(status);
        counts.add_models(model_calls);
        counts
    }

    fn add_models(&mut self, model_calls: &[ModelRecord]) {
        for call in model_calls {
            self.model_call.record(call.status);
            for attempt in &call.attempts {
                self.provider_attempt.record(attempt.status);
            }
        }
    }
}
