use crate::run_engine::error;
use ai_agent_sdk_core::run_engine::ProgramQuestion;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct ProgramQuestionHandle(ProgramQuestion);

#[wasm_bindgen]
impl ProgramQuestionHandle {
    #[wasm_bindgen(constructor)]
    pub fn new(input: &str) -> Result<ProgramQuestionHandle, JsError> {
        ProgramQuestion::new(input).map(Self).map_err(error)
    }
    pub fn request(&self) -> Result<String, JsError> {
        self.0.request().map_err(error)
    }
    pub fn receive(&mut self, input: &str) -> Result<String, JsError> {
        self.0.receive(input).map_err(error)
    }
}
