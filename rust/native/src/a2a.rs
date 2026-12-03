use crate::binding_error;
use ai_agent_sdk_core::a2a;
use napi::bindgen_prelude::Result;
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub struct A2AStream {
    inner: RefCell<a2a::A2AStream>,
}

#[napi]
impl A2AStream {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self {
            inner: RefCell::new(a2a::A2AStream::new(max_events, max_bytes)),
        }
    }

    #[napi]
    pub fn event(&self, bytes: f64) -> Result<u32> {
        Ok(self.inner.try_borrow_mut().map_err(binding_error)?.event(bytes))
    }

    #[napi]
    pub fn observe(&self, kind: u32, status: u32, has_text: bool) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .observe(kind, status, has_text);
        Ok(())
    }

    #[napi]
    pub fn result(&self, task_id: u32) -> Result<u32> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.result(task_id))
    }
}
