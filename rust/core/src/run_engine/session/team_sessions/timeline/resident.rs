//! Project the counters already retained for a team snapshot.
use super::super::resident::MemberUsage;
use super::Timeline;

impl Timeline {
    pub(in crate::run_engine::session::team_sessions) fn usage(&self) -> Vec<MemberUsage> {
        self.members
            .values()
            .map(|row| {
                let (usage, authoritative) = row.usage.as_ref().map(|report| report.counters()).unwrap_or_default();
                MemberUsage {
                    name: row.name.clone(),
                    attached: row.attached,
                    runs: row.runs,
                    model_calls: row.model_calls,
                    usage,
                    authoritative,
                }
            })
            .collect()
    }
}
