use ai_agent_sdk_core::a2a;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct A2AStream {
    inner: a2a::Stream,
}

#[wasm_bindgen]
impl A2AStream {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: a2a::Stream::new(max_events, max_bytes),
        }
    }

    pub fn event(&mut self, bytes: f64) -> u32 {
        self.inner.event(bytes)
    }

    pub fn reduce(&mut self, event: &str) -> Result<(), JsError> {
        self.inner.reduce_json(event).map_err(crate::binding_error)
    }

    pub fn finish(&self) -> Result<String, JsError> {
        self.inner.finish_json().map_err(crate::binding_error)
    }
}

#[wasm_bindgen(js_name = a2aCall)]
pub fn a2a_call(operation: &str, args: &str) -> Result<String, JsError> {
    a2a::call_json(operation, args).map_err(crate::binding_error)
}

#[wasm_bindgen]
#[derive(Default)]
pub struct A2ASse {
    inner: a2a::Sse,
}

#[wasm_bindgen]
impl A2ASse {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &str, eof: bool) -> String {
        self.inner.push(chunk, eof).to_string()
    }
}
