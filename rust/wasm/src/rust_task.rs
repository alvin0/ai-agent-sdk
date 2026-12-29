#[cfg(feature = "sdk-runtime")]
mod runtime_journal;
#[cfg(feature = "sdk-runtime")]
mod sdk;
#[cfg(feature = "sdk-runtime")]
mod sse_decoder;

use crate::binding_error;
#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a"))]
use ai_agent_sdk_core::io::bridge::call_host;
#[cfg(feature = "sdk-runtime")]
use ai_agent_sdk_core::io::bridge::sse_collect;
use ai_agent_sdk_core::io::{
    HostError,
    bridge::{BridgeTask, SyncEffects},
};
use wasm_bindgen::{JsError, JsValue, prelude::wasm_bindgen};

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(kind: string, payload: string) => string | Uint8Array")]
    pub type SyncDispatch;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke(dispatch: &SyncDispatch, receiver: &JsValue, kind: &str, payload: &str) -> Result<String, JsValue>;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn invoke_bytes(dispatch: &SyncDispatch, receiver: &JsValue, kind: &str, payload: &str)
    -> Result<Vec<u8>, JsValue>;

    #[wasm_bindgen(js_namespace = Date, js_name = now)]
    fn now() -> f64;

    #[wasm_bindgen(js_namespace = performance, js_name = now)]
    fn monotonic() -> f64;
}

#[wasm_bindgen]
pub struct RustTask(BridgeTask);

#[wasm_bindgen]
impl RustTask {
    #[cfg(feature = "sdk-runtime")]
    #[wasm_bindgen(js_name = runOwned, unchecked_return_type = "Promise<unknown>")]
    pub fn run_owned(self, args: JsValue) -> Result<JsValue, JsValue> {
        crate::js_glue::run_owned_rust_task(args, self.0)
    }

    #[cfg(feature = "sdk-runtime")]
    #[wasm_bindgen(js_name = iterateOwned)]
    pub fn iterate_owned(self, args: JsValue) -> Result<JsValue, JsValue> {
        crate::js_glue::iterate_owned_rust_task(args, self.0)
    }

    pub fn poll(&mut self) -> Result<String, JsError> {
        self.0.poll_json().map_err(binding_error)
    }

    pub fn advance(&mut self, replies: &JsValue, direct_emit: bool) -> Result<String, JsValue> {
        let replies = crate::js_glue::decode_task_completions(replies)?;
        self.0
            .advance_json(replies, direct_emit)
            .map_err(|error| binding_error(error).into())
    }

    #[wasm_bindgen(js_name = advanceOne)]
    pub fn advance_one(&mut self, header: f64, value: &JsValue) -> Result<String, JsValue> {
        let (reply, direct_emit) = crate::js_glue::decode_task_completion_header(header, value)?;
        self.0
            .advance_json([reply], direct_emit)
            .map_err(|error| binding_error(error).into())
    }

    #[cfg(feature = "sdk-runtime")]
    #[wasm_bindgen(js_name = pollDirect)]
    pub fn poll_direct(&mut self) -> Result<JsValue, JsValue> {
        let json = self.0.poll_direct_json().map_err(binding_error)?;
        js_sys::JSON::parse(&json)
    }

    #[cfg(feature = "sdk-runtime")]
    #[wasm_bindgen(js_name = completeEmit)]
    pub fn complete_emit(&self, id: u32) {
        self.0.complete_json(id, ai_agent_sdk_core::io::Value::Null);
    }

    #[wasm_bindgen(js_name = requestBody, unchecked_return_type = "Uint8Array<ArrayBuffer> | null")]
    pub fn request_body(&self, id: u32) -> JsValue {
        self.0.request_body(id).map_or(JsValue::NULL, JsValue::from)
    }

    #[wasm_bindgen(js_name = completeJson)]
    pub fn complete_json(&self, id: u32, json: &str) -> Result<(), JsError> {
        self.0.complete_json_text(id, json).map_err(binding_error)
    }

    #[wasm_bindgen(js_name = completeBytes)]
    pub fn complete_bytes(&self, id: u32, bytes: Option<Vec<u8>>) {
        self.0.complete_bytes(id, bytes);
    }

    pub fn fail(&self, id: u32, json: &str) -> Result<(), JsError> {
        self.0.fail_json(id, json).map_err(binding_error)
    }

    pub fn abort(&self, json: &str) -> Result<(), JsError> {
        self.0.abort_json(json).map_err(binding_error)
    }
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = sseCollect)]
pub fn sse_collect_task(
    request_json: &str,
    limits_json: &str,
    sync: Option<SyncDispatch>,
    body: Option<Vec<u8>>,
) -> Result<RustTask, JsError> {
    sse_collect(request_json, limits_json, body, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "companion-a2a")]
#[wasm_bindgen(js_name = a2aExecute)]
pub fn a2a_execute() -> RustTask {
    RustTask(ai_agent_sdk_core::a2a::executor::task(sync_effects(None)))
}

#[cfg(any(feature = "sdk-runtime", feature = "companion-a2a"))]
#[wasm_bindgen(js_name = callHost)]
pub fn call_host_task(callback: String, payload_json: &str) -> Result<RustTask, JsError> {
    call_host(callback, payload_json, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerHttp)]
pub fn provider_http_task(input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::provider_http::task(input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentDefinitionTask)]
pub fn agent_definition_task(input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::agent_definition::task(input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen]
pub struct PreparedProviderBody(ai_agent_sdk_core::provider_http::PreparedBody);

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen]
impl PreparedProviderBody {
    pub fn create() -> Self {
        Self(ai_agent_sdk_core::provider_http::PreparedBody::default())
    }

