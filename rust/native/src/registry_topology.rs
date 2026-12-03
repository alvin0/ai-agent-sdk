use ai_agent_sdk_core::registry_topology;
use napi::Env;
use napi::bindgen_prelude::{Error, Result, Uint32Array, Uint32ArraySlice};
use napi_derive::napi;

use crate::typed_array::prepare_typed_array;

#[napi]
#[derive(Default)]
pub struct RegistryTopology {
    inner: registry_topology::RegistryTopology,
}

#[napi]
impl RegistryTopology {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn get(&self, route: u32) -> u32 {
        self.inner.get(route)
    }

    #[napi]
    pub fn set(&mut self, route: u32, registration: u32) -> u32 {
        self.inner.set(route, registration)
    }

    #[napi]
    pub fn remove(&mut self, route: u32, expected: u32) -> u32 {
        self.inner.remove(route, expected)
    }

    #[napi]
    pub fn ordered(&self) -> Uint32Array {
        Uint32Array::from(self.inner.ordered().collect::<Vec<_>>())
    }
}

#[napi]
pub fn select_registry_model(
    env: Env,
    words: Uint32ArraySlice<'_>,
    explicit_route: u32,
    explicit_id: bool,
) -> Result<u32> {
    let words = prepare_typed_array(&env, &words)?;
    registry_topology::select_model_words(&words, explicit_route, explicit_id)
        .ok_or_else(|| Error::from_reason("invalid registry model configuration"))
}
