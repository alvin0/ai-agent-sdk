use ai_agent_sdk_core::registry_topology::{self, RegistryAdapterSlots};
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

#[wasm_bindgen]
#[derive(Default)]
pub struct NamedRegistryRoutes {
    inner: registry_topology::RegistryAdapterSlots,
}

#[wasm_bindgen]
impl NamedRegistryRoutes {
    #[wasm_bindgen]
    pub fn identity(&mut self) -> Result<String, js_sys::RangeError> {
        self.inner
            .identity()
            .ok_or_else(|| js_sys::RangeError::new(RegistryAdapterSlots::IDENTITIES_EXHAUSTED))
    }

    #[wasm_bindgen]
    pub fn exchange(&mut self, packet: String) -> Result<Vec<u32>, js_sys::RangeError> {
        self.inner
            .exchange(&packet)
            .ok_or_else(|| js_sys::RangeError::new(RegistryAdapterSlots::SLOTS_EXHAUSTED))
    }

    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn get(&self, route: &str) -> u32 {
        self.inner.get(route)
    }

    #[wasm_bindgen]
    pub fn set(&mut self, route: String) -> Result<Box<[u32]>, js_sys::RangeError> {
        self.inner
            .set(route)
            .map(|pair| Box::from(pair.as_slice()))
            .ok_or_else(|| js_sys::RangeError::new(RegistryAdapterSlots::SLOTS_EXHAUSTED))
    }

    #[wasm_bindgen]
    pub fn remove(&mut self, route: &str) -> u32 {
        self.inner.remove(route)
    }

    #[wasm_bindgen]
    pub fn ordered(&self) -> Box<[u32]> {
        self.inner.ordered().collect()
    }
}

#[wasm_bindgen(js_name = admitTool)]
pub fn admit_tool(name: String, description: String, duration: Option<f64>, tokens: Option<f64>) -> f64 {
    ai_agent_sdk_core::tool::definition::admit_tool(&name, &description, duration, tokens)
}

#[wasm_bindgen(js_name = registryAdmission)]
pub fn registry_admission(packet: String) -> String {
    ai_agent_sdk_core::runtime::registry::admission(&packet)
}

#[wasm_bindgen(js_name = admitPrograms)]
pub fn admit_programs(packet: String) -> String {
    ai_agent_sdk_core::tool::grant::host_admission(&packet)
}

#[wasm_bindgen(js_name = randomDraw)]
pub fn random_draw(draw: &str, layout: &str, attempt: u32) -> Option<String> {
    ai_agent_sdk_core::leaf::identifier::random_draw(draw, layout, attempt)
}
