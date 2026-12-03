use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::wire::chat;
use napi::Env;
use napi::bindgen_prelude::{
    Float64ArraySlice, Result, Uint8Array, Uint8ArraySlice, Uint16ArraySlice, Uint32Array, Utf16String,
};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct ChatStreamPolicy {
    inner: chat::ChatStreamPolicy,
}

#[napi]
impl ChatStreamPolicy {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn follow_choice(&mut self, index: f64) -> bool {
        self.inner.follow_choice(index)
    }

    #[napi]
    pub fn next_block(&mut self) -> f64 {
        self.inner.next_block()
    }

    #[napi]
    pub fn finish(&mut self, reason: String) {
        self.inner.finish(&reason);
    }

    #[napi(getter)]
    pub fn finish_kind(&self) -> u32 {
        self.inner.finish_kind() as u32
    }
}

#[napi]
pub fn chat_message_plan(env: Env, kinds: Uint8ArraySlice<'_>, assistant: bool) -> Result<Uint8Array> {
    let kinds = prepare_typed_array(&env, &kinds)?;
    Ok(Uint8Array::from(chat::message_plan(&kinds, assistant)))
}

#[napi]
pub fn chat_tool_order(env: Env, indexes: Float64ArraySlice<'_>) -> Result<Uint32Array> {
    let indexes = prepare_typed_array(&env, &indexes)?;
    Ok(Uint32Array::from(chat::tool_order(&indexes)))
}

#[napi]
pub fn chat_think_plan(env: Env, units: Uint16ArraySlice<'_>, mode: f64, flush: bool) -> Result<Uint32Array> {
    let units = prepare_typed_array(&env, &units)?;
    encode_think_plan(&units, mode, flush)
}

#[napi]
pub fn chat_think_plan_text(text: Utf16String, mode: f64, flush: bool) -> Result<Uint32Array> {
    encode_think_plan(&text, mode, flush)
}

fn encode_think_plan(units: &[u16], mode: f64, flush: bool) -> Result<Uint32Array> {
    let mode = chat::think::ThinkMode::try_from(mode).map_err(binding_error)?;
    Ok(Uint32Array::from(chat::think::think_plan(units, mode, flush).offsets()))
}
