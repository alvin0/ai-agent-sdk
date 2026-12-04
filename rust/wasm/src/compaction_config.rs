use ai_agent_sdk_core::compaction_config;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number, fallback: number) => number")]
    pub type ConfigReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ConfigReader, receiver: &JsValue, fact: u32, fallback: f64) -> Result<f64, JsValue>;
}

#[wasm_bindgen(js_name = validateCompactionConfig)]
pub fn validate_compaction_config(read: &ConfigReader) -> Result<u32, JsValue> {
    compaction_config::validate_compaction_config(|fact, fallback| {
        read.invoke(&JsValue::UNDEFINED, fact as u32, fallback)
    })
    .map(|error| error.map_or(0, |error| error as u32))
}
