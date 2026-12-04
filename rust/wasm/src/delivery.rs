use crate::binding_error;
use ai_agent_sdk_core::delivery;
use wasm_bindgen::prelude::*;

#[wasm_bindgen(js_name = deliveryBatchPrefix)]
pub fn delivery_batch_prefix(sizes: &[f64], empty_bytes: f64, max_bytes: f64) -> i32 {
    delivery::delivery_batch_prefix(sizes, empty_bytes, max_bytes)
}

#[wasm_bindgen(js_name = standaloneDeliveryBatchPrefix)]
pub fn standalone_delivery_batch_prefix(sizes: &[f64], initial_bytes: f64, max_bytes: f64) -> Box<[f64]> {
    Box::new(delivery::standalone_delivery_batch_prefix(
        sizes,
        initial_bytes,
        max_bytes,
    ))
}

#[wasm_bindgen(js_name = deliveryRetryDelay)]
pub fn delivery_retry_delay(failures: u32, min_ms: u32, max_ms: u32) -> u32 {
    delivery::delivery_retry_delay(failures, min_ms, max_ms)
}

#[wasm_bindgen(js_name = deliverySchedulerPolicies)]
pub fn delivery_scheduler_policies() -> Vec<u8> {
    delivery::delivery_scheduler_policies().to_vec()
}

#[wasm_bindgen(js_name = deliveryCheckpointFacts)]
pub fn delivery_checkpoint_facts(rows: &[u8], sealed: bool) -> u32 {
    delivery::delivery_checkpoint_facts(rows, sealed)
}

#[wasm_bindgen(js_name = deliveryAckIds)]
pub fn delivery_ack_ids(allowed: &[u16], proposed: &[u16]) -> bool {
    delivery::delivery_ack_ids(allowed, proposed)
}

#[wasm_bindgen]
pub struct DeliveryQueueBudget {
    inner: delivery::DeliveryQueueBudget,
}

#[wasm_bindgen]
impl DeliveryQueueBudget {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64, max_batch_events: f64, max_batch_bytes: f64) -> Result<Self, JsError> {
        delivery::DeliveryQueueBudget::new(max_events, max_bytes, max_batch_events, max_batch_bytes)
            .map(|inner| Self { inner })
            .map_err(binding_error)
    }

    #[wasm_bindgen(js_name = batchFits)]
    pub fn batch_fits(&self, bytes: f64, envelope: f64) -> bool {
        self.inner.batch_fits(bytes, envelope)
    }

    pub fn admission(&self, bytes: f64, has_verbose: bool, has_normal: bool) -> u32 {
        self.inner.admission(bytes, has_verbose, has_normal) as u32
    }

    pub fn add(&mut self, bytes: f64) -> Result<(), JsError> {
        self.inner.add(bytes).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = recordRetained)]
    pub fn record_retained(&mut self, bytes: f64) -> Result<(), JsError> {
        self.inner.record_retained(bytes).map_err(binding_error)
    }

    pub fn remove(&mut self, bytes: f64, was_protected: bool) -> Result<(), JsError> {
        self.inner.remove(bytes, was_protected).map_err(binding_error)
    }

    pub fn protect(&mut self, bytes: f64) -> Result<(), JsError> {
        self.inner.protect(bytes).map_err(binding_error)
    }

    pub fn unprotect(&mut self, bytes: f64) -> Result<(), JsError> {
        self.inner.unprotect(bytes).map_err(binding_error)
    }

    #[wasm_bindgen(getter, js_name = queuedBytes)]
    pub fn queued_bytes(&self) -> f64 {
        self.inner.queued_bytes()
    }

    #[wasm_bindgen(js_name = hasBatchBacklog)]
    pub fn has_batch_backlog(&self) -> bool {
        self.inner.has_batch_backlog()
    }

    #[wasm_bindgen(js_name = hasNoBacklog)]
    pub fn has_no_backlog(&self) -> bool {
        self.inner.has_no_backlog()
    }

    #[wasm_bindgen(js_name = underPressure)]
    pub fn under_pressure(&self, fraction: f64) -> bool {
        self.inner.under_pressure(fraction)
    }
}

#[wasm_bindgen]
pub struct DiagnosticRingBudget {
    inner: delivery::DiagnosticRingBudget,
}

#[wasm_bindgen]
impl DiagnosticRingBudget {
    #[wasm_bindgen(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Result<Self, JsError> {
        let inner = delivery::DiagnosticRingBudget::new(max_events, max_bytes).map_err(binding_error)?;
        Ok(Self { inner })
    }

    pub fn record(&mut self, bytes: f64) -> Result<i32, JsError> {
        self.inner.record(bytes).map_err(binding_error)
    }

    pub fn counters(&self) -> Vec<f64> {
        self.inner.counters().to_vec()
    }
}
