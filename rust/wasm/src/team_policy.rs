use ai_agent_sdk_core::interop::{self, TeamWakeState as Wake};
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct TeamWakeState {
    inner: Wake,
}

#[wasm_bindgen]
impl TeamWakeState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn request(&mut self, sequence: f64, has_task: bool) -> bool {
        self.inner.request(sequence, has_task)
    }

    pub fn requested(&self) -> f64 {
        self.inner.requested()
    }

    pub fn pending(&self) -> bool {
        self.inner.pending()
    }

    pub fn consume(&mut self, through: f64) {
        self.inner.consume(through);
    }

    #[wasm_bindgen(js_name = cancelRemaining)]
    pub fn cancel_remaining(&mut self, already_reported: bool) -> bool {
        self.inner.cancel_remaining(already_reported)
    }

    #[wasm_bindgen(js_name = confirmIdle)]
    pub fn confirm_idle(&self, observed: f64) -> bool {
        self.inner.confirm_idle(observed)
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => boolean")]
    pub type ProgressReader;

    #[wasm_bindgen(typescript_type = "(kind: string, payload: string) => string")]
    pub type SurfaceEffect;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn apply(effect: &SurfaceEffect, receiver: &JsValue, kind: &str, payload: &str) -> Result<String, JsValue>;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ProgressReader, receiver: &JsValue, fact: u32) -> Result<bool, JsValue>;
}

#[wasm_bindgen(js_name = teamProgressDecision)]
pub fn team_progress_decision(phase: u32, read: &ProgressReader) -> Result<u32, JsValue> {
    interop::team_progress_decision(phase, |fact| read.invoke(&JsValue::UNDEFINED, fact))
}

#[wasm_bindgen(js_name = teamProgressReportAction)]
pub fn team_progress_report_action(busy: bool, elapsed: f64, stall_threshold: f64) -> u32 {
    interop::team_progress_report_action(busy, elapsed, stall_threshold)
}

#[wasm_bindgen(js_name = teamProgressStopBlocks)]
pub fn team_progress_stop_blocks(reason: &str) -> bool {
    interop::team_progress_stop_blocks(reason)
}

#[derive(Default)]
#[wasm_bindgen]
pub struct TeamSurface {
    inner: ai_agent_sdk_core::team::TeamSurface,
}

#[wasm_bindgen]
impl TeamSurface {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn dispatch(&self, operation: &str, input: &str, effect: &SurfaceEffect) -> Result<String, JsValue> {
        self.inner
            .binding(operation, input, |kind, payload| {
                effect
                    .apply(&JsValue::NULL, kind, &payload)
                    .map_err(|_| "Synchronous Core team host effect failed".into())
            })
            .map_err(|error| JsValue::from_str(&error.to_string()))
    }
}
