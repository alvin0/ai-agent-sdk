use crate::binding_error;
use ai_agent_sdk_core::interop;
use std::cell::RefCell;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(kind: string, payload: string) => string")]
    pub type WaitEffect;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(effect: &WaitEffect, receiver: &JsValue, kind: &str, payload: &str) -> Result<String, JsValue>;
}

#[wasm_bindgen(js_name = taskEdit)]
pub fn task_edit(action: u32, status: u32, facts: u32) -> u32 {
    interop::task_edit(action, status, facts)
}

#[wasm_bindgen(js_name = checkTaskGraph)]
pub fn check_task_graph(offsets: &[u32], blockers: &[u32]) -> Result<f64, JsError> {
    interop::check_task_graph(offsets, blockers).map_err(binding_error)
}

#[wasm_bindgen(js_name = normalizeWriteScope)]
pub fn normalize_write_scope(scope: &[u16]) -> Result<Box<[u16]>, JsError> {
    interop::normalize_write_scope(scope)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = conflictingWriteScopes)]
pub fn conflicting_write_scopes(left: &[u32], right: &[u32]) -> Result<Box<[u32]>, JsError> {
    interop::conflicting_write_scopes(left, right)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = managedWorkerState)]
pub fn managed_worker_state(status: u32) -> u32 {
    interop::managed_worker_state(status)
}

#[derive(Default)]
#[wasm_bindgen]
pub struct WaitGraph {
    inner: RefCell<interop::WaitGraph>,
}

#[wasm_bindgen]
impl WaitGraph {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&self, operation: &str, input: &str, effect: &WaitEffect) -> Result<String, JsError> {
        ai_agent_sdk_core::team::coordination::apply(&self.inner, operation, input, |kind, payload| {
            effect
                .invoke(&JsValue::UNDEFINED, kind, payload)
                .map_err(|error| error.as_string().unwrap_or_else(|| "Wait effect failed".into()))
        })
        .map_err(binding_error)
    }

    #[wasm_bindgen(js_name = wouldCycle)]
    pub fn would_cycle(&self, sender: &[u16], target: &[u16]) -> bool {
        self.inner.borrow().would_cycle(sender, target)
    }

    #[wasm_bindgen]
    pub fn hold(&mut self, sender: &[u16], target: &[u16]) {
        self.inner.get_mut().hold(sender, target);
    }

    #[wasm_bindgen]
    pub fn release(&mut self, sender: &[u16], target: &[u16]) {
        self.inner.get_mut().release(sender, target);
    }

    #[wasm_bindgen]
    pub fn clear(&mut self) {
        self.inner.get_mut().clear();
    }
}

#[wasm_bindgen]
pub struct MailboxBudget {
    inner: interop::MailboxBudget,
}

#[wasm_bindgen]
impl MailboxBudget {
    #[wasm_bindgen(constructor)]
    pub fn new(max_messages: f64, max_bytes: f64, evict_oldest: bool) -> Self {
        Self {
            inner: interop::MailboxBudget::new(max_messages, max_bytes, evict_oldest),
        }
    }

    #[wasm_bindgen]
    pub fn reserve(&mut self, bytes: f64) -> f64 {
        self.inner.reserve(bytes).unwrap_or_else(|limit| limit.code())
    }

    #[wasm_bindgen]
    pub fn release(&mut self, bytes: f64) {
        self.inner.release(bytes);
    }

    #[wasm_bindgen]
    pub fn accept(&mut self, bytes: f64) {
        self.inner.accept(bytes);
    }

    #[wasm_bindgen]
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}
