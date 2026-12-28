//! Publish the same disclosed tool descriptors used by the model request.
use super::super::super::JsonTeamSessions;
use super::super::{ManagedFault, MemberId, Schema};
use crate::run_engine::{
    Fault,
    wire::{WireFault, encode},
};
use crate::team::managed_catalog::Tool;
use serde::Serialize;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Entry<'a> {
    tool: Tool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    budget_exempt: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    concurrent: bool,
    indent: Option<u8>,
    handler: &'static str,
    schema: &'a Schema,
}

impl<'a> Entry<'a> {
    fn new((tool, schema): (Tool, &'a Schema), attached: bool, legacy: bool) -> Self {
        Self {
            tool,
            schema,
            budget_exempt: tool.budget_exempt(),
            indent: (!matches!(tool, Tool::SpawnBatch | Tool::Send)
                && (legacy || !matches!(tool, Tool::Spawn | Tool::Close | Tool::Wait)))
            .then_some(2),
            handler: if attached && matches!(tool, Tool::Progress) {
                "progress"
            } else {
                "control"
            },
            concurrent: tool.concurrent(),
        }
    }
}

impl JsonTeamSessions {
    pub fn control_catalog(
        &self,
        member: f64,
        public: Option<bool>,
        reporting: Option<bool>,
    ) -> Result<String, ManagedFault> {
        let member = MemberId::from_js(member)?;
        self.session(member)?;
        let owner = self.0.managed.as_ref().ok_or(WireFault::Run(Fault::InvalidConfig))?;
        use crate::team::managed_catalog::Access;
        let access = match (owner.tool_access(member), reporting.unwrap_or(false)) {
            (Access::Full, true) => Access::Reporting,
            (access, _) => access,
        };
        let attached = member == MemberId::LEAD && public.is_none() && reporting.is_none();
        let legacy = owner.model_tool_surface == crate::team::managed_catalog::Surface::Legacy;
        let entries: Vec<Entry<'_>> = match public {
            Some(full) => owner
                .catalog
                .public(full)
                .filter(|(tool, _)| !tool.is_memory() || owner.memory_allowed(member))
                .map(|row| Entry::new(row, attached, legacy))
                .collect(),
            None => owner
                .catalog
                .visible(access)
                .filter(|(tool, _)| !tool.is_memory() || owner.memory_allowed(member))
                .map(|row| Entry::new(row, attached, legacy))
                .collect(),
        };
        Ok(encode(&entries)?)
    }
}
