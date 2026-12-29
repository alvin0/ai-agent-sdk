mod iterator;
mod runtime_journal;
mod sdk;
mod sse_decoder;
mod tool;

pub use sdk::{
    TeamBoardState, agent_round_task, agent_turn_task, composition_policy, composition_task, node_policy, node_task,
    team_deadline_task, team_managed_join_task, team_wake_task, team_worker_task,
};
pub use sse_decoder::provider_sse_chunk;
pub use tool::tool_timer;

use crate::{binding_error, typed_array::prepare_typed_array};
use ai_agent_sdk_core::io::{
    HostError,
    bridge::{BridgeTask, SyncEffects, call_host, sse_collect},
};
use ai_agent_sdk_core::provider_http::PreparedBody;
use napi::{
    Env, JsValue,
    bindgen_prelude::{Either, FnArgs, Function, Null, Result, Uint8Array, Uint8ArraySlice, Unknown},
};
use napi_derive::napi;
use std::{
    cell::RefCell,
    time::{Instant, SystemTime, UNIX_EPOCH},
};

// The referenced dispatcher can run in later polls. Its result is read and copied within that poll.
type Dispatch<'env> = Function<'env, FnArgs<(String, String)>, Either<String, Uint8ArraySlice<'static>>>;

#[napi]
pub struct RustTask {
    task: RefCell<Option<BridgeTask>>,
}

