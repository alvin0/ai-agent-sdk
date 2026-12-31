//! Application team methods may replace controls or add ordinary tools.
use super::{Coordinator, JsonSession, ManagedFault, MemberId, managed_catalog::Surface};
use crate::run_engine::{AgentRun, protocol::ToolRegistration, session::commands::CallerTool, wire::WireFault};
use std::sync::Arc;

impl Coordinator {
    pub(super) fn public_name(&self, name: &str) -> bool {
        self.catalog.public(true).any(|(_, tool)| tool.name == name)
    }

    pub(in crate::run_engine::session::team_sessions) fn install_caller_tools(
        &mut self,
        member: MemberId,
        session: &mut JsonSession,
        tools: &[CallerTool],
    ) -> Result<(), ManagedFault> {
        let legacy = matches!(self.model_tool_surface, Surface::Legacy);
        let mut additions = Vec::new();
        let catalog = Arc::make_mut(&mut session.tool_catalog);
        if legacy && !self.caller_tools.contains_key(&member) {
            catalog.retain(|name, entry| {
                entry.control.is_none() || !self.public_name(name) || tools.iter().any(|row| row.schema.name == *name)
            });
        }
        for tool in tools {
            let name = &tool.schema.name;
            match catalog.get_mut(name) {
                Some(entry) if self.public_name(name) => {
                    let caller = tool.hosted.then_some((None, true));
                    let managed = || Ok::<_, ManagedFault>((entry.control, entry.classify));
                    (entry.control, entry.classify) = crate::team::worker_launch::control(caller, managed)?;
                }
                None if legacy && tool.hosted => additions.push(ToolRegistration::Name(name.clone())),
                _ => {}
            }
        }
        session.tool_catalog = AgentRun::extend_catalog(&session.tool_catalog, additions).map_err(WireFault::Run)?;
        if legacy {
            let schemas = tools.iter().map(|entry| entry.schema.clone()).collect();
            self.caller_tools.insert(member, schemas);
        }
        Ok(())
    }
}
