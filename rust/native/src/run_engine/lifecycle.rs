use super::AgentSessionEngine;
use super::TeamMemberSession;
use crate::binding_error;
use napi::Result;
use napi_derive::napi;

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn reach_history(&mut self, event: String) -> Result<()> {
        self.with_journal(|session| session.reach_history(&event))
    }

    /// Advance one skill hook wave. No skills are assumed active.
    #[napi]
    pub fn skill_lifecycle(&mut self, input: String) -> Result<String> {
        self.live_mut()?.skill_lifecycle(&input).map_err(binding_error)
    }

    #[napi]
    pub fn end_lifecycle(&mut self, input: String) -> Result<String> {
        self.live_mut()?.end_lifecycle(&input).map_err(binding_error)
    }

    #[napi]
    pub fn finish_lifecycle(&mut self, receipt: String) -> Result<String> {
        self.live_mut()?.finish_lifecycle(&receipt).map_err(binding_error)
    }
}

#[napi]
impl TeamMemberSession {
    #[napi]
    pub fn reach_history(&self, event: String) -> Result<()> {
        self.0.reach_history(&event).map_err(binding_error)
    }

    #[napi]
    pub fn closed_checkpoint(&self) -> Result<String> {
        self.0.closed_checkpoint().map_err(binding_error)
    }

    /// Advance one skill hook wave. No skills are assumed active.
    #[napi]
    pub fn skill_lifecycle(&self, input: String) -> Result<String> {
        self.0.skill_lifecycle(&input).map_err(binding_error)
    }

    #[napi]
    pub fn end_lifecycle(&self, input: String) -> Result<String> {
        self.0.end_lifecycle(&input).map_err(binding_error)
    }

    #[napi]
    pub fn finish_lifecycle(&self, receipt: String) -> Result<String> {
        self.0.finish_lifecycle(&receipt).map_err(binding_error)
    }
}
