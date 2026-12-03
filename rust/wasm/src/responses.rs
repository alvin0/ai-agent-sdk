use crate::binding_error;
use ai_agent_sdk_core::wire::responses;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct ResponsesStream {
    inner: responses::ResponsesStream,
}

#[wasm_bindgen]
impl ResponsesStream {
    #[wasm_bindgen(constructor)]
    pub fn new(json_output: bool) -> Self {
        Self {
            inner: responses::ResponsesStream::new(json_output),
        }
    }

    pub fn open(&mut self, kind: u32) -> Result<u32, JsError> {
        self.inner.open(kind).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = recoverText)]
    pub fn recover_text(&mut self) -> Result<u32, JsError> {
        self.inner.recover_text().map_err(binding_error)
    }

    #[wasm_bindgen(js_name = reasoningDelta)]
    pub fn reasoning_delta(&mut self, index: u32, flags: u32) -> Result<bool, JsError> {
        self.inner.reasoning_delta(index, flags).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = reasoningDone)]
    pub fn reasoning_done(&self, index: u32, flags: u32) -> Result<u32, JsError> {
        self.inner.reasoning_done(index, flags).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = finishText)]
    pub fn finish_text(&mut self, nonempty: bool) {
        self.inner.finish_text(nonempty);
    }

    pub fn complete(&self) -> u32 {
        self.inner.complete()
    }
}

#[wasm_bindgen(js_name = responsesReplayContent)]
pub fn responses_replay_content(flags: u32) -> u32 {
    responses::replay_content(flags)
}

#[wasm_bindgen(js_name = responsesReplaySummary)]
pub fn responses_replay_summary(flags: u32) -> u32 {
    responses::replay_summary(flags)
}

#[wasm_bindgen(js_name = responsesUncachedInput)]
pub fn responses_uncached_input(input: f64, cache_read: f64, cache_write: f64) -> f64 {
    responses::uncached_input(input, cache_read, cache_write)
}

#[wasm_bindgen(js_name = responsesOutputFormat)]
pub fn responses_output_format(text: bool, supported: bool) -> u32 {
    responses::output_format(text, supported)
}

#[wasm_bindgen(js_name = responsesRequestPlan)]
pub fn responses_request_plan(kinds: &[u8]) -> Box<[u8]> {
    ai_agent_sdk_core::wire::request_group_plan(kinds).into_boxed_slice()
}
