use ai_agent_sdk_core::embedding::activation::Activation;
use ai_agent_sdk_core::embedding::manager::{HandleCache, Topology};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
pub struct EmbeddingHandleCache(HandleCache);

#[wasm_bindgen]
impl EmbeddingHandleCache {
    #[wasm_bindgen(constructor)]
    pub fn new(capacity: u32) -> Self {
        Self(HandleCache::new(capacity))
    }

    pub fn touch(&mut self, id: u32) -> u32 {
        self.0.touch(id)
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

#[wasm_bindgen]
pub struct EmbeddingTopology(Topology);

#[wasm_bindgen]
impl EmbeddingTopology {
    #[wasm_bindgen(constructor)]
    pub fn new(words: &[u32]) -> Self {
        Self(Topology::new(words))
    }

    pub fn resolve(&self, route: u32, model: u32) -> u32 {
        self.0.resolve(route, model)
    }

    pub fn conflict(&self, route: u32, owner: u32, models: &[u32]) -> u32 {
        self.0.conflict(route, owner, models)
    }
}

#[wasm_bindgen]
#[derive(Default)]
pub struct EmbeddingActivation(Activation);

#[wasm_bindgen]
impl EmbeddingActivation {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = canSetup)]
    pub fn can_setup(&self) -> bool {
        self.0.can_setup()
    }

    #[wasm_bindgen(js_name = canDispose)]
    pub fn can_dispose(&self) -> bool {
        self.0.can_dispose()
    }

    #[wasm_bindgen(js_name = seal)]
    pub fn seal(&mut self) {
        self.0.seal();
    }

    #[wasm_bindgen(js_name = commit)]
    pub fn commit(&mut self) {
        self.0.commit();
    }

    #[wasm_bindgen(js_name = beginCleanup)]
    pub fn begin_cleanup(&mut self) -> u8 {
        self.0.begin_cleanup()
    }
}

#[wasm_bindgen]
pub struct EmbeddingCompositionState(ai_agent_sdk_core::composition::EmbeddingState);

#[wasm_bindgen]
impl EmbeddingCompositionState {
    #[wasm_bindgen(constructor)]
    pub fn new(capacity: u32) -> Self {
        Self(ai_agent_sdk_core::composition::EmbeddingState::new(capacity))
    }

    pub fn apply(&mut self, operation: &str, input: &str) -> Result<String, wasm_bindgen::JsError> {
        self.0
            .binding(operation, input)
            .map_err(|error| wasm_bindgen::JsError::new(&error.to_string()))
    }
}
