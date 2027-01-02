//! Inspect the settings that will be used by the next invocation.
use super::Session;
use crate::{Error, SessionCallConfig, ToolSchema};

impl Session {
    /// Current invocation defaults. Build overrides on the returned configuration without mutating the session.
    pub fn call_config(&self) -> &SessionCallConfig {
        &self.resources.requests
    }

    /// Projected tool definitions including the session's installed controls.
    /// Dynamic sources are refreshed on the next run.
    pub fn effective_catalog(&self) -> &[ToolSchema] {
        self.call_config().tools()
    }

    /// Skill summaries, team instructions and optional extra text before adding the mode suffix.
    pub fn system_instructions(&self, additional: Option<&str>) -> Result<String, Error> {
        self.state.system_instructions(self.call_config(), additional)
    }
}

impl Session {
    /// Last published outcome. A refusal leaves it unchanged and a reset clears it.
    pub fn last_outcome(&self) -> Option<&crate::AgentRunOutcome> {
        self.state.last_outcome()
    }
}
