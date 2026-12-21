use ai_agent_sdk_core::wire::chat;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen(js_name = chatSlots)]
pub fn chat_slots(header: &str, settings: &str, shapes: &str, output: u32) -> String {
    chat::SlotPlan::packet(header, settings, shapes, output)
}

#[wasm_bindgen(js_name = chatSerialize)]
pub fn chat_serialize(request: &str, dialect: &str) -> String {
    chat::serialize_js_body(request, dialect)
}

#[wasm_bindgen(js_name = chatProject)]
pub fn chat_project(request: &str, dialect: &str) -> String {
    chat::project_js_object(request, dialect)
}

#[wasm_bindgen(js_name = chatOperation)]
pub fn chat_operation(operation: &str, input: &str) -> String {
    chat::operation_json(operation, input)
}

#[wasm_bindgen]
pub struct ChatTranslator {
    inner: chat::BindingTranslator,
}

#[wasm_bindgen]
impl ChatTranslator {
    #[wasm_bindgen(constructor)]
    pub fn new(display_name: String, options: &str) -> Self {
        Self {
            inner: chat::BindingTranslator::new(display_name, options),
        }
    }

    #[wasm_bindgen]
    pub fn push(&mut self, data: String) -> String {
        self.inner.push(data)
    }

    #[wasm_bindgen(js_name = pushBytes)]
    pub fn push_bytes(&mut self, bytes: &[u8], limits: &str) -> Result<Vec<u8>, wasm_bindgen::JsError> {
        self.inner
            .push_bytes(bytes, limits)
            .map_err(|error| wasm_bindgen::JsError::new(&error))
    }

    #[wasm_bindgen(js_name = pushPacket)]
    pub fn push_packet(&mut self, packet: &[u8]) -> String {
        self.inner.push_packet(packet)
    }

    #[wasm_bindgen]
    pub fn finish(&mut self) -> String {
        self.inner.finish()
    }
}

#[wasm_bindgen]
pub struct ChatSlotPlan {
    inner: chat::SlotPlan,
}

#[wasm_bindgen]
impl ChatSlotPlan {
    #[wasm_bindgen(constructor)]
    pub fn new(header: String, dialect: String) -> Self {
        Self {
            inner: chat::SlotPlan::new(&header, &dialect),
        }
    }

    pub fn literals(&self) -> String {
        self.inner.literals()
    }

    pub fn envelope(&self) -> String {
        self.inner.envelope()
    }

    pub fn operations(&self, tags: String) -> String {
        self.inner.apply(&tags, &[])
    }

    // wasm-bindgen uses TextEncoder.encodeInto directly on linear memory.
    #[wasm_bindgen(js_name = bodyText)]
    pub fn body_text(&self, tags: &str, payload: &str) -> String {
        self.inner.apply(tags, payload.as_bytes())
    }
}