#[napi]
impl RustTask {
    #[napi(js_name = "runOwned")]
    pub fn run_owned(&self, env: Env, args: Unknown<'_>) -> Result<Unknown<'static>> {
        crate::js_glue::run_owned_task(env, args, self.take_bridge()?)
    }

    #[napi]
    pub fn poll(&self) -> Result<String> {
        self.with_task(|task| task.poll_json().map_err(binding_error))
    }

    #[napi]
    pub fn advance(&self, env: Env, replies: Unknown<'_>, direct_emit: bool) -> Result<Unknown<'static>> {
        crate::js_glue::advance_task(env, replies, |replies| {
            self.with_task(|task| task.advance_json(replies, direct_emit).map_err(binding_error))
        })
    }

    #[napi(js_name = "advanceOne")]
    pub fn advance_one(&self, env: Env, header: f64, value: Unknown<'_>) -> Result<Unknown<'static>> {
        crate::js_glue::advance_task_one(env, header, value, |reply, direct_emit| {
            self.with_task(|task| task.advance_json([reply], direct_emit).map_err(binding_error))
        })
    }

    #[napi]
    pub fn request_body(&self, id: u32) -> Result<Either<Uint8Array, Null>> {
        self.with_task(|task| {
            Ok(match task.request_body(id) {
                Some(bytes) => Either::A(Uint8Array::from(bytes)),
                None => Either::B(Null),
            })
        })
    }

    #[napi]
    pub fn complete_json(&self, id: u32, json: String) -> Result<()> {
        self.with_task(|task| task.complete_json_text(id, &json).map_err(binding_error))
    }

    #[napi]
    pub fn complete_bytes(&self, env: Env, id: u32, bytes: Option<Uint8ArraySlice<'_>>) -> Result<()> {
        let bytes = bytes
            .as_ref()
            .map(|bytes| prepare_typed_array(&env, bytes))
            .transpose()?;
        self.with_task(|task| {
            task.complete_bytes(id, bytes);
            Ok(())
        })
    }

    #[napi]
    pub fn fail(&self, id: u32, json: String) -> Result<()> {
        self.with_task(|task| task.fail_json(id, &json).map_err(binding_error))
    }

    #[napi]
    pub fn abort(&self, json: String) -> Result<()> {
        self.with_task(|task| task.abort_json(&json).map_err(binding_error))
    }

    #[napi]
    pub fn free(&self) -> Result<()> {
        self.task.try_borrow_mut().map_err(binding_error)?.take();
        Ok(())
    }
}

impl RustTask {
    pub(super) fn new(task: BridgeTask) -> Self {
        Self {
            task: RefCell::new(Some(task)),
        }
    }

    fn take_bridge(&self) -> Result<BridgeTask> {
        self.task
            .try_borrow_mut()
            .map_err(binding_error)?
            .take()
            .ok_or_else(|| binding_error("RustTask was freed"))
    }

    fn with_task<T>(&self, f: impl FnOnce(&mut BridgeTask) -> Result<T>) -> Result<T> {
        let mut task = self.task.try_borrow_mut().map_err(binding_error)?;
        f(task.as_mut().ok_or_else(|| binding_error("RustTask was freed"))?)
    }
}

#[napi(js_name = "sseCollect")]
pub fn sse_collect_task(
    request_json: String,
    limits_json: String,
    sync: Option<Dispatch<'_>>,
    body: Option<Uint8ArraySlice<'_>>,
) -> Result<RustTask> {
    let body = body
        .as_ref()
        .map(|bytes| prepare_typed_array(&Env::from_raw(bytes.value().env), bytes))
        .transpose()?;
    let task = sse_collect(&request_json, &limits_json, body, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "callHost")]
pub fn call_host_task(callback: String, payload_json: String) -> Result<RustTask> {
    let task = call_host(callback, &payload_json, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "providerHttp")]
pub fn provider_http_task(input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::provider_http::task(&input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "agentDefinitionTask")]
pub fn agent_definition_task(input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::agent_definition::task(&input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi]
pub struct PreparedProviderBody(PreparedBody);

#[napi]
impl PreparedProviderBody {
    #[napi(factory)]
    pub fn create() -> Self {
        Self(PreparedBody::default())
    }

    #[napi]
    pub fn task(&self, input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
        let task = ai_agent_sdk_core::provider_http::task_with_body(&input, sync_effects(sync)?, Some(self.0.clone()))
            .map_err(binding_error)?;
        Ok(RustTask {
            task: RefCell::new(Some(task)),
        })
    }
}

#[napi(js_name = "embeddingCall")]
pub fn embedding_call(input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::embedding::iterator::task(&input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

pub(super) fn sync_effects(sync: Option<Dispatch<'_>>) -> Result<SyncEffects> {
    if let Some(dispatch) = sync {
        let env = Env::from_raw(dispatch.value().env);
        let reference = dispatch.create_ref()?;
        let dispatch = std::rc::Rc::new(move |kind: &str, payload: &str| {
            reference
                .borrow_back(&env)
                .and_then(|dispatch| dispatch.call(FnArgs::from((kind.into(), payload.into()))))
                .map_err(|error| error.to_string())
        });
        let random = std::rc::Rc::clone(&dispatch);
        Ok(SyncEffects::from_dispatch(
            move |kind, payload| match dispatch(kind, payload)? {
                Either::A(text) => Ok(text),
                Either::B(_) => Err("expected a string from the synchronous JS effect".into()),
            },
            move |length| match random("random", &length.to_string())? {
                Either::A(_) => Err("expected bytes from the synchronous JS effect".into()),
                Either::B(bytes) => prepare_typed_array(&env, &bytes).map_err(|error| error.to_string()),
            },
        ))
    } else {
        let start = Instant::now();
        Ok(SyncEffects {
            now: Box::new(|| {
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0.0, |time| time.as_secs_f64() * 1000.0)
            }),
            monotonic: Box::new(move || start.elapsed().as_secs_f64() * 1000.0),
            random: Box::new(|_| Err(HostError::Other("no JS entropy source".into()))),
            log: Box::new(|_, _| {}),
        })
    }
}

#[napi(js_name = "providerEndpointPolicyVersion")]
pub fn provider_endpoint_policy_version() -> u32 {
    1
}

#[napi(js_name = "observationCompanionVersion")]
pub fn observation_companion_version() -> u32 {
    1
}

#[napi(js_name = "teamRemoteTask")]
pub fn team_remote_task(max_bytes: f64) -> Result<RustTask> {
    let task = ai_agent_sdk_core::team::remote_task(max_bytes, sync_effects(None)?);
    Ok(RustTask::new(task))
}

#[napi(js_name = "observationTask")]
pub fn observation_task(operation: String, input: String) -> Result<RustTask> {
    let task =
        ai_agent_sdk_core::observability::task(&operation, &input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "observationPolicy")]
pub fn observation_policy(
    operation: String,
    input: String,
    effect: Function<'_, FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::observation::binding(&operation, &input, |kind, payload| {
        effect
            .call(FnArgs::from((kind.into(), payload)))
            .map_err(|error| error.to_string())
    })
    .map_err(binding_error)
}

#[napi(js_name = "providerHttpPolicy")]
pub fn provider_http_policy(
    operation: String,
    input: String,
    effect: Function<'_, FnArgs<(String, String)>, String>,
) -> Result<String> {
    ai_agent_sdk_core::provider_http::policy::binding(&operation, &input, |kind, payload| {
        effect
            .call(FnArgs::from((kind.into(), payload)))
            .map_err(|error| error.to_string())
    })
    .map_err(binding_error)
}

#[napi(js_name = "modelStreamTask")]
pub fn model_stream_task(input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::runtime::task(&input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "failoverCooldown")]
pub fn failover_cooldown(code: String, requested: f64) -> f64 {
    ai_agent_sdk_core::runtime::cooldown(&code, requested)
}

#[napi(js_name = "memoryConfigPolicy")]
pub fn memory_config_policy(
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
        ai_agent_sdk_core::memory::dispatch_config,
    )
    .map_err(binding_error)
}

#[napi(js_name = "modelRuntimePolicy")]
pub fn model_runtime_policy(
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
        ai_agent_sdk_core::runtime::dispatch_policy,
    )
    .map_err(binding_error)
}

#[napi(js_name = "agentTask")]
pub fn agent_task(operation: String, input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::agent_policy::task(&operation, &input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "skillPolicy")]
pub fn skill_policy(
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
        ai_agent_sdk_core::skill::dispatch,
    )
    .map_err(binding_error)
}

