use super::{AgentSessionEngine, error};
use ai_agent_sdk_core::run_engine::JsonMemory;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct RunMemoryHandle(JsonMemory);

#[wasm_bindgen]
impl RunMemoryHandle {
    #[wasm_bindgen(constructor)]
    pub fn new(input: &str) -> Result<RunMemoryHandle, JsError> {
        JsonMemory::new(input).map(Self).map_err(error)
    }

    #[wasm_bindgen(js_name = memorySnapshot)]
    pub fn memory_snapshot(&self) -> Result<String, JsError> {
        self.0.snapshot().map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRemember)]
    pub fn memory_remember(&self, input: &str) -> Result<String, JsError> {
        self.0.remember(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryForget)]
    pub fn memory_forget(&self, id: &str) -> Result<bool, JsError> {
        self.0.forget(id).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryCapture)]
    pub fn memory_capture(&self, input: &str) -> Result<String, JsError> {
        self.0.capture(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRewrite)]
    pub fn memory_rewrite(&self, input: &str) -> Result<(), JsError> {
        self.0.rewrite(input).map_err(error)
    }

    #[wasm_bindgen(js_name = memoryRender)]
    pub fn memory_render(&self, max_chars: f64) -> Result<String, JsError> {
        self.0.render(max_chars).map_err(error)
    }
}

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = attachMemory)]
    pub fn attach_memory(&mut self, handle: &RunMemoryHandle) -> Result<(), JsError> {
        self.live_mut()?.attach_memory(&handle.0).map_err(error)
    }
}
