use crate::binding_error;
use ai_agent_sdk_core::embedding;
use ai_agent_sdk_core::embedding::{profile, request, result};
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => boolean")]
    pub type EmbeddingCapabilityReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &EmbeddingCapabilityReader, receiver: &JsValue, fact: u32) -> Result<bool, JsValue>;
}

#[wasm_bindgen(js_name = embeddingRequestCapabilities)]
pub fn embedding_request_capabilities(
    requested: Option<f64>,
    read: &EmbeddingCapabilityReader,
) -> Result<u32, JsValue> {
    request::request_capabilities(requested, |fact| read.invoke(&JsValue::UNDEFINED, fact as u32))
        .map(|decision| decision as u32)
}

#[wasm_bindgen(js_name = embeddingTokenLimit)]
pub fn embedding_token_limit(limit: f64) -> bool {
    request::token_limit_applies(limit)
}

#[wasm_bindgen(js_name = embeddingPositiveInteger)]
pub fn embedding_positive_integer(value: f64) -> bool {
    embedding::usable_limit(value)
}

#[wasm_bindgen(js_name = embeddingTokenViolations)]
pub fn embedding_token_violations(estimates: &[f64], limit: f64) -> Box<[u32]> {
    request::oversized_estimates(estimates, limit).into_boxed_slice()
}

#[wasm_bindgen(js_name = embeddingVectorPolicy)]
pub fn embedding_vector_policy() -> Box<[u8]> {
    Box::new(result::embedding_vector_policy())
}

#[wasm_bindgen(js_name = embeddingVectorNumberMatches)]
pub fn embedding_vector_number_matches(value: f64, expected: Option<f64>) -> bool {
    result::embedding_vector_number_matches(value, expected)
}

#[wasm_bindgen(js_name = embeddingSpaceId)]
pub fn embedding_space_id(words: &[u16]) -> Option<Box<[u16]>> {
    profile::embedding_space_id(words).map(Vec::into_boxed_slice)
}

#[wasm_bindgen(js_name = embeddingSpacesEqual)]
pub fn embedding_spaces_equal(left: &[u16], right: &[u16]) -> Option<bool> {
    profile::embedding_spaces_equal(left, right)
}

#[wasm_bindgen]
pub struct EmbeddingBatchPlanner {
    inner: embedding::EmbeddingBatchPlanner,
}

#[wasm_bindgen]
impl EmbeddingBatchPlanner {
    #[wasm_bindgen(constructor)]
    pub fn new(max_items: f64, max_tokens: f64, max_bytes: f64) -> Result<Self, JsError> {
        let inner = embedding::EmbeddingBatchPlanner::new(max_items, max_tokens, max_bytes).map_err(binding_error)?;
        Ok(Self { inner })
    }

    #[wasm_bindgen]
    pub fn offer(&mut self, tokens: f64, bytes: f64) -> bool {
        self.inner.offer(tokens, bytes)
    }

    #[wasm_bindgen]
    pub fn totals(&self, closed: bool) -> Box<[f64]> {
        Box::new(self.inner.totals(closed))
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct EmbeddingLimiter {
    inner: embedding::limiter::EmbeddingLimiter,
}

#[wasm_bindgen]
impl EmbeddingLimiter {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen]
    pub fn step(&mut self, phase: u8, observed: bool) -> Result<bool, JsError> {
        self.inner.step(phase, observed).map_err(binding_error)
    }

    #[wasm_bindgen]
    pub fn dispatch(&mut self, aborted: bool) -> f64 {
        self.inner.dispatch(aborted)
    }

    #[wasm_bindgen]
    pub fn finish(&self) -> u8 {
        self.inner.finish() as u8
    }

    #[wasm_bindgen(getter)]
    pub fn started(&self) -> f64 {
        self.inner.started()
    }
}