#[napi(js_name = "decisionTask")]
pub fn decision_task(input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::decision::task(&input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "codeModeCall")]
pub fn code_mode_call(operation: String, args: String) -> Result<String> {
    ai_agent_sdk_core::code_mode::call_json(&operation, &args).map_err(binding_error)
}

#[napi(js_name = "codeModeRun")]
pub fn code_mode_run(input: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::code_mode::task(&input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[cfg(feature = "companion-mcp")]
#[napi(js_name = "mcpTask")]
pub fn mcp_task(operation: String, input: String, sync: Option<Dispatch<'_>>) -> Result<RustTask> {
    let task = ai_agent_sdk_core::mcp::task(&operation, &input, sync_effects(sync)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "decisionPolicy")]
pub fn decision_policy(operation: String, input: String) -> Result<String> {
    ai_agent_sdk_core::decision::binding(&operation, &input).map_err(binding_error)
}

#[napi]
pub fn usage_estimation(timeout_ms: u32) -> Result<RustTask> {
    let task = ai_agent_sdk_core::accounting::estimate::task(timeout_ms, sync_effects(None)?);
    Ok(RustTask::new(task))
}

#[napi(js_name = "toolPolicy")]
pub fn tool_policy(operation: String, input: String) -> Result<String> {
    ai_agent_sdk_core::tool::binding(&operation, &input).map_err(binding_error)
}

#[napi(js_name = "toolCallback")]
pub fn tool_callback(callback: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::tool::task(&callback, sync_effects(None)?)
        .ok_or_else(|| binding_error("unknown tool callback"))?;
    Ok(RustTask::new(task))
}

#[napi(js_name = "toolParallel")]
pub fn tool_parallel(input: String) -> Result<RustTask> {
    let task = ai_agent_sdk_core::tool::parallel::task(&input, sync_effects(None)?).map_err(binding_error)?;
    Ok(RustTask::new(task))
}
