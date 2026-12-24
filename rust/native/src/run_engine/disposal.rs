//! Reclaim a closed session independently of the JavaScript wrapper lifetime.
use super::{AgentSessionEngine, JsonSession, Result, binding_error};
use ai_agent_sdk_core::run_engine::image_text;
use napi_derive::napi;

impl AgentSessionEngine {
    pub(super) fn live(&self) -> Result<&JsonSession> {
        image_text::idle().map_err(binding_error)?;
        self.0.as_ref().ok_or_else(|| binding_error("Closed agent session"))
    }

    pub(super) fn live_mut(&mut self) -> Result<&mut JsonSession> {
        image_text::idle().map_err(binding_error)?;
        self.0.as_mut().ok_or_else(|| binding_error("Closed agent session"))
    }
}

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn closed_checkpoint(&mut self) -> Result<String> {
        let checkpoint = self.with_journal(|session| session.closed_checkpoint())?;
        self.0 = None;
        self.1 = None;
        Ok(checkpoint)
    }
}
