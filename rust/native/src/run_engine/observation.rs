use super::AgentSessionEngine;
use crate::{assembler::LeafObservationQueue, binding_error, composition::CompositionQueue};
use napi::Result;
use napi_derive::napi;

#[napi]
impl AgentSessionEngine {
    #[napi]
    pub fn read_record(&mut self, id: String) -> Result<String> {
        self.live_mut()?.read_record(&id).map_err(binding_error)
    }

    #[napi]
    pub fn capture_bus(&mut self, queue: &mut LeafObservationQueue, packet: String) -> Result<String> {
        self.live_mut()?
            .capture_bus(&mut queue.queue, &packet)
            .map_err(binding_error)
    }

    #[napi]
    pub fn capture_local(&mut self, queue: &mut CompositionQueue, id: String) -> Result<String> {
        self.live_mut()?.capture_local(&mut queue.0, &id).map_err(binding_error)
    }
}
