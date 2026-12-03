use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::history::{HistoryIndex as Index, validate_history_metadata as validate};
use napi::Env;
use napi::bindgen_prelude::{Float64ArraySlice, Result, Uint16ArraySlice, Uint32ArraySlice};
use napi_derive::napi;
use std::cell::RefCell;

#[derive(Default)]
#[napi]
pub struct HistoryIndex {
    inner: RefCell<Index>,
}

#[napi]
impl HistoryIndex {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn fork(&self) -> Result<Self> {
        let inner = self.inner.try_borrow().map_err(binding_error)?.clone();
        Ok(Self {
            inner: RefCell::new(inner),
        })
    }

    #[napi]
    pub fn compaction_guard(&self, env: Env, id: Uint16ArraySlice<'_>, action: u32) -> Result<u32> {
        let id = prepare_typed_array(&env, &id)?;
        let inner = self.inner.try_borrow().map_err(binding_error)?;
        Ok(inner.compaction_guard(&id, action))
    }

    #[napi]
    pub fn record_compaction(&self, env: Env, id: Uint16ArraySlice<'_>, action: u32) -> Result<()> {
        let id = prepare_typed_array(&env, &id)?;
        let mut inner = self.inner.try_borrow_mut().map_err(binding_error)?;
        inner.record_compaction(&id, action);
        Ok(())
    }

    #[napi]
    pub fn compaction_outcome(&self, env: Env, id: Uint16ArraySlice<'_>, flags: u32) -> Result<u32> {
        let id = prepare_typed_array(&env, &id)?;
        let inner = self.inner.try_borrow().map_err(binding_error)?;
        Ok(inner.compaction_outcome(&id, flags))
    }

    #[napi]
    pub fn first_invisible(&self, env: Env, targets: Uint32ArraySlice<'_>, skip_zero: bool) -> Result<f64> {
        let targets = prepare_typed_array(&env, &targets)?;
        let inner = self.inner.try_borrow().map_err(binding_error)?;
        Ok(inner.first_invisible(&targets, skip_zero))
    }

    #[napi]
    pub fn has_visible_in_range(&self, from: u32, to: u32) -> Result<bool> {
        Ok(self
            .inner
            .try_borrow()
            .map_err(binding_error)?
            .has_visible_in_range(from, to))
    }

    #[napi]
    pub fn remove_range(&self, from: u32, to: u32) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .remove_range(from, to);
        Ok(())
    }

    #[napi]
    pub fn remove_targets(&self, env: Env, targets: Uint32ArraySlice<'_>) -> Result<()> {
        let targets = prepare_typed_array(&env, &targets)?;
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .remove_targets(&targets);
        Ok(())
    }

    #[napi]
    pub fn record_message(&self, seq: u32) -> Result<()> {
        self.inner.try_borrow_mut().map_err(binding_error)?.record_message(seq);
        Ok(())
    }

    #[napi]
    pub fn free(&self) -> Result<()> {
        *self.inner.try_borrow_mut().map_err(binding_error)? = Index::default();
        Ok(())
    }
}

#[napi]
pub fn validate_history_metadata(env: Env, phase: u32, facts: Float64ArraySlice<'_>) -> Result<u32> {
    let facts = prepare_typed_array(&env, &facts)?;
    validate(phase, &facts).map_err(binding_error)
}
