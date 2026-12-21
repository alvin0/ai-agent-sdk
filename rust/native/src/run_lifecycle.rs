use ai_agent_sdk_core::accounting::lifecycle::RunLifecycle;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct RunLedgerLifecycle {
    inner: RunLifecycle,
}

#[napi]
impl RunLedgerLifecycle {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi(js_name = "closed")]
    pub fn closed(&self) -> bool {
        self.inner.closed()
    }

    #[napi(js_name = "close")]
    pub fn close(&mut self) {
        self.inner.close();
    }

    #[napi(js_name = "defect")]
    pub fn defect(&mut self) {
        self.inner.defect();
    }

    #[napi(js_name = "finalStatus")]
    pub fn final_status(&self, status: String) -> String {
        self.inner.final_status(&status).into()
    }

    #[napi(js_name = "reserveTool")]
    pub fn reserve_tool(&mut self, limit: f64) -> bool {
        self.inner.reserve_tool(limit)
    }

    #[napi(js_name = "charge")]
    pub fn charge(&mut self, bytes: f64, limit: f64) -> bool {
        self.inner.charge(bytes, limit)
    }

    #[napi(js_name = "recordOperation")]
    pub fn record_operation(&mut self) -> u32 {
        self.inner.record_operation()
    }

    #[napi(js_name = "operationStatus")]
    pub fn operation_status(&self, index: u32) -> Option<String> {
        self.inner.operation_status(index).map(str::to_owned)
    }

    #[napi(js_name = "validStatus")]
    pub fn valid_status(&self, status: String) -> bool {
        RunLifecycle::valid_status(&status)
    }

    #[napi(js_name = "endOperation")]
    pub fn end_operation(&mut self, index: u32, status: String) {
        self.inner.end_operation(index, &status);
    }

    #[napi(js_name = "closeOpenOperation")]
    pub fn close_open_operation(&mut self, index: u32) -> bool {
        self.inner.close_open_operation(index)
    }
}
