//! Project the counters already retained for a team snapshot.
use super::super::resident::MemberUsage;
use super::Timeline;

impl Timeline {
    // A reused address replaces a snapshot row. Only its cumulative bill
    // survives, so retaining charges does not retain old worker sessions.
    pub(super) fn retire_name(&mut self, name: &str) {
        self.members.retain(|_, member| {
            if member.attached || member.name != name {
                return true;
            }
            let Some(usage) = member.usage.take() else {
                return false;
            };
            if let Some(total) = &mut self.retired {
                total.merge(usage);
            } else {
                self.retired = Some(Box::new(usage));
            }
            false
        });
    }

    pub(in crate::run_engine::session::team_sessions) fn total(&self) -> Option<super::OwnedUsageReport> {
        self.members
            .values()
            .filter_map(|row| row.usage.clone())
            .chain(self.retired.as_deref().cloned())
            .reduce(|mut sum, row| {
                sum.merge(row);
                sum
            })
    }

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
