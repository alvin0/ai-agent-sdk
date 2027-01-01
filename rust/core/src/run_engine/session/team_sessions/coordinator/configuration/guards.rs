//! Callback identity requirements for inherited worker tools.
use super::{ManagedFault, SessionConfig};
use serde::Deserialize;

pub(super) const UNSHARED: &str = "TEAM_WORKER_TOOL_INHERITANCE";

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::run_engine::session::team_sessions) struct WorkerGuards {
    #[serde(default)]
    interceptors: bool,
    #[serde(default)]
    approvals: bool,
    #[serde(default)]
    unshared_hooks: Vec<String>,
}

impl WorkerGuards {
    pub(in crate::run_engine::session::team_sessions) fn check(
        &self,
        lead: &SessionConfig,
        lead_only: &std::collections::BTreeSet<String>,
    ) -> Result<(), ManagedFault> {
        let lifecycle = self.unshared_hooks.iter().any(|name| {
            matches!(
                name.as_str(),
                "PreToolUse" | "PermissionRequest" | "PostToolUse" | "PostToolBatch"
            )
        });
        if let Some(message) = crate::team::missing_worker_guards(self.interceptors, self.approvals, lifecycle)
            && lead.tools.iter().any(|tool| tool.inheritable(lead_only))
        {
            return Err(ManagedFault::Roster {
                code: UNSHARED,
                message,
            });
        }
        Ok(())
    }
}
