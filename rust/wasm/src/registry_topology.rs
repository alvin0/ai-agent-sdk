use ai_agent_sdk_core::registry_topology;
use wasm_bindgen::prelude::{JsError, wasm_bindgen};

#[wasm_bindgen]
#[derive(Default)]
pub struct RegistryTopology {
    inner: registry_topology::RegistryTopology,
}

#[wasm_bindgen]
impl RegistryTopology {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn get(&self, route: u32) -> u32 {
        self.inner.get(route)
    }

    #[wasm_bindgen]
    pub fn set(&mut self, route: u32, registration: u32) -> u32 {
        self.inner.set(route, registration)
    }

    #[wasm_bindgen]
    pub fn remove(&mut self, route: u32, expected: u32) -> u32 {
        self.inner.remove(route, expected)
    }

    #[wasm_bindgen]
    pub fn ordered(&self) -> Box<[u32]> {
        self.inner.ordered().collect()
    }
}

#[wasm_bindgen(js_name = selectRegistryModel)]
pub fn select_registry_model(words: &[u32], explicit_route: u32, explicit_id: bool) -> Result<u32, JsError> {
    registry_topology::select_model_words(words, explicit_route, explicit_id)
        .ok_or_else(|| JsError::new("invalid registry model configuration"))
}
