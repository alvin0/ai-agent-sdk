use ai_agent_sdk_core::a2a;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct A2AStream {
    inner: a2a::A2AStream,
}

#[wasm_bindgen]
impl A2AStream {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: a2a::A2AStream::new(max_events, max_bytes),
        }
    }

    pub fn event(&mut self, bytes: f64) -> u32 {
        self.inner.event(bytes)
    }

    pub fn observe(&mut self, kind: u32, status: u32, has_text: bool) {
        self.inner.observe(kind, status, has_text);
    }

    pub fn result(&self, task_id: u32) -> u32 {
        self.inner.result(task_id)
    }
}
