//! Optional role presets and the standalone delegation prompt.
use super::{DelegationMode, SpawnContext, WorkerRole};
use std::collections::BTreeSet;

pub use crate::team::guidance_text::{DELEGATION_STRATEGY, MANAGED_DELEGATION_RUNTIME};

/// Compose host guidance for the selected mode. The default mode is proactive.
pub fn build_delegation_strategy(mode: DelegationMode) -> String {
    mode.strategy(DELEGATION_STRATEGY)
}

/// Opt in to explorer, worker and reviewer roles. The explorer and reviewer can use only
/// the supplied read-only tools. Supply an empty iterator to omit application tools for both.
pub fn managed_agent_role_presets(read_only_tools: impl IntoIterator<Item = impl Into<String>>) -> Vec<WorkerRole> {
    let tools = read_only_tools.into_iter().map(Into::into).collect::<BTreeSet<_>>();
    vec![
        WorkerRole {
            when_to_use: Some("An independent question can be answered without editing files.".into()),
            instructions: Some("Inspect and report evidence with file references. Do not modify the workspace.".into()),
            tools: Some(tools.clone()),
            ..WorkerRole::new("explorer", "Read-only investigation and evidence gathering.")
        },
        WorkerRole {
            when_to_use: Some("A concrete implementation can run in parallel with disjoint writes.".into()),
            ..WorkerRole::new(
                "worker",
                "Implement and verify a bounded task within its assigned write scope.",
            )
        },
        WorkerRole {
            when_to_use: Some("An artifact exists and needs an independent correctness check.".into()),
            instructions: Some(
                "Review independently. Report actionable findings with evidence; do not edit files.".into(),
            ),
            tools: Some(tools),
            context: Some(SpawnContext::Fresh),
            ..WorkerRole::new("reviewer", "Read-only review with fresh context.")
        },
    ]
}
