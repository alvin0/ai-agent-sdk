//! Move detached tool continuations without borrowing the main run engine.
use super::{AgentRunEngine, AgentSessionEngine, TeamMemberSession};
use crate::binding_error;
use ai_agent_sdk_core::run_engine::Detached;
use napi::Result;
use napi_derive::napi;

#[napi]
pub struct DetachedAroundEngine(Detached);

#[napi]
impl DetachedAroundEngine {
    #[napi]
    pub fn resume(&mut self, input: String) -> Result<String> {
        self.0.resume(&input).map_err(binding_error)
    }
}

#[napi]
impl AgentRunEngine {
    #[napi]
    pub fn take_detached_around(&mut self, id: f64) -> Result<DetachedAroundEngine> {
        self.0
            .take_detached_around(id)
            .map(DetachedAroundEngine)
            .map_err(binding_error)
    }
}

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn take_detached_around(&mut self, id: f64) -> Result<DetachedAroundEngine> {
        self.live_mut()?
            .take_detached_around(id)
            .map(DetachedAroundEngine)
            .map_err(binding_error)
    }
}

#[napi]
impl TeamMemberSession {
    #[napi]
    pub fn take_detached_around(&self, id: f64) -> Result<DetachedAroundEngine> {
        self.0
            .take_detached_around(id)
            .map(DetachedAroundEngine)
            .map_err(binding_error)
    }
}
