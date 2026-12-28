use super::AgentSessionEngine;
use crate::{assembler::LeafObservationQueue, binding_error, composition::CompositionQueue};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
impl AgentSessionEngine {
    #[wasm_bindgen(js_name = readRecord)]
    pub fn read_record(&mut self, id: &str) -> Result<String, JsError> {
        self.live_mut()?.read_record(id).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = captureBus)]
    pub fn capture_bus(&mut self, queue: &mut LeafObservationQueue, packet: &str) -> Result<String, JsError> {
        self.live_mut()?
            .capture_bus(&mut queue.queue, packet)
            .map_err(binding_error)
    }

    #[wasm_bindgen(js_name = captureLocal)]
    pub fn capture_local(&mut self, queue: &mut CompositionQueue, id: &str) -> Result<String, JsError> {
        self.live_mut()?.capture_local(&mut queue.0, id).map_err(binding_error)
    }
}
