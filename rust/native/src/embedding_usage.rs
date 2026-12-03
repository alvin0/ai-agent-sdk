use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::embedding::usage;
use napi::Env;
use napi::bindgen_prelude::{Float64Array, Float64ArraySlice, Result, Uint8Array};
use napi_derive::napi;

#[napi]
pub fn normalize_embedding_usage(input: Option<f64>, total: Option<f64>) -> Float64Array {
    Float64Array::from(usage::normalize_embedding_usage(input, total).encode())
}

#[napi]
pub fn embedding_usage_rollup_once(
    env: Env,
    input_count: f64,
    batch_rows: f64,
    words: Float64ArraySlice<'_>,
) -> Result<Float64Array> {
    let words = prepare_typed_array(&env, &words)?;
    usage::embedding_usage_rollup_once(input_count, batch_rows, &words)
        .map(Float64Array::from)
        .map_err(binding_error)
}

#[napi]
pub struct EmbeddingUsageRollup {
    inner: usage::EmbeddingUsageRollup,
}

#[napi]
impl EmbeddingUsageRollup {
    #[napi(constructor)]
    pub fn new(input_count: f64) -> Self {
        Self {
            inner: usage::EmbeddingUsageRollup::new(input_count),
        }
    }

    #[napi]
    pub fn offer(&mut self, env: Env, rows: Float64ArraySlice<'_>) -> Result<Uint8Array> {
        let rows = prepare_typed_array(&env, &rows)?;
        self.inner.offer(&rows).map(Uint8Array::from).map_err(binding_error)
    }

    #[napi]
    pub fn add_indexes(&mut self, env: Env, indexes: Float64ArraySlice<'_>) -> Result<()> {
        let indexes = prepare_typed_array(&env, &indexes)?;
        self.inner.add_indexes(&indexes);
        Ok(())
    }

    #[napi]
    pub fn finish(&self, batches: f64) -> Float64Array {
        Float64Array::from(self.inner.finish(batches))
    }
}
