use ai_agent_sdk_core::registry_topology::{self, RegistryAdapterSlots};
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

#[napi]
#[derive(Default)]
pub struct NamedRegistryRoutes {
    inner: registry_topology::RegistryAdapterSlots,
}

#[napi]
impl NamedRegistryRoutes {
    #[napi]
    pub fn identity(&mut self, env: Env) -> Result<Option<String>> {
        route_token(env, self.inner.identity(), RegistryAdapterSlots::IDENTITIES_EXHAUSTED)
    }

    #[napi]
    pub fn exchange(&mut self, env: Env, packet: String) -> Result<Option<Uint32Array>> {
        route_token(
            env,
            self.inner.exchange(&packet).map(Uint32Array::from),
            RegistryAdapterSlots::SLOTS_EXHAUSTED,
        )
    }

    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn get(&self, route: String) -> u32 {
        self.inner.get(&route)
    }

    #[napi]
    pub fn set(&mut self, env: Env, route: String) -> Result<Option<Uint32Array>> {
        let slot = self.inner.set(route).map(|pair| Uint32Array::from(pair.to_vec()));
        route_token(env, slot, RegistryAdapterSlots::SLOTS_EXHAUSTED)
    }

    #[napi]
    pub fn remove(&mut self, route: String) -> u32 {
        self.inner.remove(&route)
    }

    #[napi]
    pub fn ordered(&self) -> Uint32Array {
        Uint32Array::from(self.inner.ordered().collect::<Vec<_>>())
    }
}

#[napi]
pub fn admit_tool(name: String, description: String, duration: Option<f64>, tokens: Option<f64>) -> f64 {
    ai_agent_sdk_core::tool::definition::admit_tool(&name, &description, duration, tokens)
}

#[napi]
pub fn registry_admission(packet: String) -> String {
    ai_agent_sdk_core::runtime::registry::admission(&packet)
}

#[napi]
pub fn admit_programs(packet: String) -> String {
    ai_agent_sdk_core::tool::grant::host_admission(&packet)
}

#[napi]
pub fn random_draw(draw: String, layout: String, attempt: u32) -> Option<String> {
    ai_agent_sdk_core::leaf::identifier::random_draw(&draw, &layout, attempt)
}

fn route_token<T>(env: Env, token: Option<T>, message: &str) -> Result<Option<T>> {
    if token.is_none() {
        env.throw_range_error(message, None)?;
    }
    Ok(token)
}
