use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::history::{
    HistoryIndex as Index, validate_history_end_fields as validate_end, validate_history_metadata as validate,
    validate_history_prune_fields as validate_prune, validate_history_tool_fields as validate_tool,
};
use napi::bindgen_prelude::{Float64ArraySlice, Result, Uint16ArraySlice, Uint32ArraySlice};
use napi::{Env, Error, JsValue};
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
    pub fn compaction_step(&self, handle: u32, operation: u32, flags: u32) -> Result<u32> {
        Ok(self
            .inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .compaction_step(handle, operation, flags))
    }

    #[napi]
    pub fn record_message_triple(&self, first: u32, second: u32, third: u32) -> Result<()> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record_messages(&[first, second, third]);
        Ok(())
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
    pub fn record_messages(&self, env: Env, seqs: Uint32ArraySlice<'_>) -> Result<()> {
        let seqs = prepare_typed_array(&env, &seqs)?;
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record_messages(&seqs);
        Ok(())
    }

    #[napi]
    pub fn record_user_input_range(&self, start: u32, sources: String, cutoff: u32) -> Result<bool> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record_user_input_range(start, sources.as_bytes(), cutoff)
            .ok_or_else(|| Error::from_reason("invalid history input range"))
    }

    #[napi]
    pub fn task_changed_since(&self, seq: u32) -> Result<bool> {
        Ok(self.inner.try_borrow().map_err(binding_error)?.task_changed_since(seq))
    }

    #[napi]
    pub fn record_terminal_input_range(&self, start: u32, sources: String, complete_prefix: bool) -> Result<u32> {
        self.inner
            .try_borrow_mut()
            .map_err(binding_error)?
            .record_terminal_input_range(start, sources.as_bytes(), complete_prefix)
            .ok_or_else(|| Error::from_reason("invalid history input range"))
    }

    #[napi]
    pub fn terminal_input_state(&self, complete_prefix: bool) -> Result<u32> {
        Ok(self
            .inner
            .try_borrow()
            .map_err(binding_error)?
            .terminal_input_state(complete_prefix))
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

#[napi]
pub fn validate_history_tool_fields(phase: u32, flags: u32, value: f64) -> Result<u32> {
    validate_tool(phase, flags, value).map_err(binding_error)
}

#[napi]
pub fn validate_history_prune_fields(original: f64, seq: f64, before: f64, after: f64) -> u32 {
    validate_prune(original, seq, before, after)
}

#[napi]
pub fn validate_history_end_fields(threshold: f64, non_compactable: f64, backoff: f64, cooldown: f64) -> u32 {
    validate_end(threshold, non_compactable, backoff, cooldown)
}

#[napi]
pub fn agent_policy(
    operation: String,
    input: String,
    effect: napi::bindgen_prelude::Function<'_, napi::bindgen_prelude::FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::agent_policy::binding(&operation, &input, |kind, payload| {
        effect
            .call(napi::bindgen_prelude::FnArgs::from((kind.into(), payload)))
            .map_err(|error| error.to_string())
    })
    .map_err(binding_error)
}

#[napi]
pub fn leaf_policy(
    operation: String,
    input: String,
    effect: napi::bindgen_prelude::Function<'_, napi::bindgen_prelude::FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::leaf::binding(&operation, &input, |kind, payload| {
        effect
            .call(napi::bindgen_prelude::FnArgs::from((kind.into(), payload)))
            .map_err(|error| error.to_string())
    })
    .map_err(binding_error)
}

#[napi]
pub fn history_check_bytes(
    sizes: Float64ArraySlice<'_>,
    total: f64,
    max_entry_bytes: f64,
    max_bytes: f64,
) -> Result<napi::bindgen_prelude::Float64Array> {
    let sizes = prepare_typed_array(&Env::from_raw(sizes.value().env), &sizes)?;
    Ok(
        ai_agent_sdk_core::history::storage::check_bytes(&sizes, total, max_entry_bytes, max_bytes)
            .to_vec()
            .into(),
    )
}
