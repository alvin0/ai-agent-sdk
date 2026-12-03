use crate::binding_error;
use ai_agent_sdk_core::wire::chat;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct ChatStreamPolicy {
    inner: chat::ChatStreamPolicy,
}

#[wasm_bindgen]
impl ChatStreamPolicy {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = followChoice)]
    pub fn follow_choice(&mut self, index: f64) -> bool {
        self.inner.follow_choice(index)
    }

    #[wasm_bindgen(js_name = nextBlock)]
    pub fn next_block(&mut self) -> f64 {
        self.inner.next_block()
    }

    #[wasm_bindgen]
    pub fn finish(&mut self, reason: &str) {
        self.inner.finish(reason);
    }

    #[wasm_bindgen(getter, js_name = finishKind)]
    pub fn finish_kind(&self) -> u32 {
        self.inner.finish_kind() as u32
    }
}

#[wasm_bindgen(js_name = chatMessagePlan)]
pub fn chat_message_plan(kinds: &[u8], assistant: bool) -> Box<[u8]> {
    chat::message_plan(kinds, assistant).into_boxed_slice()
}

#[wasm_bindgen(js_name = chatToolOrder)]
pub fn chat_tool_order(indexes: &[f64]) -> Box<[u32]> {
    chat::tool_order(indexes).into_boxed_slice()
}

#[wasm_bindgen(js_name = chatThinkPlan)]
pub fn chat_think_plan(units: &[u16], mode: f64, flush: bool) -> Result<Box<[u32]>, JsError> {
    let mode = chat::think::ThinkMode::try_from(mode).map_err(binding_error)?;
    Ok(chat::think::think_plan(units, mode, flush).offsets().into_boxed_slice())
}
