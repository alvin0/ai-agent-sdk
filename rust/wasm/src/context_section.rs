use ai_agent_sdk_core::context_section;
use wasm_bindgen::{JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(fact: number) => number")]
    pub type ContextSectionReader;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(reader: &ContextSectionReader, receiver: &JsValue, fact: u32) -> Result<f64, JsValue>;
}

#[wasm_bindgen(js_name = contextSectionDecision)]
pub fn context_section_decision(read: &ContextSectionReader, max_text_bytes: f64) -> Result<u32, JsValue> {
    context_section::context_section_decision(|fact| read.invoke(&JsValue::UNDEFINED, fact as u32), max_text_bytes)
        .map(|decision| decision as u32)
}

#[wasm_bindgen(js_name = contextSectionNeedsResync)]
pub fn context_section_needs_resync(adopted: bool, same_generation: bool) -> bool {
    context_section::context_section_needs_resync(adopted, same_generation)
}
