use crate::binding_error;
use ai_agent_sdk_core::wire::anthropic;
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[napi]
pub struct AnthropicStream {
    inner: anthropic::AnthropicStream,
}

#[napi]
impl AnthropicStream {
    #[napi(constructor)]
    pub fn new(json_output: bool) -> Self {
        Self {
            inner: anthropic::AnthropicStream::new(json_output),
        }
    }

    #[napi]
    pub fn opened(&mut self, slot: u32, native_key: Option<u32>) -> Result<()> {
        self.inner.opened(slot, native_key).map_err(binding_error)
    }

    #[napi]
    pub fn native_owner(&self, key: u32) -> f64 {
        self.inner.native_owner(key).map_or(-1.0, f64::from)
    }

    #[napi]
    pub fn next_native(&self, start: u32) -> f64 {
        self.inner.next_native(start).map_or(-1.0, f64::from)
    }

    #[napi]
    pub fn close(&mut self, slot: u32, is_answer: bool) -> bool {
        self.inner.close(slot, is_answer)
    }

    #[napi]
    pub fn can_recover_json(&self, end_turn: bool) -> bool {
        self.inner.can_recover_json(end_turn)
    }

    #[napi]
    pub fn finish(&self, stop: u8) -> u8 {
        self.inner.finish(stop)
    }
}

#[derive(Default)]
#[napi]
pub struct AnthropicRequest {
    inner: anthropic::AnthropicRequest,
}

#[napi]
impl AnthropicRequest {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn accept(&mut self, role: u8) -> bool {
        self.inner.accept(role)
    }

    #[napi]
    pub fn cache_group(&self) -> f64 {
        self.inner.cache_group().map_or(-1.0, f64::from)
    }
}

#[napi]
pub fn anthropic_thinking_budget(requested: f64, max_tokens: f64) -> f64 {
    anthropic::anthropic_thinking_budget(requested, max_tokens)
}
