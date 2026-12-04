use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::delivery;
use napi::Env;
use napi::bindgen_prelude::{
    Float64Array, Float64ArraySlice, Result, Uint8Array, Uint8ArraySlice, Uint16ArraySlice, Utf16String,
};
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub fn delivery_batch_prefix(env: Env, sizes: Float64ArraySlice<'_>, empty_bytes: f64, max_bytes: f64) -> Result<i32> {
    let sizes = prepare_typed_array(&env, &sizes)?;
    Ok(delivery::delivery_batch_prefix(&sizes, empty_bytes, max_bytes))
}

#[napi]
pub fn standalone_delivery_batch_prefix(
    env: Env,
    sizes: Float64ArraySlice<'_>,
    initial_bytes: f64,
    max_bytes: f64,
) -> Result<Float64Array> {
    let sizes = prepare_typed_array(&env, &sizes)?;
    Ok(Float64Array::from(delivery::standalone_delivery_batch_prefix(
        &sizes,
        initial_bytes,
        max_bytes,
    )))
}

#[napi]
pub fn delivery_retry_delay(failures: u32, min_ms: u32, max_ms: u32) -> u32 {
    delivery::delivery_retry_delay(failures, min_ms, max_ms)
}

#[napi]
pub fn delivery_scheduler_policies() -> Uint8Array {
    Uint8Array::from(delivery::delivery_scheduler_policies().to_vec())
}

#[napi]
pub fn delivery_checkpoint_facts(env: Env, rows: Uint8ArraySlice<'_>, sealed: bool) -> Result<u32> {
    let rows = prepare_typed_array(&env, &rows)?;
    Ok(delivery::delivery_checkpoint_facts(&rows, sealed))
}

#[napi]
pub fn delivery_ack_ids_text(allowed: Utf16String, proposed: Utf16String) -> bool {
    delivery::delivery_ack_ids(&allowed, &proposed)
}

#[napi]
pub fn delivery_ack_ids(env: Env, allowed: Uint16ArraySlice<'_>, proposed: Uint16ArraySlice<'_>) -> Result<bool> {
    let allowed = prepare_typed_array(&env, &allowed)?;
    let proposed = prepare_typed_array(&env, &proposed)?;
    Ok(delivery::delivery_ack_ids(&allowed, &proposed))
}

#[napi]
pub struct DeliveryQueueBudget {
    inner: RefCell<delivery::DeliveryQueueBudget>,
}

#[napi]
impl DeliveryQueueBudget {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64, max_batch_events: f64, max_batch_bytes: f64) -> Result<Self> {
        let inner = delivery::DeliveryQueueBudget::new(max_events, max_bytes, max_batch_events, max_batch_bytes)
            .map_err(binding_error)?;
        Ok(Self {
            inner: RefCell::new(inner),
        })
    }

    #[napi]
    pub fn batch_fits(&self, bytes: f64, envelope: f64) -> Result<bool> {
        Ok(self
            .inner
            .try_borrow()
            .map_err(binding_error)?
            .batch_fits(bytes, envelope))
    }

    #[napi]
    pub fn admission(&self, bytes: f64, has_verbose: bool, has_normal: bool) -> Result<u32> {
        let result = self
            .inner
            .try_borrow()
            .map_err(binding_error)?
            .admission(bytes, has_verbose, has_normal);
        Ok(result as u32)
    }

    #[napi]
    pub fn add(&self, bytes: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .add(bytes)
            .map_err(binding_error)
    }

    #[napi]
    pub fn record_retained(&self, bytes: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record_retained(bytes)
            .map_err(binding_error)
    }

    #[napi]
    pub fn remove(&self, bytes: f64, was_protected: bool) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .remove(bytes, was_protected)
            .map_err(binding_error)
    }

    #[napi]
    pub fn protect(&self, bytes: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .protect(bytes)
            .map_err(binding_error)
    }

    #[napi]
    pub fn unprotect(&self, bytes: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .unprotect(bytes)
            .map_err(binding_error)
    }

    #[napi(getter)]
    pub fn queued_bytes(&self) -> Result<f64> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.queued_bytes())
    }

    #[napi]
    pub fn has_batch_backlog(&self) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.has_batch_backlog())
    }

    #[napi]
    pub fn has_no_backlog(&self) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.has_no_backlog())
    }

    #[napi]
    pub fn under_pressure(&self, fraction: f64) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.under_pressure(fraction))
    }
}

#[napi]
pub struct DiagnosticRingBudget {
    inner: RefCell<delivery::DiagnosticRingBudget>,
}

#[napi]
impl DiagnosticRingBudget {
    #[napi(constructor)]
    pub fn new(max_events: f64, max_bytes: f64) -> Result<Self> {
        let inner = delivery::DiagnosticRingBudget::new(max_events, max_bytes).map_err(binding_error)?;
        Ok(Self {
            inner: RefCell::new(inner),
        })
    }

    #[napi]
    pub fn record(&self, bytes: f64) -> Result<i32> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record(bytes)
            .map_err(binding_error)
    }

    #[napi]
    pub fn counters(&self) -> Result<Float64Array> {
        let counters = self.inner.try_borrow().map_err(binding_error)?.counters();
        Ok(Float64Array::from(counters.to_vec()))
    }
}
