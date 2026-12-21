use super::{Dispatch, RustTask, sync_effects};
use crate::binding_error;
use napi::Result;
use napi::bindgen_prelude::{FnArgs, Function};
use napi_derive::napi;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
#[napi]
pub struct TeamBoardState {
    inner: Rc<RefCell<ai_agent_sdk_core::team::Board>>,
    notices: RefCell<ai_agent_sdk_core::team::Notices>,
}

#[napi]
impl TeamBoardState {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self::default()
    }

    #[napi]
    pub fn apply(&self, operation: String, input: String) -> Result<String> {
        ai_agent_sdk_core::team::board_driver::apply(&self.inner, &operation, &input).map_err(binding_error)
    }

    #[napi]
    pub fn notices(
        &self,
        operation: String,
        input: String,
        effect: Function<'_, FnArgs<(String, String)>, String>,
    ) -> Result<String> {
        ai_agent_sdk_core::team::Notices::apply(&self.notices, &operation, &input, |kind, payload| {
            effect
                .call(FnArgs::from((kind.into(), payload.into())))
                .map_err(|error| error.to_string())
        })
        .map_err(binding_error)
    }

    #[napi]
    pub fn change(&self, input: String) -> Result<RustTask> {
        let task = ai_agent_sdk_core::team::board_driver::task(self.inner.clone(), &input, sync_effects(None)?)
            .map_err(binding_error)?;
        Ok(RustTask {
            task: RefCell::new(Some(task)),
        })
    }
}

#[napi(js_name = "agentTurnTask")]
pub fn agent_turn_task() -> Result<RustTask> {
    Ok(RustTask {
        task: RefCell::new(Some(ai_agent_sdk_core::agent_loop::task(sync_effects(None)?))),
    })
}

#[napi(js_name = "agentRoundTask")]
pub fn agent_round_task(input: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::agent_loop::stream::task(&input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask {
        task: RefCell::new(Some(task)),
    })
}

#[napi(js_name = "teamWakeTask")]
pub fn team_wake_task() -> Result<RustTask> {
    Ok(RustTask {
        task: RefCell::new(Some(ai_agent_sdk_core::team::wake::task(sync_effects(None)?))),
    })
}

#[napi(js_name = "teamDeadlineTask")]
pub fn team_deadline_task(input: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::team::deadline::task(&input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask {
        task: RefCell::new(Some(task)),
    })
}

#[napi(js_name = "teamManagedJoinTask")]
pub fn team_managed_join_task() -> Result<RustTask> {
    Ok(RustTask {
        task: RefCell::new(Some(ai_agent_sdk_core::team::join::task(sync_effects(None)?))),
    })
}

#[napi(js_name = "teamWorkerTask")]
pub fn team_worker_task(operation: String) -> Result<RustTask> {
    Ok(RustTask {
        task: RefCell::new(Some(ai_agent_sdk_core::team::worker::task(
            operation,
            sync_effects(None)?,
        ))),
    })
}

#[napi(js_name = "compositionPolicy")]
pub fn composition_policy(
    operation: String,
    input: String,
    effect: Function<'_, FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::composition::binding(&operation, &input, |kind, payload| {
        effect
            .call(FnArgs::from((kind.into(), payload.into())))
            .map_err(|error| error.to_string())
    })
    .map_err(binding_error)
}

#[napi(js_name = "compositionTask")]
pub fn composition_task(operation: String, input: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::composition::task(&operation, &input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask {
        task: RefCell::new(Some(task)),
    })
}

#[napi(js_name = "nodePolicy")]
pub fn node_policy(
    operation: String,
    input: String,
    effect: Function<'_, FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::io::bridge::run_policy(
        &operation,
        &input,
        |kind, payload| {
            effect
                .call(FnArgs::from((kind.into(), payload.into())))
                .map_err(|error| error.to_string())
        },
        ai_agent_sdk_core::node::policy,
    )
    .map_err(binding_error)
}

#[napi(js_name = "nodeTask")]
pub fn node_task(operation: String, input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::node::task(operation, &input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask {
        task: RefCell::new(Some(task)),
    })
}
