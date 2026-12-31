use super::Team;
/// Cumulative usage for a team member, including runs preceding a wake.
#[derive(Clone, Debug)]
pub struct MemberUsage {
    /// Member address.
    pub name: String,
    /// Whether this member is still attached to the team.
    pub attached: bool,
    /// Number of runs recorded.
    pub runs: u64,
    /// Number of model calls recorded.
    pub model_calls: u64,
    /// Reported prompt, output and total token counts.
    pub usage: crate::run_engine::agent::Usage,
    /// Whether the provider supplied complete, valid usage.
    pub authoritative: bool,
}

impl Team {
    /// Usage in admission order, including members retained after a close.
    pub fn usage(&self) -> Vec<MemberUsage> {
        self.state
            .0
            .managed
            .as_ref()
            .map(|owner| owner.timeline.usage())
            .unwrap_or_default()
    }
}

/// The aggregate bill for the lead and all admitted members, including closed workers.
#[derive(Clone, Debug)]
pub struct TeamUsage {
    /// Reported counters across all completed and interrupted runs.
    pub usage: crate::run_engine::agent::Usage,
    /// True when every included attempt has complete provider accounting.
    /// If false, the known counters remain useful, but may omit charges.
    /// Do not use a partial total as the final price of the team's work.
    pub authoritative: bool,
}

impl Team {
    /// Account for each member once, even when a handle outlives its worker.
    pub fn total_usage(&self) -> TeamUsage {
        let report = self.state.0.managed.as_ref().and_then(|owner| owner.timeline.total());
        if let Some(report) = report {
            let (usage, authoritative) = report.counters();
            return TeamUsage { usage, authoritative };
        }
        let empty = crate::run_engine::usage::Usage::default().finish();
        TeamUsage {
            usage: (&empty.reported).into(),
            authoritative: empty.authoritative,
        }
    }
}
