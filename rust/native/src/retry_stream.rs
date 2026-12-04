use ai_agent_sdk_core::retry_stream;
use napi::bindgen_prelude::{Function, Result};
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub fn retry_attempt_opening(kind: f64, cap_enabled: bool, buffered: bool) -> Result<u32> {
    retry_stream::opening(kind, cap_enabled, buffered)
        .map(|action| action as u32)
        .map_err(crate::binding_error)
}

#[napi]
pub struct RetryReasoningPrefix(RefCell<retry_stream::ReasoningPrefix>);

#[napi]
impl RetryReasoningPrefix {
    #[napi(constructor)]
    pub fn new(cap: f64) -> Self {
        Self(RefCell::new(retry_stream::ReasoningPrefix::new(cap)))
    }

    #[napi]
    pub fn hold_delta(&self) -> Result<bool> {
        let mut prefix = self.0.try_borrow_mut().map_err(crate::binding_error)?;
        Ok(prefix.hold_reasoning())
    }

    #[napi(ts_args_type = "read: (fact: number) => number")]
    pub fn hold(&self, read: Function<'_, u32, u32>) -> Result<bool> {
        let mut prefix = self.0.try_borrow_mut().map_err(crate::binding_error)?;
        prefix.hold(|fact| read.apply((), fact as u32))
    }
}
