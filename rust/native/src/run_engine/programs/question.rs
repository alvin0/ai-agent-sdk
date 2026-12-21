use crate::binding_error;
use ai_agent_sdk_core::run_engine::ProgramQuestion;
use napi::Result;
use napi_derive::napi;

#[napi]
pub struct ProgramQuestionHandle(ProgramQuestion);

#[napi]
impl ProgramQuestionHandle {
    #[napi(constructor)]
    pub fn new(input: String) -> Result<Self> {
        ProgramQuestion::new(&input).map(Self).map_err(binding_error)
    }
    #[napi]
    pub fn request(&self) -> Result<String> {
        self.0.request().map_err(binding_error)
    }
    #[napi]
    pub fn receive(&mut self, input: String) -> Result<String> {
        self.0.receive(&input).map_err(binding_error)
    }
}
