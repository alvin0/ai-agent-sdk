use ai_agent_sdk_core::wire::responses;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = responsesSerialize)]
pub fn responses_serialize(request: &str, dialect: &str) -> String {
    responses::serialize_json(request, dialect)
}

#[wasm_bindgen(js_name = responsesMetadata)]
pub fn responses_metadata() -> String {
    responses::metadata_json()
}

#[wasm_bindgen]
pub struct ResponsesTranslator {
    inner: responses::BindingTranslator,
}

#[wasm_bindgen]
impl ResponsesTranslator {
    #[wasm_bindgen(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: responses::BindingTranslator::new(display_name, request.as_deref()),
        }
    }

    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        self.inner.push(event, data)
    }

    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}
