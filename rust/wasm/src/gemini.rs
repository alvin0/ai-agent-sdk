use ai_agent_sdk_core::wire::gemini;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = geminiSerialize)]
pub fn gemini_serialize(request: &str, dialect: &str) -> String {
    gemini::serialize_json(request, dialect)
}

#[wasm_bindgen(js_name = geminiMetadata)]
pub fn gemini_metadata() -> String {
    gemini::metadata_json()
}

#[wasm_bindgen]
pub struct GeminiTranslator {
    inner: gemini::BindingTranslator,
}

#[wasm_bindgen]
impl GeminiTranslator {
    #[wasm_bindgen(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: gemini::BindingTranslator::new(display_name, request.as_deref()),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        self.inner.push(event, data)
    }

    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}
