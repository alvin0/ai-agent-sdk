use ai_agent_sdk_core::accounting::lifecycle::RunLifecycle;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct RunLedgerLifecycle {
    inner: RunLifecycle,
}

#[wasm_bindgen]
impl RunLedgerLifecycle {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = closed)]
    pub fn closed(&self) -> bool {
        self.inner.closed()
    }

    #[wasm_bindgen(js_name = close)]
    pub fn close(&mut self) {
        self.inner.close();
    }

    #[wasm_bindgen(js_name = defect)]
    pub fn defect(&mut self) {
        self.inner.defect();
    }

    #[wasm_bindgen(js_name = finalStatus)]
    pub fn final_status(&self, status: &str) -> String {
        self.inner.final_status(status).into()
    }

    #[wasm_bindgen(js_name = reserveTool)]
    pub fn reserve_tool(&mut self, limit: f64) -> bool {
        self.inner.reserve_tool(limit)
    }

    #[wasm_bindgen(js_name = charge)]
    pub fn charge(&mut self, bytes: f64, limit: f64) -> bool {
        self.inner.charge(bytes, limit)
    }

    #[wasm_bindgen(js_name = recordOperation)]
    pub fn record_operation(&mut self) -> u32 {
        self.inner.record_operation()
    }

    #[wasm_bindgen(js_name = operationStatus)]
    pub fn operation_status(&self, index: u32) -> Option<String> {
        self.inner.operation_status(index).map(str::to_owned)
    }

    #[wasm_bindgen(js_name = validStatus)]
    pub fn valid_status(&self, status: &str) -> bool {
        RunLifecycle::valid_status(status)
    }

    #[wasm_bindgen(js_name = endOperation)]
    pub fn end_operation(&mut self, index: u32, status: &str) {
        self.inner.end_operation(index, status);
    }

    #[wasm_bindgen(js_name = closeOpenOperation)]
    pub fn close_open_operation(&mut self, index: u32) -> bool {
        self.inner.close_open_operation(index)
    }
}
