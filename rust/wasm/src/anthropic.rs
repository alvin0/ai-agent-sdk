use ai_agent_sdk_core::wire::anthropic;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = anthropicSerialize)]
pub fn anthropic_serialize(request: &str, dialect: &str) -> String {
    anthropic::serialize_json(request, dialect)
}

#[wasm_bindgen(js_name = anthropicMetadata)]
pub fn anthropic_metadata() -> String {
    anthropic::metadata_json()
}

#[wasm_bindgen(js_name = anthropicHeaders)]
pub fn anthropic_headers(dialect: &str) -> String {
    anthropic::headers_json(dialect)
}

#[wasm_bindgen]
pub struct AnthropicTranslator {
    inner: anthropic::BindingTranslator,
}

#[wasm_bindgen]
impl AnthropicTranslator {
    #[wasm_bindgen(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: anthropic::BindingTranslator::new(display_name, request.as_deref()),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        self.inner.push(event, data)
    }

    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}
