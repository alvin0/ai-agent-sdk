use super::{RefCell, RustTask, binding_error, sync_effects};
use ai_agent_sdk_core::observability::companion::runtime_journal::Journal;
use napi::bindgen_prelude::Result;
use napi_derive::napi;

#[napi]
pub struct RuntimeJournalState(Journal);

#[napi]
impl RuntimeJournalState {
    #[napi(constructor)]
    pub fn new(options: String) -> Result<Self> {
        Journal::new(&options).map(Self).map_err(binding_error)
    }

    #[napi]
    pub fn policy(&self, operation: String, input: String) -> Result<String> {
        self.0.policy(&operation, &input).map_err(binding_error)
    }

    #[napi]
    pub fn task(&self, operation: String, input: String) -> Result<RustTask> {
        let task = self
            .0
            .task(operation, &input, sync_effects(None)?)
            .map_err(binding_error)?;
        Ok(RustTask {
            task: RefCell::new(Some(task)),
        })
    }
}
