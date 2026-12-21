use ai_agent_sdk_core::wire::gemini;
use napi_derive::napi;

#[napi]
pub fn gemini_serialize(request: String, dialect: String) -> String {
    gemini::serialize_json(&request, &dialect)
}

#[napi]
pub fn gemini_metadata() -> String {
    gemini::metadata_json()
}

#[napi]
pub struct GeminiTranslator {
    inner: gemini::BindingTranslator,
}

#[napi]
impl GeminiTranslator {
    #[napi(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: gemini::BindingTranslator::new(display_name, request.as_deref()),
        }
    }

    #[napi]
    pub fn push(&mut self, event: Option<String>, data: String) -> String {
        self.inner.push(event, data)
    }

    #[napi]
    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}
