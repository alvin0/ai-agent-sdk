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

#[derive(Default)]
#[napi]
pub struct TeamOrderedSlots {
    inner: ai_agent_sdk_core::team::OrderedSlots,
}

#[napi]
impl TeamOrderedSlots {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn allocate(&mut self) -> Result<u32> {
        self.inner
            .allocate()
            .ok_or_else(|| binding_error("Team slot capacity exhausted"))
    }

    #[napi]
    pub fn clear(&mut self) {
        self.inner.clear();
    }

    #[napi]
    pub fn insert(&mut self, slot: u32) {
        self.inner.insert(slot);
    }

    #[napi]
    pub fn retain(&mut self, slot: u32, limit: u32) -> u32 {
        self.inner.retain(slot, limit as usize)
    }

    #[napi]
    pub fn remove(&mut self, slot: u32) -> bool {
        self.inner.remove(slot)
    }

    #[napi]
    pub fn slots(&self) -> Uint32Array {
        Uint32Array::from(self.inner.slots())
    }

    #[napi]
    pub fn drain(&mut self, limit: u32) -> Uint32Array {
        Uint32Array::from(self.inner.drain(limit as usize))
    }
}

#[napi]
pub struct TeamRosterState {
    inner: ai_agent_sdk_core::team::Roster,
}

#[napi]
impl TeamRosterState {
    #[napi(constructor)]
    pub fn new(id: String, limit: f64) -> Self {
        Self {
            inner: ai_agent_sdk_core::team::Roster::new(id, limit),
        }
    }

    #[napi]
    pub fn apply(&mut self, command: String) -> Result<String> {
        self.inner.apply(&command).map_err(binding_error)
    }
}
