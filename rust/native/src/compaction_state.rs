use crate::binding_error;
use ai_agent_sdk_core::memory;
use napi::bindgen_prelude::Result;
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
#[derive(Default)]
pub struct CompactionState {
    inner: RefCell<memory::CompactionState>,
}

#[napi]
impl CompactionState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn consume_pressure_cooldown(&self) -> Result<bool> {
        Ok(self
            .inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .consume_pressure_cooldown())
    }

    #[napi]
    pub fn begin_pressure(&self) -> Result<()> {
        self.inner.try_borrow_mut().map_err(binding_error)?.begin_pressure();
        Ok(())
    }

    #[napi]
    pub fn set_pressure_backoff(&self, steps: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .set_pressure_backoff(steps);
        Ok(())
    }

    #[napi]
    pub fn finish_pressure(&self, estimated: f64, threshold: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .finish_pressure(estimated, threshold);
        Ok(())
    }

    #[napi]
    pub fn fail_pressure(&self) -> Result<()> {
        self.inner.try_borrow_mut().map_err(binding_error)?.fail_pressure();
        Ok(())
    }

    #[napi]
    pub fn is_overflow_turn(&self, turn: f64) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.is_overflow_turn(turn))
    }

    #[napi]
    pub fn reset_overflow_turn(&self, turn: f64) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .reset_overflow_turn(turn);
        Ok(())
    }

    #[napi]
    pub fn allow_overflow(&self, limit: f64) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.allow_overflow(limit))
    }

    #[napi]
    pub fn complete_overflow(&self) -> Result<()> {
        self.inner.try_borrow_mut().map_err(binding_error)?.complete_overflow();
        Ok(())
    }
}
