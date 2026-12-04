use crate::typed_array::prepare_typed_array;
use ai_agent_sdk_core::observation_keys;
use napi::Env;
use napi::bindgen_prelude::{Float64Array, Result, Uint16Array, Uint16ArraySlice, Utf16String};
use napi_derive::napi;

#[napi]
pub fn observation_key_flags(key: String) -> u32 {
    observation_keys::observation_key_flags(&key)
}

#[napi]
pub fn redact_observation_text(env: Env, value: Uint16ArraySlice<'_>) -> Result<Uint16Array> {
    let units = prepare_typed_array(&env, &value)?;
    let redacted = observation_keys::redact_inline_secrets(&units).unwrap_or_default();
    Ok(Uint16Array::from(redacted))
}

#[napi]
pub fn redact_observation_text_string(value: Utf16String) -> Option<Utf16String> {
    observation_keys::redact_inline_secrets(&value).map(Utf16String::from)
}

#[napi]
pub struct ObservationRedactionScanner {
    inner: observation_keys::ObservationRedactionScanner,
}

#[napi]
impl ObservationRedactionScanner {
    #[napi(constructor)]
    pub fn new(named: bool) -> Self {
        Self {
            inner: observation_keys::ObservationRedactionScanner::new(named),
        }
    }

    #[napi]
    pub fn scan(&mut self, env: Env, chunk: Uint16ArraySlice<'_>, final_window: bool) -> Result<Float64Array> {
        let units = prepare_typed_array(&env, &chunk)?;
        Ok(Float64Array::from(self.inner.scan(&units, final_window)))
    }

    #[napi]
    pub fn scan_text(&mut self, chunk: Utf16String, final_window: bool) -> Float64Array {
        Float64Array::from(self.inner.scan(&chunk, final_window))
    }
}
