//! Expose the program work owned by the active agent session.
use super::{AgentSessionEngine, JsonSession, TeamMemberSession, error};
use wasm_bindgen::prelude::*;
#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = "openExclusiveProgram")]
    pub fn open_exclusive_program(&mut self, id: u32) -> Result<String, JsError> {
        self.live_mut()?.open_exclusive_program(id).map_err(error)
    }

    #[wasm_bindgen(js_name = "startProgramChild")]
    pub fn start_program_child(&mut self, id: u32, input: &str, stamp: Option<String>) -> Result<String, JsError> {
        self.0
            .as_mut()
            .map_or_else(
                || JsonSession::closed_program_child(None),
                |session| session.start_program_child(id, input, stamp.as_deref()),
            )
            .map_err(error)
    }

    #[wasm_bindgen(js_name = "resumeProgramChild")]
    pub fn resume_program_child(&mut self, id: u32, input: &str, stamp: Option<String>) -> Result<String, JsError> {
        self.0
            .as_mut()
            .map_or_else(
                || JsonSession::closed_program_child(Some(input)),
                |session| session.resume_program_child(id, input, stamp.as_deref()),
            )
            .map_err(error)
    }

    #[wasm_bindgen(js_name = "observeProgramChild")]
    pub fn observe_program_child(&mut self, id: u32, input: &str) -> Result<String, JsError> {
        self.live_mut()?.observe_program_child(id, input).map_err(error)
    }

    #[wasm_bindgen(js_name = "loadProgramResult")]
    pub fn load_program_result(&mut self, id: u32, input: &str) -> Result<String, JsError> {
        self.live_mut()?.load_program_result(id, input).map_err(error)
    }

    #[wasm_bindgen(js_name = "releaseProgramResult")]
    pub fn release_program_result(&mut self, id: u32, input: &str) -> Result<bool, JsError> {
        self.live_mut()?.release_program_result(id, input).map_err(error)
    }
}

#[wasm_bindgen]
impl TeamMemberSession {
    #[wasm_bindgen(js_name = "startProgramChild")]
    pub fn start_program_child(&self, id: u32, input: &str, stamp: Option<String>) -> Result<String, JsError> {
        self.0.start_program_child(id, input, stamp.as_deref()).map_err(error)
    }

    #[wasm_bindgen(js_name = "resumeProgramChild")]
    pub fn resume_program_child(&self, id: u32, input: &str, stamp: Option<String>) -> Result<String, JsError> {
        self.0.resume_program_child(id, input, stamp.as_deref()).map_err(error)
    }

    #[wasm_bindgen(js_name = "observeProgramChild")]
    pub fn observe_program_child(&self, id: u32, input: &str) -> Result<String, JsError> {
        self.0.observe_program_child(id, input).map_err(error)
    }

    #[wasm_bindgen(js_name = "loadProgramResult")]
    pub fn load_program_result(&self, id: u32, input: &str) -> Result<String, JsError> {
        self.0.load_program_result(id, input).map_err(error)
    }

    #[wasm_bindgen(js_name = "releaseProgramResult")]
    pub fn release_program_result(&self, id: u32, input: &str) -> Result<bool, JsError> {
        self.0.release_program_result(id, input).map_err(error)
    }
}
