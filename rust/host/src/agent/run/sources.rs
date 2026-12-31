//! Bind application-owned tool snapshots to the next model and program requests.
use super::Session;
use crate::{Error, SessionBuilder, ToolSourceSnapshot, core::run_engine::agent::sources::SourceChange};

impl SessionBuilder {
    /// Capture a tool source for an agent or standalone program host. No sources are installed by default.
    pub fn tool_source(mut self, source: ToolSourceSnapshot) -> Result<Self, Error> {
        SourceChange::Register(source).configure(&mut self.agent.definition, &mut self.agent.tools)?;
        Ok(self)
    }
}

impl Session {
    /// Install or replace one source between turns. Invalid snapshots leave all prior tools intact.
    pub fn register_tool_source(&mut self, source: ToolSourceSnapshot) -> Result<(), Error> {
        self.update_source(SourceChange::Register(source)).map(drop)
    }

    /// Withdraw a registered source. Returns false when it was already absent.
    pub fn remove_tool_source(&mut self, id: &str) -> Result<bool, Error> {
        self.update_source(SourceChange::Remove(id))
    }

    fn update_source(&mut self, change: SourceChange<'_>) -> Result<bool, Error> {
        let host = &mut self.resources;
        self.state.update_source(change, &mut host.requests, &mut host.tools)
    }
}
