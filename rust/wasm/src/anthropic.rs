use crate::binding_error;
use ai_agent_sdk_core::wire::anthropic;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct AnthropicStream {
    inner: anthropic::AnthropicStream,
}

#[wasm_bindgen]
impl AnthropicStream {
    #[wasm_bindgen(constructor)]
    pub fn new(json_output: bool) -> Self {
        Self {
            inner: anthropic::AnthropicStream::new(json_output),
        }
    }

    #[wasm_bindgen]
    pub fn opened(&mut self, slot: u32, native_key: Option<u32>) -> Result<(), JsError> {
        self.inner.opened(slot, native_key).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = nativeOwner)]
    pub fn native_owner(&self, key: u32) -> f64 {
        self.inner.native_owner(key).map_or(-1.0, f64::from)
    }

    #[wasm_bindgen(js_name = nextNative)]
    pub fn next_native(&self, start: u32) -> f64 {
        self.inner.next_native(start).map_or(-1.0, f64::from)
    }

    #[wasm_bindgen]
    pub fn close(&mut self, slot: u32, is_answer: bool) -> bool {
        self.inner.close(slot, is_answer)
    }

    #[wasm_bindgen(js_name = canRecoverJson)]
    pub fn can_recover_json(&self, end_turn: bool) -> bool {
        self.inner.can_recover_json(end_turn)
    }

    #[wasm_bindgen]
    pub fn finish(&self, stop: u8) -> u8 {
        self.inner.finish(stop)
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct AnthropicRequest {
    inner: anthropic::AnthropicRequest,
}

#[wasm_bindgen]
impl AnthropicRequest {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn accept(&mut self, role: u8) -> bool {
        self.inner.accept(role)
    }

    #[wasm_bindgen(js_name = cacheGroup)]
    pub fn cache_group(&self) -> f64 {
        self.inner.cache_group().map_or(-1.0, f64::from)
    }
}

#[wasm_bindgen(js_name = anthropicThinkingBudget)]
pub fn anthropic_thinking_budget(requested: f64, max_tokens: f64) -> f64 {
    anthropic::anthropic_thinking_budget(requested, max_tokens)
}
