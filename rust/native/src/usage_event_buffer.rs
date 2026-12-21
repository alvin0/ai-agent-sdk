use crate::binding_error;
use ai_agent_sdk_core::accounting::event_buffer::EventBuffer;
use napi::Result;
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub struct UsageEventBuffer(RefCell<EventBuffer>);

#[napi]
impl UsageEventBuffer {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Self {
        Self(RefCell::new(EventBuffer::new(max_events, max_bytes)))
    }

    #[napi]
    pub fn push_state(&self) -> Result<u32> {
        Ok(self.0.try_borrow().map_err(binding_error)?.push_state())
    }

    #[napi]
    pub fn enqueue(&self, bytes: f64) -> Result<bool> {
        Ok(self.0.try_borrow_mut().map_err(binding_error)?.enqueue(bytes))
    }

    #[napi]
    pub fn enqueue_json(&self, serialized: String) -> Result<bool> {
        Ok(self
            .0
            .try_borrow_mut()
            .map_err(binding_error)?
            .enqueue_json(&serialized))
    }

    #[napi]
    pub fn take(&self) -> Result<u32> {
        Ok(self.0.try_borrow_mut().map_err(binding_error)?.take())
    }

    #[napi]
    pub fn close(&self, discard: bool) -> Result<()> {
        self.0.try_borrow_mut().map_err(binding_error)?.close(discard);
        Ok(())
    }
}
