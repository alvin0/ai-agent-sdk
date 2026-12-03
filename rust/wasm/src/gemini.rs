use ai_agent_sdk_core::wire::gemini::{GeminiStream as Driver, delta_action, replay_action, step_kind};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct GeminiStream {
    inner: Driver,
}

#[wasm_bindgen]
impl GeminiStream {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = nextIndex)]
    pub fn next_index(&mut self) -> f64 {
        self.inner.next_index()
    }

    #[wasm_bindgen(js_name = observeToolCall)]
    pub fn observe_tool_call(&mut self) {
        self.inner.observe_tool_call();
    }

    #[wasm_bindgen]
    pub fn finish(&self, status: &str) -> u32 {
        self.inner.finish(status)
    }

    #[wasm_bindgen(js_name = getNumber)]
    pub fn get_number(&self, key: f64) -> f64 {
        self.inner.get(key, false)
    }

    #[wasm_bindgen(js_name = getOther)]
    pub fn get_other(&self, handle: f64) -> f64 {
        self.inner.get(handle, true)
    }

    #[wasm_bindgen(js_name = openNumber)]
    pub fn open_number(&mut self, key: f64, index: f64) {
        self.inner.open(key, index, false);
    }

    #[wasm_bindgen(js_name = openOther)]
    pub fn open_other(&mut self, handle: f64, index: f64) {
        self.inner.open(handle, index, true);
    }

    #[wasm_bindgen(js_name = closeNumber)]
    pub fn close_number(&mut self, key: f64) {
        self.inner.close(key, false);
    }

    #[wasm_bindgen(js_name = closeOther)]
    pub fn close_other(&mut self, handle: f64) {
        self.inner.close(handle, true);
    }
}

#[wasm_bindgen(js_name = geminiStepKind)]
pub fn gemini_step_kind(kind: &str) -> u32 {
    step_kind(kind)
}

#[wasm_bindgen(js_name = geminiDeltaAction)]
pub fn gemini_delta_action(kind: u32, delta: &str) -> u32 {
    delta_action(kind, delta)
}

#[wasm_bindgen(js_name = geminiReplayAction)]
pub fn gemini_replay_action(assistant: bool, block: &str) -> u32 {
    replay_action(assistant, block)
}

#[wasm_bindgen(js_name = geminiRequestPlan)]
pub fn gemini_request_plan(kinds: &[u8]) -> Box<[u8]> {
    ai_agent_sdk_core::wire::request_group_plan(kinds).into_boxed_slice()
}
