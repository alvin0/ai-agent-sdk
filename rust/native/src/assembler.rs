use crate::binding_error;
use ai_agent_sdk_core::protocol::assembly;
use napi::bindgen_prelude::{Function, Result, Uint16Array};
use napi_derive::napi;

#[derive(Default)]
#[napi]
pub struct BlockCloseLedger {
    inner: assembly::BlockCloseLedger,
}

#[napi]
impl BlockCloseLedger {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn commit(&mut self, slot: i32, has_block: bool) -> Result<i32> {
        self.inner.commit(slot, has_block).map_err(binding_error)
    }
}

#[derive(Default)]
#[napi]
pub struct LeafAssembler {
    inner: ai_agent_sdk_core::leaf::assembly::Assembly,
}

#[napi]
impl LeafAssembler {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn push_text_delta(&self, index: u32, read: Function<'_, bool, Option<Uint16Array>>) -> Result<()> {
        self.inner.push_text_delta(index, |phase| {
            read.call(phase).map(|words| words.map(|words| words.to_vec()))
        })
    }

    #[napi]
    pub fn apply(
        &self,
        operation: String,
        input: String,
        effect: napi::bindgen_prelude::Function<'_, napi::bindgen_prelude::FnArgs<(String, String)>, String>,
    ) -> Result<String> {
        self.inner
            .binding(&operation, &input, |kind, payload| {
                effect
                    .call(napi::bindgen_prelude::FnArgs::from((kind.into(), payload)))
                    .map_err(|error| error.to_string())
            })
            .map_err(binding_error)
    }
}

#[napi]
pub struct LeafObservationQueue {
    queue: ai_agent_sdk_core::leaf::observation_queue::ObservationQueue,
}

#[napi]
impl LeafObservationQueue {
    #[napi(constructor)]
    pub fn new(events: f64, bytes: f64, batch_items: f64, batch_bytes: f64) -> Result<Self> {
        let queue =
            ai_agent_sdk_core::leaf::observation_queue::ObservationQueue::new(events, bytes, batch_items, batch_bytes)
                .map_err(binding_error)?;
        Ok(Self { queue })
    }

    #[napi]
    pub fn apply(&mut self, operation: String, input: String) -> Result<String> {
        self.queue.binding(&operation, &input).map_err(binding_error)
    }
}
