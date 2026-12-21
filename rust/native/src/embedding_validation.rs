use crate::typed_array::{prepare_typed_array, typed_array_elements};
use ai_agent_sdk_core::embedding::{
    cache,
    preflight::{self, ProviderClaims},
    validation,
};
use napi::Env;
use napi::bindgen_prelude::{
    Float64ArraySlice, Result, Uint8ArraySlice, Uint16ArraySlice, Uint32Array, Unknown, Utf16String,
};
use napi_derive::napi;

#[napi]
pub fn embedding_cache_key(env: Env, packet: Uint16ArraySlice<'_>) -> Result<Option<String>> {
    let packet = prepare_typed_array(&env, &packet)?;
    Ok(cache::cache_key(&packet))
}

#[napi]
pub fn embedding_cache_extent(length: f64, dimensions: Option<f64>) -> bool {
    cache::cache_extent(length, dimensions)
}

#[napi]
pub fn embedding_valid_purpose(purpose: String) -> bool {
    validation::valid_purpose(&purpose)
}

#[napi]
pub fn embedding_input_fault(env: Env, shape: Uint8ArraySlice<'_>) -> Result<String> {
    let shape = prepare_typed_array(&env, &shape)?;
    validation::input_fault(&shape).map_err(crate::binding_error)
}

#[napi]
pub fn embedding_vector_indexes(
    env: Env,
    expected: Float64ArraySlice<'_>,
    actual: Float64ArraySlice<'_>,
) -> Result<bool> {
    let expected = prepare_typed_array(&env, &expected)?;
    let actual = prepare_typed_array(&env, &actual)?;
    Ok(validation::valid_vector_indexes(&expected, &actual))
}

#[napi]
pub fn embedding_invalid_value(env: Env, values: Float64ArraySlice<'_>) -> Result<Unknown<'static>> {
    crate::js_glue::inspect_f64_packet(env, values, |bytes| {
        bytes
            .as_chunks::<8>()
            .0
            .iter()
            .copied()
            .position(|value| !f64::from_ne_bytes(value).is_finite())
            .and_then(|index| u32::try_from(index).ok())
    })
}

#[napi]
pub fn embedding_matching_positions(env: Env, values: Float64ArraySlice<'_>, expected: f64) -> Result<Uint32Array> {
    let values = prepare_typed_array(&env, &values)?;
    Ok(Uint32Array::from(validation::matching_positions(&values, expected)))
}

#[napi]
pub fn embedding_width_mismatch(env: Env, widths: Float64ArraySlice<'_>, expected: f64) -> Result<Option<u32>> {
    let widths = prepare_typed_array(&env, &widths)?;
    Ok(validation::first_width_mismatch(&widths, expected))
}

#[napi(js_name = "EmbeddingProviderClaims")]
#[derive(Default)]
pub struct EmbeddingProviderClaims {
    inner: ProviderClaims,
}

#[napi]
impl EmbeddingProviderClaims {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn claim(&mut self, embedding: bool, index: u32, packet: Uint16ArraySlice<'_>) -> Result<Option<Uint32Array>> {
        let packet: Vec<u16> = typed_array_elements(&packet)?.collect::<Result<_>>()?;
        Ok(self.inner.claim(embedding, index, &packet).map(Uint32Array::from))
    }

    #[napi]
    pub fn has_default(&self, env: Env, provider: Uint16ArraySlice<'_>) -> Result<bool> {
        let provider = prepare_typed_array(&env, &provider)?;
        Ok(self.inner.has_default(&provider))
    }
}

#[napi]
pub fn embedding_provider_operation(kind: String) -> u8 {
    preflight::operation(&kind)
}

#[napi(js_name = "embeddingSpaceMatchesText")]
pub fn embedding_space_matches_text(actual: Utf16String, expected: Utf16String) -> bool {
    validation::space_matches(&actual, &expected)
}
