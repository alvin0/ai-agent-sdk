//! Expose the program work owned by the active agent session.
use super::{AgentSessionEngine, JsonSession, Result, TeamMemberSession, binding_error};
use napi_derive::napi;
#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn open_exclusive_program(&mut self, id: u32) -> Result<String> {
        self.live_mut()?.open_exclusive_program(id).map_err(binding_error)
    }

    #[napi]
    pub fn start_program_child(&mut self, id: u32, input: String, stamp: Option<String>) -> Result<String> {
        self.0
            .as_mut()
            .map_or_else(
                || JsonSession::closed_program_child(None),
                |session| session.start_program_child(id, &input, stamp.as_deref()),
            )
            .map_err(binding_error)
    }

    #[napi]
    pub fn resume_program_child(&mut self, id: u32, input: String, stamp: Option<String>) -> Result<String> {
        self.0
            .as_mut()
            .map_or_else(
                || JsonSession::closed_program_child(Some(&input)),
                |session| session.resume_program_child(id, &input, stamp.as_deref()),
            )
            .map_err(binding_error)
    }

    #[napi]
    pub fn observe_program_child(&mut self, id: u32, input: String) -> Result<String> {
        self.live_mut()?
            .observe_program_child(id, &input)
            .map_err(binding_error)
    }

    #[napi]
    pub fn load_program_result(&mut self, id: u32, input: String) -> Result<String> {
        self.live_mut()?.load_program_result(id, &input).map_err(binding_error)
    }

    #[napi]
    pub fn release_program_result(&mut self, id: u32, input: String) -> Result<bool> {
        self.live_mut()?
            .release_program_result(id, &input)
            .map_err(binding_error)
    }
}

#[napi]
impl TeamMemberSession {
    #[napi]
    pub fn start_program_child(&self, id: u32, input: String, stamp: Option<String>) -> Result<String> {
        self.0
            .start_program_child(id, &input, stamp.as_deref())
            .map_err(binding_error)
    }

    #[napi]
    pub fn resume_program_child(&self, id: u32, input: String, stamp: Option<String>) -> Result<String> {
        self.0
            .resume_program_child(id, &input, stamp.as_deref())
            .map_err(binding_error)
    }

    #[napi]
    pub fn observe_program_child(&self, id: u32, input: String) -> Result<String> {
        self.0.observe_program_child(id, &input).map_err(binding_error)
    }

    #[napi]
    pub fn load_program_result(&self, id: u32, input: String) -> Result<String> {
        self.0.load_program_result(id, &input).map_err(binding_error)
    }

    #[napi]
    pub fn release_program_result(&self, id: u32, input: String) -> Result<bool> {
        self.0.release_program_result(id, &input).map_err(binding_error)
    }
}
