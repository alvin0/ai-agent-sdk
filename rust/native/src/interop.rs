use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::interop;
use napi::Env;
use napi::bindgen_prelude::{FnArgs, Function, Result, Uint16Array, Uint16ArraySlice, Uint32Array, Uint32ArraySlice};
use napi_derive::napi;
use std::cell::RefCell;

#[napi]
pub fn task_edit(action: u32, status: u32, facts: u32) -> u32 {
    interop::task_edit(action, status, facts)
}

#[napi]
pub fn check_task_graph(env: Env, offsets: Uint32ArraySlice<'_>, blockers: Uint32ArraySlice<'_>) -> Result<f64> {
    let offsets = prepare_typed_array(&env, &offsets)?;
    let blockers = prepare_typed_array(&env, &blockers)?;
    interop::check_task_graph(&offsets, &blockers).map_err(binding_error)
}

#[napi]
pub fn normalize_write_scope(env: Env, scope: Uint16ArraySlice<'_>) -> Result<Uint16Array> {
    let scope = prepare_typed_array(&env, &scope)?;
    interop::normalize_write_scope(&scope)
        .map(Uint16Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn conflicting_write_scopes(
    env: Env,
    left: Uint32ArraySlice<'_>,
    right: Uint32ArraySlice<'_>,
) -> Result<Uint32Array> {
    let left = prepare_typed_array(&env, &left)?;
    let right = prepare_typed_array(&env, &right)?;
    interop::conflicting_write_scopes(&left, &right)
        .map(Uint32Array::from)
        .map_err(binding_error)
}

#[napi]
pub fn managed_worker_state(status: u32) -> u32 {
    interop::managed_worker_state(status)
}

#[derive(Default)]
#[napi]
pub struct WaitGraph {
    inner: RefCell<interop::WaitGraph>,
}

#[napi]
impl WaitGraph {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn apply(
        &self,
        operation: String,
        input: String,
        effect: Function<'_, FnArgs<(String, String)>, String>,
    ) -> Result<String> {
        ai_agent_sdk_core::team::coordination::apply(&self.inner, &operation, &input, |kind, payload| {
            effect
                .call(FnArgs::from((kind.into(), payload.into())))
                .map_err(|error| error.to_string())
        })
        .map_err(binding_error)
    }

    #[napi]
    pub fn would_cycle(&self, env: Env, sender: Uint16ArraySlice<'_>, target: Uint16ArraySlice<'_>) -> Result<bool> {
        let sender = prepare_typed_array(&env, &sender)?;
        let target = prepare_typed_array(&env, &target)?;
        let inner = self.inner.try_borrow().map_err(binding_error)?;
        Ok(inner.would_cycle(&sender, &target))
    }

    #[napi]
    pub fn hold(&self, env: Env, sender: Uint16ArraySlice<'_>, target: Uint16ArraySlice<'_>) -> Result<()> {
        let sender = prepare_typed_array(&env, &sender)?;
        let target = prepare_typed_array(&env, &target)?;
        let mut inner = self.inner.try_borrow_mut().map_err(binding_error)?;
        inner.hold(&sender, &target);
        Ok(())
    }

    #[napi]
    pub fn release(&self, env: Env, sender: Uint16ArraySlice<'_>, target: Uint16ArraySlice<'_>) -> Result<()> {
        let sender = prepare_typed_array(&env, &sender)?;
        let target = prepare_typed_array(&env, &target)?;
        let mut inner = self.inner.try_borrow_mut().map_err(binding_error)?;
        inner.release(&sender, &target);
        Ok(())
    }

    #[napi]
    pub fn clear(&self) -> Result<()> {
        self.inner.try_borrow_mut().map_err(binding_error)?.clear();
        Ok(())
    }
}

#[napi]
pub struct MailboxBudget {
    inner: interop::MailboxBudget,
}

#[napi]
impl MailboxBudget {
    #[napi(constructor)]
    pub fn new(max_messages: f64, max_bytes: f64, evict_oldest: bool) -> Self {
        Self {
            inner: interop::MailboxBudget::new(max_messages, max_bytes, evict_oldest),
        }
    }

    #[napi]
    pub fn reserve(&mut self, bytes: f64) -> f64 {
        self.inner.reserve(bytes).unwrap_or_else(|limit| limit.code())
    }

    #[napi]
    pub fn release(&mut self, bytes: f64) {
        self.inner.release(bytes);
    }

    #[napi]
    pub fn accept(&mut self, bytes: f64) {
        self.inner.accept(bytes);
    }

    #[napi]
    pub fn clear(&mut self) {
        self.inner.clear();
    }
}
