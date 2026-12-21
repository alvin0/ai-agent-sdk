use ai_agent_sdk_core::wire::chat;
use napi_derive::napi;

#[napi]
pub fn chat_slots(header: String, settings: String, shapes: String, output: u32) -> String {
    chat::SlotPlan::packet(&header, &settings, &shapes, output)
}

#[napi]
pub fn chat_serialize(request: String, dialect: String) -> String {
    chat::serialize_js_body(&request, &dialect)
}

#[napi]
pub fn chat_project(request: String, dialect: String) -> String {
    chat::project_js_object(&request, &dialect)
}

#[napi]
pub fn chat_operation(operation: String, input: String) -> String {
    chat::operation_json(&operation, &input)
}

#[napi]
pub struct ChatTranslator {
    inner: chat::BindingTranslator,
}

#[napi]
impl ChatTranslator {
    #[napi(constructor)]
    pub fn new(display_name: String, options: String) -> Self {
        Self {
            inner: chat::BindingTranslator::new(display_name, &options),
        }
    }

    #[napi]
    pub fn push(&mut self, data: String) -> String {
        self.inner.push(data)
    }

    #[napi]
    pub fn push_bytes(
        &mut self,
        env: napi::Env,
        bytes: napi::bindgen_prelude::Uint8ArraySlice<'_>,
        limits: String,
    ) -> napi::Result<napi::bindgen_prelude::Unknown<'static>> {
        crate::js_glue::push_sse_chunk(env, bytes, |input| {
            self.inner.push_bytes(input, &limits).map_err(crate::binding_error)
        })
    }

    #[napi]
    pub fn push_packet(&mut self, packet: napi::bindgen_prelude::Uint8Array) -> String {
        self.inner.push_packet(&packet)
    }

    #[napi]
    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}

#[napi]
pub struct ChatSlotPlan {
    inner: chat::SlotPlan,
}

#[napi]
impl ChatSlotPlan {
    #[napi(constructor)]
    pub fn new(header: String, dialect: String) -> Self {
        Self {
            inner: chat::SlotPlan::new(&header, &dialect),
        }
    }

    #[napi]
    pub fn literals(&self) -> String {
        self.inner.literals()
    }

    #[napi]
    pub fn envelope(&self) -> String {
        self.inner.envelope()
    }

    #[napi]
    pub fn operations(&self, tags: String) -> String {
        self.inner.apply(&tags, &[])
    }

    #[napi]
    pub fn body(
        &self,
        env: napi::Env,
        tags: String,
        payload: napi::bindgen_prelude::Uint8ArraySlice<'_>,
    ) -> napi::Result<napi::bindgen_prelude::Unknown<'static>> {
        crate::js_glue::push_sse_chunk(env, payload, |bytes| Ok(self.inner.apply(&tags, bytes).into_bytes()))
    }
}
