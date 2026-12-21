use ai_agent_sdk_core::wire::responses;
use napi_derive::napi;

#[napi]
pub fn responses_serialize(request: String, dialect: String) -> String {
    responses::serialize_json(&request, &dialect)
}

#[napi]
pub fn responses_metadata() -> String {
    responses::metadata_json()
}

#[napi]
pub struct ResponsesTranslator {
    inner: responses::BindingTranslator,
}

#[napi]
impl ResponsesTranslator {
    #[napi(constructor)]
    pub fn new(display_name: String, request: Option<String>) -> Self {
        Self {
            inner: responses::BindingTranslator::new(display_name, request.as_deref()),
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
