use crate::binding_error;
use ai_agent_sdk_core::sandbox;
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen(js_name = sandboxGrantPlan)]
pub fn sandbox_grant_plan(words: &[u32], compare_units: &[u16], baseline: f64) -> Result<Box<[u32]>, JsError> {
    sandbox::grant_plan(words, compare_units, baseline)
        .map(Vec::into_boxed_slice)
        .map_err(binding_error)
}

#[wasm_bindgen(js_name = sandboxNarrowAuthority)]
pub fn sandbox_narrow_authority(ceiling: f64, requested: f64) -> bool {
    sandbox::narrow_authority(ceiling, requested)
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => boolean")]
    pub type ResourceBreachReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ResourceBreachReader, receiver: &JsValue, fact: u32) -> Result<bool, JsValue>;
}

#[wasm_bindgen(js_name = sandboxResourceBreach)]
pub fn sandbox_resource_breach(read_exceeded: &ResourceBreachReader) -> Result<u32, JsValue> {
    sandbox::resource_breach(|fact| read_exceeded.invoke(&JsValue::UNDEFINED, fact))
}