    pub fn task(&self, input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
        ai_agent_sdk_core::provider_http::task_with_body(input, sync_effects(sync), Some(self.0.clone()))
            .map(RustTask)
            .map_err(binding_error)
    }
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = embeddingCall)]
pub fn embedding_call(input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::embedding::iterator::task(input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

fn sync_effects(sync: Option<SyncDispatch>) -> SyncEffects {
    if let Some(dispatch) = sync {
        let dispatch = std::rc::Rc::new(dispatch);
        let random = std::rc::Rc::clone(&dispatch);
        SyncEffects::from_dispatch(
            move |kind, payload| dispatch.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error),
            move |length| {
                random
                    .invoke_bytes(&JsValue::UNDEFINED, "random", &length.to_string())
                    .map_err(sync_error)
            },
        )
    } else {
        SyncEffects {
            now: Box::new(now),
            monotonic: Box::new(monotonic),
            random: Box::new(|_| Err(HostError::Other("no JS entropy source".into()))),
            log: Box::new(|_, _| {}),
        }
    }
}

fn sync_error(error: JsValue) -> String {
    error
        .as_string()
        .unwrap_or_else(|| "JS synchronous effect failed".into())
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerEndpointPolicyVersion)]
pub fn provider_endpoint_policy_version() -> u32 {
    1
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = observationCompanionVersion)]
pub fn observation_companion_version() -> u32 {
    1
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = teamRemoteTask)]
pub fn team_remote_task(max_bytes: f64) -> RustTask {
    RustTask(ai_agent_sdk_core::team::remote_task(max_bytes, sync_effects(None)))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = observationTask)]
pub fn observation_task(operation: &str, input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::observability::task(operation, input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = observationPolicy)]
pub fn observation_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::observation::binding(operation, input, |kind, payload| {
        effect.invoke(&JsValue::UNDEFINED, kind, &payload).map_err(sync_error)
    })
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = providerHttpPolicy)]
pub fn provider_http_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::provider_http::policy::binding(operation, input, |kind, payload| {
        effect.invoke(&JsValue::UNDEFINED, kind, &payload).map_err(sync_error)
    })
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = modelStreamTask)]
pub fn model_stream_task(input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::runtime::task(input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = failoverCooldown)]
pub fn failover_cooldown(code: &str, requested: f64) -> f64 {
    ai_agent_sdk_core::runtime::cooldown(code, requested)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = memoryConfigPolicy)]
pub fn memory_config_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::io::bridge::run_policy(
        operation,
        input,
        |kind, payload| effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error),
        ai_agent_sdk_core::memory::dispatch_config,
    )
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = modelRuntimePolicy)]
pub fn model_runtime_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::io::bridge::run_policy(
        operation,
        input,
        |kind, payload| effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error),
        ai_agent_sdk_core::runtime::dispatch_policy,
    )
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = agentTask)]
pub fn agent_task(operation: &str, input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::agent_policy::task(operation, input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = skillPolicy)]
pub fn skill_policy(operation: &str, input: &str, effect: SyncDispatch) -> Result<String, JsError> {
    ai_agent_sdk_core::io::bridge::run_policy(
        operation,
        input,
        |kind, payload| effect.invoke(&JsValue::UNDEFINED, kind, payload).map_err(sync_error),
        ai_agent_sdk_core::skill::dispatch,
    )
    .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = decisionTask)]
pub fn decision_task(input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::decision::task(input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = decisionPolicy)]
pub fn decision_policy(operation: &str, input: &str) -> Result<String, JsError> {
    ai_agent_sdk_core::decision::binding(operation, input).map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = codeModeCall)]
pub fn code_mode_call(operation: &str, args: &str) -> Result<String, JsError> {
    ai_agent_sdk_core::code_mode::call_json(operation, args).map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = codeModeRun)]
pub fn code_mode_run(input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::code_mode::task(input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(any(feature = "sdk-runtime", feature = "companion-mcp"))]
#[wasm_bindgen(js_name = mcpTask)]
pub fn mcp_task(operation: &str, input: &str, sync: Option<SyncDispatch>) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::mcp::task(operation, input, sync_effects(sync))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(any(feature = "sdk-runtime", feature = "companion-mcp"))]
#[wasm_bindgen(js_name = mcpDispatch)]
pub fn mcp_dispatch(operation: &str, input: &str) -> Result<String, JsError> {
    ai_agent_sdk_core::mcp::dispatch_json(operation, input).map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = usageEstimation)]
pub fn usage_estimation(timeout_ms: u32) -> RustTask {
    RustTask(ai_agent_sdk_core::accounting::estimate::task(
        timeout_ms,
        sync_effects(None),
    ))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = toolPolicy)]
pub fn tool_policy(operation: &str, input: &str) -> Result<String, JsError> {
    ai_agent_sdk_core::tool::binding(operation, input).map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = toolCallback)]
pub fn tool_callback(callback: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::tool::task(callback, sync_effects(None))
        .map(RustTask)
        .ok_or_else(|| binding_error("unknown tool callback"))
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = toolParallel)]
pub fn tool_parallel(input: &str) -> Result<RustTask, JsError> {
    ai_agent_sdk_core::tool::parallel::task(input, sync_effects(None))
        .map(RustTask)
        .map_err(binding_error)
}

#[cfg(feature = "sdk-runtime")]
#[wasm_bindgen(js_name = toolTimer)]
pub fn tool_timer(milliseconds: u32) -> RustTask {
    RustTask(ai_agent_sdk_core::tool::timer::task(milliseconds, sync_effects(None)))
}
