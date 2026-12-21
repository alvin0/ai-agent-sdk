use super::{RustTask, SyncDispatch, sync_effects, sync_error};
use crate::binding_error;
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::prelude::*;

#[derive(Default)]
#[wasm_bindgen]
pub struct TeamBoardState {
    inner: Rc<RefCell<ai_agent_sdk_core::team::Board>>,
    notices: RefCell<ai_agent_sdk_core::team::Notices>,
}

#[wasm_bindgen]
impl TeamBoardState {
    #[wasm_bindgen(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply(&self, operation: &str, input: &str) -> Result<String, JsError> {
        ai_agent_sdk_core::team::board_driver::apply(&self.inner, operation, input).map_err(binding_error)
    }

    pub fn notices(&self, operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
        ai_agent_sdk_core::team::Notices::apply(&self.notices, operation, input, |kind, payload| {
            effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error)
        })
        .map_err(binding_error)
    }

    pub fn change(&self, input: &str) -> Result<RustTask, JsError> {
        ai_agent_sdk_core::team::board_driver::task(self.inner.clone(), input, sync_effects(None))
            .map(RustTask)
            .map_err(binding_error)
    }
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentTurnTask)]
pub fn agent_turn_task() -> RustTask {
    RustTask(ai_agent_sdk_core::agent_loop::task(sync_effects(None)))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = "agentRoundTask")]
pub fn agent_round_task(input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::agent_loop::stream::task(input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = "teamWakeTask")]
pub fn team_wake_task() -> RustTask {
    RustTask(ai_agent_sdk_core::team::wake::task(sync_effects(None)))
}

#[wasm_bindgen(js_name = "teamDeadlineTask")]
pub fn team_deadline_task(input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::team::deadline::task(input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = "teamManagedJoinTask")]
pub fn team_managed_join_task() -> RustTask {
    RustTask(ai_agent_sdk_core::team::join::task(sync_effects(None)))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = "teamWorkerTask")]
pub fn team_worker_task(operation: String) -> RustTask {
    RustTask(ai_agent_sdk_core::team::worker::task(operation, sync_effects(None)))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = compositionPolicy)]
pub fn composition_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::composition::binding(operation, input, |kind, payload| {
        effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error)
    })
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = compositionTask)]
pub fn composition_task(operation: &str, input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::composition::task(operation, input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = nodePolicy)]
pub fn node_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::io::bridge::run_policy(
        operation,
        input,
        |kind, payload| effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error),
        ai_agent_sdk_core::node::policy,
    )
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = nodeTask)]
pub fn node_task(operation: &str, input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::node::task(operation.to_owned(), input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}
