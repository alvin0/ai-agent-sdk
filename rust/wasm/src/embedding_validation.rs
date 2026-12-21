use ai_agent_sdk_core::embedding::{
    cache,
    preflight::{self, ProviderClaims},
    validation,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = embeddingCacheKey)]
pub fn embedding_cache_key(packet: &[u16]) -> Option<String> {
    cache::cache_key(packet)
}

#[wasm_bindgen(js_name = embeddingCacheExtent)]
pub fn embedding_cache_extent(length: f64, dimensions: Option<f64>) -> bool {
    cache::cache_extent(length, dimensions)
}

#[wasm_bindgen(js_name = embeddingValidPurpose)]
pub fn embedding_valid_purpose(purpose: &str) -> bool {
    validation::valid_purpose(purpose)
}

#[wasm_bindgen(js_name = embeddingInputFault)]
pub fn embedding_input_fault(shape: &[u8]) -> Result<String, wasm_bindgen::JsError> {
    validation::input_fault(shape).map_err(crate::binding_error)
}

#[wasm_bindgen(js_name = embeddingVectorIndexes)]
pub fn embedding_vector_indexes(expected: &[f64], actual: &[f64]) -> bool {
    validation::valid_vector_indexes(expected, actual)
}

#[wasm_bindgen(js_name = embeddingInvalidValue)]
pub fn embedding_invalid_value(values: &[f64]) -> Option<u32> {
    validation::first_invalid_value(values)
}

#[wasm_bindgen(js_name = embeddingMatchingPositions)]
pub fn embedding_matching_positions(values: &[f64], expected: f64) -> Box<[u32]> {
    validation::matching_positions(values, expected).into_boxed_slice()
}

#[wasm_bindgen(js_name = embeddingWidthMismatch)]
pub fn embedding_width_mismatch(widths: &[f64], expected: f64) -> Option<u32> {
    validation::first_width_mismatch(widths, expected)
}

#[wasm_bindgen]
#[derive(Default)]
pub struct EmbeddingProviderClaims {
    inner: ProviderClaims,
}

#[wasm_bindgen]
impl EmbeddingProviderClaims {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn claim(&mut self, embedding: bool, index: u32, packet: &[u16]) -> Option<Box<[u32]>> {
        self.inner.claim(embedding, index, packet).map(Box::<[u32]>::from)
    }

    #[wasm_bindgen(js_name = hasDefault)]
    pub fn has_default(&self, provider: &[u16]) -> bool {
        self.inner.has_default(provider)
    }
}

#[wasm_bindgen(js_name = embeddingProviderOperation)]
pub fn embedding_provider_operation(kind: &str) -> u8 {
    preflight::operation(kind)
}

#[wasm_bindgen(js_name = embeddingSpaceMatches)]
pub fn embedding_space_matches(actual: &[u16], expected: &[u16]) -> bool {
    validation::space_matches(actual, expected)
}
