//! Move detached tool continuations without borrowing the main run engine.
use super::error;
use super::{AgentRunEngine, AgentSessionEngine, TeamMemberSession};
use ai_agent_sdk_core::run_engine::Detached;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct DetachedAroundEngine(Detached);

#[wasm_bindgen]
impl DetachedAroundEngine {
    pub fn resume(&mut self, input: &str) -> Result<String, JsError> {
        self.0.resume(input).map_err(error)
    }
}

#[wasm_bindgen]
impl AgentRunEngine {
    #[wasm_bindgen(js_name = "takeDetachedAround")]
    pub fn take_detached_around(&mut self, id: f64) -> Result<DetachedAroundEngine, JsError> {
        self.0.take_detached_around(id).map(DetachedAroundEngine).map_err(error)
    }
}

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = "takeDetachedAround")]
    pub fn take_detached_around(&mut self, id: f64) -> Result<DetachedAroundEngine, JsError> {
        self.live_mut()?
            .take_detached_around(id)
            .map(DetachedAroundEngine)
            .map_err(error)
    }
}

#[wasm_bindgen]
impl TeamMemberSession {
    #[wasm_bindgen(js_name = "takeDetachedAround")]
    pub fn take_detached_around(&self, id: f64) -> Result<DetachedAroundEngine, JsError> {
        self.0.take_detached_around(id).map(DetachedAroundEngine).map_err(error)
    }
}
