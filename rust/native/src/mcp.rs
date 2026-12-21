use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::mcp;
use napi::Env;
use napi::bindgen_prelude::{Result, Uint32Array, Uint32ArraySlice};
use napi_derive::napi;

#[napi]
pub fn mcp_catalog_plan(env: Env, words: Uint32ArraySlice<'_>) -> Result<Uint32Array> {
    let words = prepare_typed_array(&env, &words)?;
    mcp::catalog_plan(&words).map(Uint32Array::from).map_err(binding_error)
}

#[napi]
pub struct McpPolicy {
    inner: mcp::McpPolicy,
}

#[napi]
impl McpPolicy {
    #[napi(constructor)]
    pub fn new(enabled: bool, initial_delay_ms: f64, max_delay_ms: f64, max_attempts: f64) -> Self {
        Self {
            inner: mcp::McpPolicy::new(enabled, initial_delay_ms, max_delay_ms, max_attempts),
        }
    }

    #[napi]
    pub fn set_generation(&mut self, active: bool) -> f64 {
        self.inner.set_generation(active)
    }

    #[napi]
    pub fn accepts_generation(&self, token: f64) -> bool {
        self.inner.accepts_generation(token)
    }

    #[napi]
    pub fn close(&mut self) {
        self.inner.close();
    }

    #[napi]
    pub fn mark_connected(&mut self, at: f64) {
        self.inner.mark_connected(at);
    }

    #[napi(getter)]
    pub fn reconnect_attempts(&self) -> f64 {
        self.inner.reconnect_attempts()
    }

    #[napi]
    pub fn reconnect_needs_time(&self, timer_pending: bool) -> bool {
        self.inner.reconnect_needs_time(timer_pending)
    }

    #[napi]
    pub fn plan_reconnect(&mut self, timer_pending: bool, now: f64) -> f64 {
        self.inner.plan_reconnect(timer_pending, now).code()
    }
}

#[napi(js_name = "mcpDispatch")]
pub fn mcp_dispatch(operation: String, input: String) -> Result<String> {
    mcp::dispatch_json(&operation, &input).map_err(binding_error)
}
