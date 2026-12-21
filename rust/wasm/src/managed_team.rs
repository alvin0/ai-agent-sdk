use crate::binding_error;
use ai_agent_sdk_core::interop;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(index: number, fact: number) => number")]
    pub type ManagedTeamReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ManagedTeamReader, receiver: &JsValue, index: u32, fact: u32) -> Result<u32, JsValue>;
}

#[wasm_bindgen(js_name = managedDependenciesReady)]
pub fn managed_dependencies_ready(count: u32, read: &ManagedTeamReader) -> Result<bool, JsValue> {
    interop::dependencies_ready(count, |index, fact| read.invoke(&JsValue::UNDEFINED, index, fact))
}

#[wasm_bindgen(js_name = managedDependentReleasePlan)]
pub fn managed_dependent_release_plan(count: u32, read: &ManagedTeamReader) -> Result<Box<[u32]>, JsValue> {
    interop::dependent_release_plan(count, |index, fact| read.invoke(&JsValue::UNDEFINED, index, fact))
        .map(Vec::into_boxed_slice)
}

#[derive(Default)]
#[wasm_bindgen]
pub struct ManagedSpawnOrder {
    inner: interop::ManagedSpawnOrder,
}

#[wasm_bindgen]
impl ManagedSpawnOrder {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn enqueue(&mut self) -> Result<u32, JsError> {
        self.inner.enqueue().map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn cancel(&mut self, id: u32) -> bool {
        self.inner.cancel(id)
    }

    #[wasm_bindgen]
    pub fn shift(&mut self, free: f64) -> f64 {
        self.inner.shift(free)
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct ManagedBatchState {
    inner: interop::ManagedBatchState,
}

#[wasm_bindgen]
impl ManagedBatchState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn assign(&mut self, slot: u32) -> Result<(), JsError> {
        self.inner.assign(slot).map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn update(&mut self, slot: u32, status: u32, usable: bool) -> Result<bool, JsError> {
        self.inner.update(slot, status, usable).map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn view(&self) -> Result<Box<[u32]>, JsError> {
        self.inner.view().map(Vec::into_boxed_slice).map_err(binding_error)
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct TeamOrderedSlots {
    inner: ai_agent_sdk_core::team::OrderedSlots,
}

#[wasm_bindgen]
impl TeamOrderedSlots {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn allocate(&mut self) -> Result<u32, JsError> {
        self.inner
            .allocate()
            .ok_or_else(|| binding_error("Team slot capacity exhausted"))
    }

    pub fn clear(&mut self) {
        self.inner.clear();
    }

    #[wasm_bindgen]
    pub fn insert(&mut self, slot: u32) {
        self.inner.insert(slot);
    }

    #[wasm_bindgen]
    pub fn retain(&mut self, slot: u32, limit: u32) -> u32 {
        self.inner.retain(slot, limit as usize)
    }

    #[wasm_bindgen]
    pub fn remove(&mut self, slot: u32) -> bool {
        self.inner.remove(slot)
    }

    #[wasm_bindgen]
    pub fn slots(&self) -> Box<[u32]> {
        Vec::into_boxed_slice(self.inner.slots())
    }

    #[wasm_bindgen]
    pub fn drain(&mut self, limit: u32) -> Box<[u32]> {
        Vec::into_boxed_slice(self.inner.drain(limit as usize))
    }
}

#[wasm_bindgen]
pub struct TeamRosterState {
    inner: ai_agent_sdk_core::team::Roster,
}

#[wasm_bindgen]
impl TeamRosterState {
    #[wasm_bindgen(constructor)]
    pub fn new(id: String, limit: f64) -> Self {
        Self {
            inner: ai_agent_sdk_core::team::Roster::new(id, limit),
        }
    }

    #[wasm_bindgen]
    pub fn apply(&mut self, command: String) -> Result<String, JsError> {
        self.inner.apply(&command).map_err(binding_error)
    }
}
