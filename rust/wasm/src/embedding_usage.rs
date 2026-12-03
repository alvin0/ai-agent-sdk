use crate::binding_error;
use ai_agent_sdk_core::embedding::usage;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = normalizeEmbeddingUsage)]
pub fn normalize_embedding_usage(input: Option<f64>, total: Option<f64>) -> Box<[f64]> {
    Box::new(usage::normalize_embedding_usage(input, total).encode())
}

#[wasm_bindgen(js_name = embeddingUsageRollupOnce)]
pub fn embedding_usage_rollup_once(input_count: f64, batch_rows: f64, words: &[f64]) -> Result<Box<[f64]>, JsError> {
    usage::embedding_usage_rollup_once(input_count, batch_rows, words)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen]
pub struct EmbeddingUsageRollup {
    inner: usage::EmbeddingUsageRollup,
}

#[wasm_bindgen]
impl EmbeddingUsageRollup {
    #[wasm_bindgen(constructor)]
    pub fn new(input_count: f64) -> Self {
        Self {
            inner: usage::EmbeddingUsageRollup::new(input_count),
        }
    }

    pub fn offer(&mut self, rows: &[f64]) -> Result<Box<[u8]>, JsError> {
        self.inner.offer(rows).map(Vec::into_boxed_slice).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = addIndexes)]
    pub fn add_indexes(&mut self, indexes: &[f64]) {
        self.inner.add_indexes(indexes);
    }

    pub fn finish(&self, batches: f64) -> Box<[f64]> {
        Box::new(self.inner.finish(batches))
    }
}
