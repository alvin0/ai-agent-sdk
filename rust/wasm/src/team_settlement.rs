use ai_agent_sdk_core::interop::{
    TeamProgressRetry as Retry, TeamResultClaims as Claims, decode_team_claim_address,
    managed_settlement_budget as settlement_budget, team_progress_delay as progress_delay,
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

    pub fn claim(&mut self, address: &[u16], outcome: f64) -> bool {
        decode_team_claim_address(address)
            .is_some_and(|(recipient, worker)| self.inner.claim(recipient, worker, outcome))
    }

    #[wasm_bindgen(js_name = isClaimed)]
    pub fn is_claimed(&self, address: &[u16], outcome: f64) -> bool {
        decode_team_claim_address(address)
            .is_some_and(|(recipient, worker)| self.inner.is_claimed(recipient, worker, outcome))
    }

    pub fn release(&mut self, address: &[u16], outcome: f64) -> bool {
        decode_team_claim_address(address)
            .is_some_and(|(recipient, worker)| self.inner.release(recipient, worker, outcome))
    }

    #[wasm_bindgen(js_name = forgetRecipient)]
    pub fn forget_recipient(&mut self, name: &[u16]) {
        self.inner.forget_recipient(name);
    }

    #[wasm_bindgen(js_name = forgetWorker)]
    pub fn forget_worker(&mut self, name: &[u16]) {
        self.inner.forget_worker(name);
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
