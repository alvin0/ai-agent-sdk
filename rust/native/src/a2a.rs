use crate::binding_error;
use crate::rust_task::{RustTask, sync_effects};
use ai_agent_sdk_core::a2a;
use napi::bindgen_prelude::Result;
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub struct A2AStream {
    inner: RefCell<a2a::Stream>,
}

#[napi]
impl A2AStream {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: RefCell::new(a2a::Stream::new(max_events, max_bytes)),
        }
    }

    #[napi]
    pub fn event(&self, bytes: f64) -> Result<u32> {
        Ok(self.inner.try_borrow_mut().map_err(binding_error)?.event(bytes))
    }

    #[napi]
    pub fn reduce(&self, event: String) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .reduce_json(&event)
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish(&self) -> Result<String> {
        self.inner
            .try_borrow()
            .map_err(binding_error)?
            .finish_json()
            .map_err(binding_error)
    }
}

#[napi(js_name = "a2aCall")]
pub fn a2a_call(operation: String, args: String) -> Result<String> {
    a2a::call_json(&operation, &args).map_err(binding_error)
}

#[napi]
#[derive(Default)]
pub struct A2ASse {
    inner: RefCell<a2a::Sse>,
}

#[napi]
impl A2ASse {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn push(&self, chunk: String, eof: bool) -> Result<String> {
        Ok(self
            .inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .push(&chunk, eof)
            .to_string())
    }
}

#[napi(js_name = "a2aExecute")]
pub fn a2a_execute() -> Result<RustTask> {
    Ok(RustTask::new(a2a::executor::task(sync_effects(None)?)))
}
