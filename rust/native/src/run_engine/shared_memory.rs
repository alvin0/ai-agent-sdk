use super::AgentSessionEngine;
use crate::binding_error;
use ai_agent_sdk_core::run_engine::JsonMemory;
use napi::Result;
use napi_derive::napi;

#[napi]
pub struct RunMemoryHandle(JsonMemory);

#[napi]
impl RunMemoryHandle {
    #[napi(constructor)]
    pub fn new(input: String) -> Result<Self> {
        JsonMemory::new(&input).map(Self).map_err(binding_error)
    }

    #[napi]
    pub fn memory_snapshot(&self) -> Result<String> {
        self.0.snapshot().map_err(binding_error)
    }

    #[napi]
    pub fn memory_remember(&self, input: String) -> Result<String> {
        self.0.remember(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_forget(&self, id: String) -> Result<bool> {
        self.0.forget(&id).map_err(binding_error)
    }

    #[napi]
    pub fn memory_capture(&self, input: String) -> Result<String> {
        self.0.capture(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_rewrite(&self, input: String) -> Result<()> {
        self.0.rewrite(&input).map_err(binding_error)
    }

    #[napi]
    pub fn memory_render(&self, max_chars: f64) -> Result<String> {
        self.0.render(max_chars).map_err(binding_error)
    }
}

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn attach_memory(&mut self, handle: &RunMemoryHandle) -> Result<()> {
        self.live_mut()?.attach_memory(&handle.0).map_err(binding_error)
    }
}
