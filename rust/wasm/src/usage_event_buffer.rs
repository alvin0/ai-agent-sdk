use ai_agent_sdk_core::accounting::event_buffer::EventBuffer;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct UsageEventBuffer(EventBuffer);

#[wasm_bindgen]
impl UsageEventBuffer {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self(EventBuffer::new(max_events, max_bytes))
    }

    #[wasm_bindgen(js_name = pushState)]
    pub fn push_state(&self) -> u32 {
        self.0.push_state()
    }

    pub fn enqueue(&mut self, bytes: f64) -> bool {
        self.0.enqueue(bytes)
    }

    #[wasm_bindgen(js_name = enqueueJson)]
    pub fn enqueue_json(&mut self, serialized: &str) -> bool {
        self.0.enqueue_json(serialized)
    }

    pub fn take(&mut self) -> u32 {
        self.0.take()
    }

    pub fn close(&mut self, discard: bool) {
        self.0.close(discard);
    }
}
