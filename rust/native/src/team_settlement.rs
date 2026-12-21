use ai_agent_sdk_core::interop::{
    ScalarTeamResultClaims as Claims, TeamProgressRetry as Retry, managed_settlement_budget as settlement_budget,
    team_progress_delay as progress_delay,
};
use napi::bindgen_prelude::Float64Array;
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct TeamResultClaims {
    inner: Claims,
}

#[napi]
impl TeamResultClaims {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn claim(&mut self, recipient: f64, worker: f64, outcome: f64) -> bool {
        self.inner.claim(&recipient.to_bits(), &worker.to_bits(), outcome)
    }

    #[napi]
    pub fn is_claimed(&self, recipient: f64, worker: f64, outcome: f64) -> bool {
        self.inner.is_claimed(&recipient.to_bits(), &worker.to_bits(), outcome)
    }

    #[napi]
    pub fn release(&mut self, recipient: f64, worker: f64, outcome: f64) -> u32 {
        self.inner
            .release_receipt(&recipient.to_bits(), &worker.to_bits(), outcome) as u32
    }

    #[napi]
    pub fn forget_recipient(&mut self, recipient: f64) {
        self.inner.forget_recipient(&recipient.to_bits());
    }

    #[napi]
    pub fn forget_worker(&mut self, worker: f64) -> Float64Array {
        Float64Array::from(self.inner.forget_worker_ids(worker))
    }

    #[napi]
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

#[napi]
pub struct TeamProgressRetry {
    inner: Retry,
}

#[napi]
impl TeamProgressRetry {
    #[napi(constructor)]
    pub fn new(limit: u32) -> Self {
        Self {
            inner: Retry::new(limit),
        }
    }

    #[napi]
    pub fn failed(&mut self) -> bool {
        self.inner.failed()
    }

    #[napi]
    pub fn delivered(&mut self) {
        self.inner.delivered();
    }
}

#[napi]
pub fn managed_settlement_budget(message_byte_limit: f64, reports: f64) -> f64 {
    settlement_budget(message_byte_limit, reports)
}

#[napi]
pub fn team_progress_delay(interval: f64, elapsed: f64, max_duration: f64) -> f64 {
    progress_delay(interval, elapsed, max_duration)
}
#[derive(Default)]
#[napi]
pub struct TeamReceiptState(ai_agent_sdk_core::team::Receipts);

#[napi]
impl TeamReceiptState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn apply(&mut self, input: String) -> napi::Result<String> {
        self.0.apply(&input).map_err(crate::binding_error)
    }
}
