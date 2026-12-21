//! Callback identity requirements for inherited worker tools.
use super::{ManagedFault, SessionConfig, ToolRegistration};
use serde::Deserialize;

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
    ) -> Result<(), ManagedFault> {
        let lifecycle = self.unshared_hooks.iter().any(|name| {
            matches!(
                name.as_str(),
                "PreToolUse" | "PermissionRequest" | "PostToolUse" | "PostToolBatch"
            )
        });
        let missing = [
            (self.interceptors, "interceptors"),
            (self.approvals, "approvals"),
            (lifecycle, "tool lifecycle hooks"),
        ];
        if !missing.iter().any(|(missing, _)| *missing) {
            return Ok(());
        }
        let label = missing
            .into_iter()
            .filter_map(|(missing, name)| missing.then_some(name))
            .collect::<Vec<_>>()
            .join(" and ");
        if lead.tools.iter().any(ToolRegistration::inheritable) {
            return Err(ManagedFault::Argument {
                code: "TEAM_WORKER_TOOL_INHERITANCE",
                message: format!(
                    concat!(
                        "managed worker tool inheritance requires the lead's same {}; ",
                        "configure those workerSessionOptions explicitly, set inheritLeadTools: false, ",
                        "or supply worker tools/template/factory with its own policy"
                    ),
                    label
                ),
            });
        }
        Ok(())
    }
}
