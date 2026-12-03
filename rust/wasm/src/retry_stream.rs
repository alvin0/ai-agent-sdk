use ai_agent_sdk_core::retry_stream;
use std::cell::RefCell;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = retryAttemptOpening)]
pub fn retry_attempt_opening(kind: f64, cap_enabled: bool, buffered: bool) -> Result<u32, JsError> {
    retry_stream::opening(kind, cap_enabled, buffered)
        .map(|action| action as u32)
        .map_err(crate::binding_error)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type RetryFactReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &RetryFactReader, receiver: &JsValue, fact: u32) -> Result<u32, JsValue>;
}

#[wasm_bindgen]
pub struct RetryReasoningPrefix(RefCell<retry_stream::ReasoningPrefix>);

#[wasm_bindgen]
impl RetryReasoningPrefix {
    #[wasm_bindgen(constructor)]
    pub fn new(cap: f64) -> Self {
        Self(RefCell::new(retry_stream::ReasoningPrefix::new(cap)))
    }

    pub fn hold(&self, read: &RetryFactReader) -> Result<bool, JsValue> {
        let mut prefix = self
            .0
            .try_borrow_mut()
            .map_err(|error| JsValue::from(crate::binding_error(error)))?;
        prefix.hold(|fact| read.invoke(&JsValue::UNDEFINED, fact as u32))
    }
}
