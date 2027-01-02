//! Count observed operations without changing the run's terminal evidence.
use super::{Delivery, ModelRecord, Status};
use serde::Serialize;

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
/// Settled operations in one category. All counters start at zero.
pub struct OperationTally {
    /// Operations opened.
    pub total: u64,
    /// Successful completions.
    pub success: u64,
    /// Failed operations.
    pub error: u64,
    /// Cancellations.
    pub aborted: u64,
    /// Refused operations.
    pub rejected: u64,
    /// No known terminal status.
    pub unknown: u64,
}

impl OperationTally {
    pub(in crate::run_engine) const fn total(&self) -> u64 {
        self.total
    }

    /// Operations of which nobody knows the end.
    pub(in crate::run_engine) const fn open(&self) -> u64 {
        self.unknown
    }

    pub(in crate::run_engine) const fn aborted(&self) -> u64 {
        self.aborted
    }

    pub(in crate::run_engine) fn record_successes(&mut self, count: u64) {
        self.total += count;
        self.success += count;
    }

    /// The operation that counted last as a success ended in another way.
    pub(in crate::run_engine) fn change_last(&mut self, status: Status) {
        self.forget_last();
        self.record(status);
    }

    /// The operation that counted last as a success did not run.
    pub(in crate::run_engine) fn forget_last(&mut self) {
        self.total = self.total.saturating_sub(1);
        self.success = self.success.saturating_sub(1);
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

/// What a run counted before its report.
#[derive(Default)]
pub(in crate::run_engine) struct Tallies {
    pub(in crate::run_engine) tools: OperationTally,
    pub(in crate::run_engine) hooks: OperationTally,
    pub(in crate::run_engine) memory: OperationTally,
    pub(in crate::run_engine) approvals: OperationTally,
    pub(in crate::run_engine) reached: crate::run_engine::hook_count::Reached,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "kebab-case")]
/// Per-category totals at the end of the run.
pub struct OperationCounts {
    pub(super) turn: OperationTally,
    pub(super) model_call: OperationTally,
    pub(super) provider_attempt: OperationTally,
    pub(in crate::run_engine) tool: OperationTally,
    pub(super) compaction: OperationTally,
    pub(super) hook: OperationTally,
    pub(super) user_input: OperationTally,
    pub(super) skill: OperationTally,
    pub(super) memory: OperationTally,
    pub(super) credential: OperationTally,
    pub(super) integration: OperationTally,
}

/// How far a run came before its first step.
#[derive(Clone, Copy, Default)]
pub(in crate::run_engine) struct Opened {
    pub(in crate::run_engine) skills: Option<Status>,
    /// The consumer may see the run.
    pub(in crate::run_engine) events: bool,
    pub(in crate::run_engine) turn: bool,
    /// The caller had aborted before, so the turn gets no step.
    pub(in crate::run_engine) cut_off: bool,
    pub(in crate::run_engine) surface: crate::run_engine::session_stream::Surface,
}

impl Opened {
    /// The run ended between its preparation and its turn.
    pub(in crate::run_engine) fn refused_input(self) -> bool {
        !self.turn && self.skills == Some(Status::Success)
    }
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

    /// A run can end before its skills are ready or before its turn.
    pub(in crate::run_engine) fn report(
        (skills, turn): (Option<Status>, Option<Status>),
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
        if let Some(status) = turn {
            counts.turn.record(status);
        }
        if let Some(status) = skills {
            counts.skill.record(status);
        }
        counts.add_models(model_calls);
        counts
    }

    /// The operations of a run that ended before its turn.
    pub(in crate::run_engine) fn before_turn(hook: OperationTally, loaded_skills: bool) -> Self {
        let mut counts = Self {
            hook,
            ..Self::default()
        };
        if loaded_skills {
            counts.skill.record(Status::Success);
        }
        counts
    }

    /// The run ended because its skills did not load.
    pub(in crate::run_engine) fn unprepared(hook: OperationTally, skills: Status) -> Self {
        let mut counts = Self::before_turn(hook, false);
        counts.skill.record(skills);
        counts
    }

    pub(in crate::run_engine) fn maintenance(mut self, model_calls: &[ModelRecord], status: Status) -> Self {
        self.compaction.record(status);
        self.add_models(model_calls);
        self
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
