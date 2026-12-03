use crate::binding_error;
use ai_agent_sdk_core::interop;
use napi::bindgen_prelude::{FnArgs, Function, Result, Uint32Array};
use napi_derive::napi;

type Reader<'a> = Function<'a, FnArgs<(u32, u32)>, u32>;

#[napi(ts_args_type = "count: number, read: (index: number, fact: number) => number")]
pub fn managed_dependencies_ready(count: u32, read: Reader<'_>) -> Result<bool> {
    interop::dependencies_ready(count, |index, fact| read.apply((), (index, fact).into()))
}

#[napi(ts_args_type = "count: number, read: (index: number, fact: number) => number")]
pub fn managed_dependent_release_plan(count: u32, read: Reader<'_>) -> Result<Uint32Array> {
    interop::dependent_release_plan(count, |index, fact| read.apply((), (index, fact).into())).map(Uint32Array::from)
}

#[derive(Default)]
#[napi]
pub struct ManagedSpawnOrder {
    inner: interop::ManagedSpawnOrder,
}

#[napi]
impl ManagedSpawnOrder {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn enqueue(&mut self) -> Result<u32> {
        self.inner.enqueue().map_err(binding_error)
    }

    #[napi]
    pub fn cancel(&mut self, id: u32) -> bool {
        self.inner.cancel(id)
    }

    #[napi]
    pub fn shift(&mut self, free: f64) -> f64 {
        self.inner.shift(free)
    }
}

#[derive(Default)]
#[napi]
pub struct ManagedBatchState {
    inner: interop::ManagedBatchState,
}

#[napi]
impl ManagedBatchState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn assign(&mut self, slot: u32) -> Result<()> {
        self.inner.assign(slot).map_err(binding_error)
    }

    #[napi]
    pub fn update(&mut self, slot: u32, status: u32, usable: bool) -> Result<bool> {
        self.inner.update(slot, status, usable).map_err(binding_error)
    }

    #[napi]
    pub fn view(&self) -> Result<Uint32Array> {
        self.inner.view().map(Uint32Array::from).map_err(binding_error)
    }
}
