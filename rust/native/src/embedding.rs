use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::embedding;
use ai_agent_sdk_core::embedding::{profile, request, result};
use napi::Env;
use napi::bindgen_prelude::{
    Float64Array, Float64ArraySlice, Function, Result, Uint8Array, Uint16Array, Uint16ArraySlice, Uint32Array,
    Utf16String,
};
use napi_derive::napi;

#[napi(ts_args_type = "requested: number | undefined, read: (fact: number) => boolean")]
pub fn embedding_request_capabilities(requested: Option<f64>, callback: Function<'_, u32, bool>) -> Result<u32> {
    request::request_capabilities(requested, |fact| callback.apply((), fact as u32)).map(|decision| decision as u32)
}

#[napi]
pub fn embedding_token_limit(limit: f64) -> bool {
    request::token_limit_applies(limit)
}

#[napi(js_name = "embeddingPositiveInteger")]
pub fn embedding_positive_integer(value: f64) -> bool {
    embedding::usable_limit(value)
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
pub fn embedding_space_id(env: Env, words: Uint16ArraySlice<'_>) -> Result<Option<Uint16Array>> {
    let words = prepare_typed_array(&env, &words)?;
    Ok(profile::embedding_space_id(&words).map(Uint16Array::from))
}

#[napi]
pub fn embedding_space_id_text(words: Utf16String) -> Option<Utf16String> {
    profile::embedding_space_id(&words).map(Utf16String::from)
}

#[napi]
pub fn embedding_spaces_equal(
    env: Env,
    left: Uint16ArraySlice<'_>,
    right: Uint16ArraySlice<'_>,
) -> Result<Option<bool>> {
    let left = prepare_typed_array(&env, &left)?;
    let right = prepare_typed_array(&env, &right)?;
    Ok(profile::embedding_spaces_equal(&left, &right))
}

#[napi]
pub fn embedding_spaces_equal_text(left: Utf16String, right: Utf16String) -> Option<bool> {
    profile::embedding_spaces_equal(&left, &right)
}

#[napi(object)]
pub struct EmbeddingBatchCredit {
    pub items: f64,
    pub tokens: f64,
    pub bytes: f64,
}

impl EmbeddingBatchCredit {
    fn values(&self) -> [f64; 3] {
        [self.items, self.tokens, self.bytes]
    }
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
    pub fn offer_with_credit(
        &mut self,
        credit: EmbeddingBatchCredit,
        next_tokens: f64,
        next_bytes: f64,
    ) -> Result<Float64Array> {
        self.inner
            .offer_with_credit(credit.values(), next_tokens, next_bytes)
            .map(Float64Array::from)
            .map_err(binding_error)
    }

    #[napi]
    pub fn finish_credit(&mut self, credit: EmbeddingBatchCredit) -> Result<Float64Array> {
        self.inner
            .finish_credit(credit.values())
            .map(Float64Array::from)
            .map_err(binding_error)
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
