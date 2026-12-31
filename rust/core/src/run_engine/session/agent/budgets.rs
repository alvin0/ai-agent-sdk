//! Tool declarations that affect scheduling and output retention, but never reach a provider.
use super::{Definition, Error, ToolSchema};
use crate::tool_output::spill::read;
use std::sync::Arc;

/// Per-tool limits. Default tools are charged and inherit the turn's result limit.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ToolBudget {
    /// Maximum estimated tokens for this result. Defaults to the turn limit.
    pub max_output_tokens: Option<u32>,
    /// Exclude the call from the tool count. False by default.
    pub exempt: bool,
    /// Allow the same batch to submit a deep-mode self-check. False by default.
    pub completion_exempt: bool,
    /// Wait for a person under the tool's own timeout. False by default.
    pub awaits_person: bool,
}

impl ToolBudget {
    /// Reading an earlier result never consumes another exploration call.
    pub const fn reader() -> Self {
        Self {
            max_output_tokens: None,
            exempt: true,
            completion_exempt: false,
            awaits_person: false,
        }
    }
}

impl Definition {
    pub(super) fn uses_spill_store(&self) -> bool {
        self.limits
            .tool_result_overflow
            .unwrap_or_default()
            .uses_store(self.spill_tool_output)
    }

    /// Replace the ordered catalog and the corresponding budgets. Empty by default.
    pub fn catalog(&mut self, tools: impl Iterator<Item = (ToolSchema, ToolBudget)>) {
        self.tool_budgets.clear();
        self.tools = tools
            .map(|(schema, budget)| {
                if budget != ToolBudget::default() {
                    self.tool_budgets.insert(schema.name.clone(), budget);
                }
                schema
            })
            .collect();
    }

    /// Append the spill reader after checking for a reserved-name conflict.
    pub fn install_reader(&mut self) -> Result<(), Error> {
        let schema = read::schema(read::PAGE_SIZE);
        read::reserved(self.tools.iter().any(|tool| tool.name == schema.name)).map_err(Error::config)?;
        self.tool_budgets.insert(schema.name.clone(), ToolBudget::reader());
        self.tools = Arc::from_iter(self.tools.iter().cloned().chain([schema]));
        self.spill_tool_output = true;
        Ok(())
    }

    pub(super) fn budget(&self, schema: &ToolSchema) -> ToolBudget {
        self.tool_budgets.get(&schema.name).copied().unwrap_or_default()
    }
}
