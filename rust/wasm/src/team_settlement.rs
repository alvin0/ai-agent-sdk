use ai_agent_sdk_core::interop::{
    ScalarTeamResultClaims as Claims, TeamProgressRetry as Retry, managed_settlement_budget as settlement_budget,
    team_progress_delay as progress_delay,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Default)]
#[wasm_bindgen]
pub struct TeamResultClaims {
    inner: Claims,
}

#[wasm_bindgen]
impl TeamResultClaims {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn claim(&mut self, recipient: f64, worker: f64, outcome: f64) -> bool {
        self.inner.claim(&recipient.to_bits(), &worker.to_bits(), outcome)
    }

    #[wasm_bindgen(js_name = isClaimed)]
    pub fn is_claimed(&self, recipient: f64, worker: f64, outcome: f64) -> bool {
        self.inner.is_claimed(&recipient.to_bits(), &worker.to_bits(), outcome)
    }

    pub fn release(&mut self, recipient: f64, worker: f64, outcome: f64) -> u32 {
        self.inner
            .release_receipt(&recipient.to_bits(), &worker.to_bits(), outcome) as u32
    }

    #[wasm_bindgen(js_name = forgetRecipient)]
    pub fn forget_recipient(&mut self, recipient: f64) {
        self.inner.forget_recipient(&recipient.to_bits());
    }

    #[wasm_bindgen(js_name = forgetWorker)]
    pub fn forget_worker(&mut self, worker: f64) -> Box<[f64]> {
        self.inner.forget_worker_ids(worker).into_boxed_slice()
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }
}

#[wasm_bindgen]
pub struct TeamProgressRetry {
    inner: Retry,
}

#[wasm_bindgen]
impl TeamProgressRetry {
    #[wasm_bindgen(constructor)]
    pub fn new(limit: u32) -> Self {
        Self {
            inner: Retry::new(limit),
        }
    }

    pub fn failed(&mut self) -> bool {
        self.inner.failed()
    }

    pub fn delivered(&mut self) {
        self.inner.delivered();
    }
}

#[wasm_bindgen(js_name = managedSettlementBudget)]
pub fn managed_settlement_budget(message_byte_limit: f64, reports: f64) -> f64 {
    settlement_budget(message_byte_limit, reports)
}

#[wasm_bindgen(js_name = teamProgressDelay)]
pub fn team_progress_delay(interval: f64, elapsed: f64, max_duration: f64) -> f64 {
    progress_delay(interval, elapsed, max_duration)
}
#[derive(Default)]
#[wasm_bindgen]
pub struct TeamReceiptState(ai_agent_sdk_core::team::Receipts);

#[wasm_bindgen]
impl TeamReceiptState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&mut self, input: &str) -> Result<String, wasm_bindgen::JsError> {
        self.0.apply(input).map_err(crate::binding_error)
    }
}
