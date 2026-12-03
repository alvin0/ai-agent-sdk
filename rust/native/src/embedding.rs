use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::embedding;
use ai_agent_sdk_core::embedding::{request, result};
use napi::Env;
use napi::bindgen_prelude::{Float64Array, Float64ArraySlice, Function, Result, Uint8Array, Uint32Array};
use napi_derive::napi;

#[napi(ts_args_type = "requested: number | undefined, read: (fact: number) => boolean")]
pub fn embedding_request_capabilities(requested: Option<f64>, callback: Function<'_, u32, bool>) -> Result<u32> {
    request::request_capabilities(requested, |fact| callback.apply((), fact as u32)).map(|decision| decision as u32)
}

#[napi]
pub fn embedding_token_limit(limit: f64) -> bool {
    request::token_limit_applies(limit)
}

#[napi]
pub fn embedding_token_violations(env: Env, estimates: Float64ArraySlice<'_>, limit: f64) -> Result<Uint32Array> {
    let estimates = prepare_typed_array(&env, &estimates)?;
    Ok(Uint32Array::from(request::oversized_estimates(&estimates, limit)))
}

#[napi]
pub fn embedding_vector_policy() -> Uint8Array {
    Uint8Array::from(result::embedding_vector_policy())
}

#[napi]
pub fn embedding_vector_number_matches(value: f64, expected: Option<f64>) -> bool {
    result::embedding_vector_number_matches(value, expected)
}

#[napi]
pub struct EmbeddingBatchPlanner {
    inner: embedding::EmbeddingBatchPlanner,
}

#[napi]
impl EmbeddingBatchPlanner {
    #[napi(constructor)]
    pub fn new(max_items: f64, max_tokens: f64, max_bytes: f64) -> Result<Self> {
        let inner = embedding::EmbeddingBatchPlanner::new(max_items, max_tokens, max_bytes).map_err(binding_error)?;
        Ok(Self { inner })
    }

    #[napi]
    pub fn offer(&mut self, tokens: f64, bytes: f64) -> bool {
        self.inner.offer(tokens, bytes)
    }

    #[napi]
    pub fn totals(&self, closed: bool) -> Float64Array {
        Float64Array::from(self.inner.totals(closed))
    }
}

#[derive(Default)]
#[napi]
pub struct EmbeddingLimiter {
    inner: embedding::limiter::EmbeddingLimiter,
}

#[napi]
impl EmbeddingLimiter {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn step(&mut self, phase: u8, observed: bool) -> Result<bool> {
        self.inner.step(phase, observed).map_err(binding_error)
    }

    #[napi]
    pub fn dispatch(&mut self, aborted: bool) -> f64 {
        self.inner.dispatch(aborted)
    }

    #[napi]
    pub fn finish(&self) -> u8 {
        self.inner.finish() as u8
    }

    #[napi(getter)]
    pub fn started(&self) -> f64 {
        self.inner.started()
    }
}
