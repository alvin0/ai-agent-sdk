use ai_agent_sdk_core::wire::anthropic;
use napi_derive::napi;

#[napi]
pub fn anthropic_serialize(request: String, dialect: String) -> String {
    anthropic::serialize_json(&request, &dialect)
}

#[napi]
pub fn anthropic_metadata() -> String {
    anthropic::metadata_json()
}

#[napi]
pub fn anthropic_headers(dialect: String) -> String {
    anthropic::headers_json(&dialect)
}

#[napi]
pub struct AnthropicTranslator {
    inner: anthropic::BindingTranslator,
}

#[napi]
impl AnthropicTranslator {
    #[napi(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: anthropic::BindingTranslator::new(display_name, request.as_deref()),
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
