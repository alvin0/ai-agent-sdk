use ai_agent_sdk_core::tool_output::evidence;
use napi::bindgen_prelude::{Env, Result, Uint8ArraySlice, Uint32Array, Uint32ArraySlice};
use napi_derive::napi;

use crate::typed_array::prepare_typed_array;

#[napi]
pub fn evidence_diagnostic_lines(env: Env, classification: Uint8ArraySlice<'_>) -> Result<Uint32Array> {
    let classification = prepare_typed_array(&env, &classification)?;
    Ok(Uint32Array::from(evidence::diagnostic_lines(&classification)))
}

#[napi]
pub struct EvidenceSelection {
    inner: evidence::EvidenceSelection,
}

#[napi]
impl EvidenceSelection {
    #[napi(constructor)]
    pub fn new(line_count: u32) -> Self {
        Self {
            inner: evidence::EvidenceSelection::new(line_count),
        }
    }

    #[napi]
    pub fn accept_line(&mut self, line: f64) -> bool {
        self.inner.accept_line(line)
    }

    #[napi]
    pub fn selected(&self) -> Uint32Array {
        Uint32Array::from(self.inner.selected().to_vec())
    }

    #[napi]
    pub fn covers(&self, env: Env, required: Uint32ArraySlice<'_>) -> Result<bool> {
        let required = prepare_typed_array(&env, &required)?;
        Ok(self.inner.covers(&required))
    }
}
