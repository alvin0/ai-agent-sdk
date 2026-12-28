use ai_agent_sdk_core::composition::{Attempt, Queue};
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[napi]
pub struct CompositionQueue(pub(crate) Queue);

#[napi]
impl CompositionQueue {
    #[napi]
    pub fn capture_local(&mut self, packet: String) -> Result<String> {
        self.0.capture_local(&packet).map_err(crate::binding_error)
    }

    #[napi(constructor)]
    pub fn new(limits: String, retain: bool) -> Result<Self> {
        Queue::new_json(&limits, retain).map(Self).map_err(crate::binding_error)
    }

    #[napi]
    pub fn apply(&mut self, operation: String, input: String) -> Result<String> {
        self.0.apply_json(&operation, &input).map_err(crate::binding_error)
    }
}

#[napi]
pub struct CompositionAttempt(Attempt);

#[napi]
impl CompositionAttempt {
    #[napi(constructor)]
    pub fn new(input: String) -> Result<Self> {
        Attempt::new_json(&input).map(Self).map_err(crate::binding_error)
    }

    #[napi]
    pub fn apply(&mut self, operation: String, input: String) -> Result<String> {
        self.0.apply_json(&operation, &input).map_err(crate::binding_error)
    }
}
