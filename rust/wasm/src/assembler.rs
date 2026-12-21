use crate::{binding_error, history::AgentPolicyEffect};
use ai_agent_sdk_core::protocol::assembly;
use wasm_bindgen::{JsCast, JsError, JsValue, prelude::wasm_bindgen};

#[derive(Default)]
#[wasm_bindgen]
pub struct BlockCloseLedger {
    inner: assembly::BlockCloseLedger,
}

#[wasm_bindgen]
impl BlockCloseLedger {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn commit(&mut self, slot: i32, has_block: bool) -> Result<i32, JsError> {
        self.inner.commit(slot, has_block).map_err(binding_error)
    }
}

#[derive(Default)]
#[wasm_bindgen]
pub struct LeafAssembler {
    inner: ai_agent_sdk_core::leaf::assembly::Assembly,
}

#[wasm_bindgen]
impl LeafAssembler {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[wasm_bindgen(js_name = pushTextDelta)]
    pub fn push_text_delta(&self, index: u32, read: &js_sys::Function) -> Result<(), JsValue> {
        self.inner.push_text_delta(index, |phase| {
            let words = read.call1(&JsValue::UNDEFINED, &JsValue::from_bool(phase))?;
            Ok((!words.is_undefined()).then(|| words.unchecked_ref::<js_sys::Uint16Array>().to_vec()))
        })
    }

    pub fn apply(&self, operation: &str, input: &str, effect: &AgentPolicyEffect) -> Result<String, JsError> {
        self.inner
            .binding(operation, input, |kind, payload| {
                effect
                    .invoke(&wasm_bindgen::JsValue::NULL, kind, &payload)
                    .map_err(|_| "Synchronous Core host effect failed".to_owned())
            })
            .map_err(binding_error)
    }
}

#[wasm_bindgen]
pub struct LeafObservationQueue {
    queue: ai_agent_sdk_core::leaf::observation_queue::ObservationQueue,
}

#[wasm_bindgen]
impl LeafObservationQueue {
    #[wasm_bindgen(constructor)]
    pub fn new(events: f64, bytes: f64, batch_items: f64, batch_bytes: f64) -> std::result::Result<Self, JsError> {
        let queue =
            ai_agent_sdk_core::leaf::observation_queue::ObservationQueue::new(events, bytes, batch_items, batch_bytes)
                .map_err(binding_error)?;
        Ok(Self { queue })
    }

    pub fn apply(&mut self, operation: &str, input: &str) -> std::result::Result<String, JsError> {
        self.queue.binding(operation, input).map_err(binding_error)
    }
}
