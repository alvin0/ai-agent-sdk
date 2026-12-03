use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::interop::{
    TeamProgressRetry as Retry, TeamResultClaims as Claims, decode_team_claim_address,
    managed_settlement_budget as settlement_budget, team_progress_delay as progress_delay,
};
use napi::{
    Env,
    bindgen_prelude::{Result, Uint16ArraySlice},
};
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
    pub fn claim(&mut self, env: Env, address: Uint16ArraySlice<'_>, outcome: f64) -> Result<bool> {
        let address = prepare_typed_array(&env, &address)?;
        Ok(decode_team_claim_address(&address)
            .is_some_and(|(recipient, worker)| self.inner.claim(recipient, worker, outcome)))
    }

    #[napi]
    pub fn is_claimed(&self, env: Env, address: Uint16ArraySlice<'_>, outcome: f64) -> Result<bool> {
        let address = prepare_typed_array(&env, &address)?;
        Ok(decode_team_claim_address(&address)
            .is_some_and(|(recipient, worker)| self.inner.is_claimed(recipient, worker, outcome)))
    }

    #[napi]
    pub fn release(&mut self, env: Env, address: Uint16ArraySlice<'_>, outcome: f64) -> Result<bool> {
        let address = prepare_typed_array(&env, &address)?;
        Ok(decode_team_claim_address(&address)
            .is_some_and(|(recipient, worker)| self.inner.release(recipient, worker, outcome)))
    }

    #[napi]
    pub fn forget_recipient(&mut self, env: Env, name: Uint16ArraySlice<'_>) -> Result<()> {
        let name = prepare_typed_array(&env, &name)?;
        self.inner.forget_recipient(&name);
        Ok(())
    }

    #[napi]
    pub fn forget_worker(&mut self, env: Env, name: Uint16ArraySlice<'_>) -> Result<()> {
        let name = prepare_typed_array(&env, &name)?;
        self.inner.forget_worker(&name);
        Ok(())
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
