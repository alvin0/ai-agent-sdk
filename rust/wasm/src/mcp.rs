use crate::binding_error;
use ai_agent_sdk_core::mcp;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = mcpCatalogPlan)]
pub fn mcp_catalog_plan(words: &[u32]) -> Result<Box<[u32]>, JsError> {
    mcp::catalog_plan(words)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen]
pub struct McpPolicy {
    inner: mcp::McpPolicy,
}

#[wasm_bindgen]
impl McpPolicy {
    #[wasm_bindgen(constructor)]
    pub fn new(enabled: bool, initial_delay_ms: f64, max_delay_ms: f64, max_attempts: f64) -> Self {
        Self {
            inner: mcp::McpPolicy::new(enabled, initial_delay_ms, max_delay_ms, max_attempts),
        }
    }

    #[wasm_bindgen(js_name = setGeneration)]
    pub fn set_generation(&mut self, active: bool) -> f64 {
        self.inner.set_generation(active)
    }

    #[wasm_bindgen(js_name = acceptsGeneration)]
    pub fn accepts_generation(&self, token: f64) -> bool {
        self.inner.accepts_generation(token)
    }

    #[wasm_bindgen]
    pub fn close(&mut self) {
        self.inner.close();
    }

    #[wasm_bindgen(js_name = markConnected)]
    pub fn mark_connected(&mut self, at: f64) {
        self.inner.mark_connected(at);
    }

    #[wasm_bindgen(getter, js_name = reconnectAttempts)]
    pub fn reconnect_attempts(&self) -> f64 {
        self.inner.reconnect_attempts()
    }

    #[wasm_bindgen(js_name = reconnectNeedsTime)]
    pub fn reconnect_needs_time(&self, timer_pending: bool) -> bool {
        self.inner.reconnect_needs_time(timer_pending)
    }

    #[wasm_bindgen(js_name = planReconnect)]
    pub fn plan_reconnect(&mut self, timer_pending: bool, now: f64) -> f64 {
        self.inner.plan_reconnect(timer_pending, now).code()
    }
}
