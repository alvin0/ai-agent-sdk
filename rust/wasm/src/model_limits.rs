use ai_agent_sdk_core::model_limits;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type ModelInputFactReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ModelInputFactReader, receiver: &JsValue, fact: u32) -> Result<u32, JsValue>;

    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type ModelMetadataFactReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke_metadata(reader: &ModelMetadataFactReader, receiver: &JsValue, fact: u32) -> Result<f64, JsValue>;
}

#[wasm_bindgen(js_name = modelDefaultOutput)]
pub fn model_default_output(requested: f64, output_ceiling: f64, context_window: f64) -> f64 {
    model_limits::default_output(requested, output_ceiling, context_window)
}

#[wasm_bindgen(js_name = modelTokenLimitExceeded)]
pub fn model_token_limit_exceeded(requested: f64, limit: f64, reserve_input: bool) -> bool {
    model_limits::token_limit_exceeded(requested, limit, reserve_input)
}

#[wasm_bindgen(js_name = modelInputPlan)]
pub fn model_input_plan(read: &ModelInputFactReader) -> Result<u32, JsValue> {
    model_limits::model_input_plan(|fact| read.invoke(&JsValue::UNDEFINED, fact as u32)).map(|plan| plan as u32)
}

#[wasm_bindgen(js_name = modelMetadataPlan)]
pub fn model_metadata_plan(read: &ModelMetadataFactReader) -> Result<u32, JsValue> {
    model_limits::metadata::validate(|fact| read.invoke_metadata(&JsValue::UNDEFINED, fact as u32))
        .map(|issue| issue as u32)
}

#[wasm_bindgen(js_name = modelRuntimeDecision)]
pub fn model_runtime_decision(operation: u32, read: &ModelInputFactReader) -> Result<u32, JsValue> {
    ai_agent_sdk_core::runtime::policy::decide(operation, |fact| read.invoke(&JsValue::UNDEFINED, fact))
}

#[wasm_bindgen(js_name = catalogPacket)]
pub fn catalog_packet(operation: &str, input: &str) -> String {
    model_limits::window::packet(operation, input)
}

#[wasm_bindgen(js_name = modelCallPacket)]
pub fn model_call_packet(operation: &str, input: &str) -> String {
    ai_agent_sdk_core::runtime::model_call_packet(operation, input)
}
