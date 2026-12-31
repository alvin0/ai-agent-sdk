use super::TeamMemberSession;
use super::{AgentSessionEngine, error};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = reachHistory)]
    pub fn reach_history(&mut self, event: &str) -> Result<(), JsError> {
        self.with_journal(|session| session.reach_history(event))
    }

    /// Advance one skill hook wave. No skills are assumed active.
    #[wasm_bindgen(js_name = skillLifecycle)]
    pub fn skill_lifecycle(&mut self, input: &str) -> Result<String, JsError> {
        self.live_mut()?.skill_lifecycle(input).map_err(error)
    }

    #[wasm_bindgen(js_name = endLifecycle)]
    pub fn end_lifecycle(&mut self, input: &str) -> Result<String, JsError> {
        self.live_mut()?.end_lifecycle(input).map_err(error)
    }

    #[wasm_bindgen(js_name = finishLifecycle)]
    pub fn finish_lifecycle(&mut self, receipt: &str) -> Result<String, JsError> {
        self.live_mut()?.finish_lifecycle(receipt).map_err(error)
    }
}

#[wasm_bindgen]
impl TeamMemberSession {
    #[wasm_bindgen(js_name = reachHistory)]
    pub fn reach_history(&self, event: &str) -> Result<(), JsError> {
        self.0.reach_history(event).map_err(error)
    }

    #[wasm_bindgen(js_name = closedCheckpoint)]
    pub fn closed_checkpoint(&self) -> Result<String, JsError> {
        self.0.closed_checkpoint().map_err(error)
    }

    /// Advance one skill hook wave. No skills are assumed active.
    #[wasm_bindgen(js_name = skillLifecycle)]
    pub fn skill_lifecycle(&self, input: &str) -> Result<String, JsError> {
        self.0.skill_lifecycle(input).map_err(error)
    }

    #[wasm_bindgen(js_name = endLifecycle)]
    pub fn end_lifecycle(&self, input: &str) -> Result<String, JsError> {
        self.0.end_lifecycle(input).map_err(error)
    }

    #[wasm_bindgen(js_name = finishLifecycle)]
    pub fn finish_lifecycle(&self, receipt: &str) -> Result<String, JsError> {
        self.0.finish_lifecycle(receipt).map_err(error)
    }
}
