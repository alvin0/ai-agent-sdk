//! `mcpJsBridge('surface', [action, inputs], hooks)`: the MCP client's leaf helpers — support
//! errors, value checks, option snapshots, integration operations, effect tasks, close plans and
//! tool results.

use super::{Js, JsResult, freeze, policy, text};
use crate::js_glue::host_helpers::integration as local;
use crate::js_glue::{Type, callback::bind_callback, promise::promise};

const TASK_HOST: &str = "@alvin0/ai-agent-sdk/companion-task-host";
const INTEGRATION_HOST: &str = "@alvin0/ai-agent-sdk/companion-integration-host";

pub(super) fn dispatch<J: Js>(js: J, input: &J::Value, hooks: J::Value) -> JsResult<J> {
    let action = js.text(&js.get_static(input, "0")?).unwrap_or_default();
    let inputs = js.get_static(input, "1")?;
    let at = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "supportError" => support_error(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "isJsonObject" => Ok(js.boolean(is_json_object(js, &hooks, &at("0")?)?)),
        "serializedBytes" => serialized_bytes(js, at("0")?),
        "errorOf" => error_of(js, at("0")?),
        "toolFilter" => tool_filter(js, &at("0")?),
        "lifecycleOptions" => {
            let output = js.object()?;
            js.spread(&output, at("0")?)?;
            let filter = at("1")?;
            if !js.is_undefined(&filter) {
                js.set_static(&output, "toolFilter", &filter)?;
            }
            freeze(js, output)
        }
        "reconnectOptions" => reconnect_options(js, &at("0")?),
        "toolName" => {
            let facts = js.record_static(&[
                ("serverName", at("0")?),
                ("remoteName", at("1")?),
                ("prefixed", at("2")?),
            ])?;
            policy(js, "toolName", facts)
        }
        "serverName" => policy(js, "serverName", js.record_static(&[("name", text(js, &[at("0")?])?)])?),
        "positiveInteger" | "timeout" => {
            let facts = js.record_static(&[("value", number_fact(js, &at("0")?)), ("field", at("1")?)])?;
            policy(js, &action, facts)
        }
        "begin" => begin(js, &hooks, [at("0")?, at("1")?, at("2")?]),
        "errorCode" => error_code(js, &hooks, at("0")?),
        "child" => child(js, integration(js, &hooks)?, [at("0")?, at("1")?]),
        "runTask" => {
            let settle = js.truthy(&at("4")?);
            run_task(js, hooks, [at("0")?, at("1")?, at("2")?, at("3")?], settle)
        }
        "close" => close_plan(js, hooks, at("0")?),
        "policy" => {
            let options = at("0")?;
            let runtime = js.call_static(&hooks, "requireMcpRuntime", &[])?;
            let enabled = js.boolean(js.truthy(&js.get_static(&options, "enabled")?));
            let limits = ["initialDelayMs", "maxDelayMs", "maxAttempts"].map(|key| js.get(&options, key));
            let [initial, max, attempts] = limits;
            js.construct(
                &js.get_static(&runtime, "McpPolicy")?,
                &[enabled, initial?, max?, attempts?],
            )
        }
        "failureStage" => Ok(js.string(failure_stage(&js.text(&at("0")?).unwrap_or_default()))),
        "protocolState" => protocol_state(js, &at("0")?, at("1")?, at("2")?),
        "readResult" => read_result(js, &hooks, &at("0")?),
        "renderResult" => policy(js, "renderResult", js.record_static(&[("value", at("0")?)])?),
        _ => super::surface_tools::dispatch(js, &action, &inputs, hooks),
    }
}

/// The Core companion host registered on `ModelAdapter` under `key`.
fn companion<J: Js>(js: J, hooks: &J::Value, key: &str) -> JsResult<J> {
    let symbol = js.call(&js.global_value("Symbol")?, "for", &[js.string(key)])?;
    js.call(
        &js.global_value("Reflect")?,
        "get",
        &[js.get_static(hooks, "ModelAdapter")?, symbol],
    )
}

fn integration<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    companion(js, hooks, INTEGRATION_HOST)
}

fn child<J: Js>(js: J, host: J::Value, [logger, scope]: [J::Value; 2]) -> JsResult<J> {
    if js.is_undefined(&host) {
        return local::child(js, &host, logger, scope);
    }
    js.call(&host, "child", &[logger, scope])
}

/// `beginIntegrationOperation(logger, family, operation)`.
pub(super) fn begin<J: Js>(js: J, hooks: &J::Value, [logger, family, operation]: [J::Value; 3]) -> JsResult<J> {
    let host = integration(js, hooks)?;
    let args = [js.string("mcp-client"), logger, family, operation];
    if js.is_undefined(&host) {
        return local::begin(js, false, args);
    }
    js.call_static(&host, "begin", &args)
}

pub(super) fn error_code<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    let host = integration(js, hooks)?;
    if js.is_undefined(&host) {
        return local::error_code(js, &host, js.string("mcp-client"), error);
    }
    js.call(&host, "errorCode", &[js.string("mcp-client"), error])
}

mod attempt;
pub(super) use attempt::{begin_attempt, settle};

pub(super) fn support_error<J: Js>(js: J, hooks: &J::Value, [code, stage, message]: [J::Value; 3]) -> JsResult<J> {
    let error = js.record_static(&[
        ("code", code),
        ("stage", stage),
        ("message", message),
        ("usageCoverage", js.get_static(hooks, "NO_USAGE")?),
        ("possiblyBilledAttemptsWithoutUsage", js.number(0.0)),
    ])?;
    freeze(js, error)
}

pub(super) fn is_json_object<J: Js>(js: J, hooks: &J::Value, value: &J::Value) -> JsResult<J, bool> {
    let json = js.invoke(
        &js.get_static(hooks, "isJsonValue")?,
        &js.undefined(),
        std::slice::from_ref(value),
    )?;
    Ok(js.truthy(&json) && js.type_of(value) == Type::Object && !js.nullish(value) && !is_array(js, value)?)
}

pub(super) fn is_array<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    Ok(js.truthy(&js.call(&js.global_value("Array")?, "isArray", std::slice::from_ref(value))?))
}

pub(super) fn serialized_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let serialized = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    if js.is_undefined(&serialized) {
        return Err(js.error("TypeError", "MCP value is not JSON serializable"));
    }
    js.utf8_bytes(&serialized)
        .map(|n| js.number(n))
        .ok_or_else(|| js.error("TypeError", "MCP value is not JSON serializable"))
}

pub(super) fn error_of<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_instance(&value, &js.global_value("Error")?)? {
        return Ok(value);
    }
    let message = js.invoke(&js.global_value("String")?, &js.undefined(), &[value])?;
    js.new_instance("Error", &[message])
}

fn tool_filter<J: Js>(js: J, filter: &J::Value) -> JsResult<J> {
    if js.is_undefined(filter) {
        return Ok(js.undefined());
    }
    let output = js.object()?;
    for key in ["allow", "deny"] {
        let list = js.get(filter, key)?;
        if !js.is_undefined(&list) {
            let copy = js.call(&js.global_value("Array")?, "from", &[js.get(filter, key)?])?;
            js.set(&output, key, &freeze(js, copy)?)?;
        }
    }
    freeze(js, output)
}

fn number_fact<J: Js>(js: J, value: &J::Value) -> J::Value {
    let finite = js.type_of(value) == Type::Number && js.numeric(value).is_some_and(f64::is_finite);
    if finite { value.clone() } else { js.boolean(false) }
}

fn reconnect_options<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let options = if js.equal(input, &js.boolean(false)) {
        js.boolean(false)
    } else {
        let field = |key: &str| js.opt_get(input, key);
        let optional = |key: &str| -> JsResult<J> {
            let value = field(key)?;
            Ok(if js.nullish(&value) {
                js.undefined()
            } else {
                number_fact(js, &value)
            })
        };
        js.record_static(&[
            ("enabled", field("enabled")?),
            ("initialDelayMs", optional("initialDelayMs")?),
            ("maxDelayMs", optional("maxDelayMs")?),
            ("maxAttempts", optional("maxAttempts")?),
        ])?
    };
    freeze(
        js,
        policy(js, "reconnectOptions", js.record_static(&[("options", options)])?)?,
    )
}

/// Runs a Rust MCP task through the Core effect host with the caller's callbacks.
pub(super) fn run_task<J: Js>(js: J, hooks: J::Value, values: [J::Value; 4], settle_after_abort: bool) -> JsResult<J> {
    promise(js, move |scope| async move {
        let [operation, input, callbacks, signal] = values;
        let run = companion(js, &hooks, TASK_HOST)?;
        let runtime = js.call_static(&hooks, "requireMcpRuntime", &[])?;
        let task = js.call_static(&runtime, "mcpTask", &[operation, js.stringify(input)?])?;
        let options = js.object()?;
        if !js.is_undefined(&signal) {
            let any = js.call(&js.global_value("AbortSignal")?, "any", &[js.array(&[signal])?])?;
            js.set_static(&options, "signal", &any)?;
        }
        js.set_static(&options, "settleAfterAbort", &js.boolean(settle_after_abort))?;
        js.set_static(
            &options,
            "rehydrateUnhandledError",
            &js.function(move |[error, _, _]| rehydrate(js, error))?,
        )?;
        let result = if js.is_undefined(&run) {
            // Original TS peers do not publish the companion task host.
            // MCP tasks use only registered callbacks and cancellable sleeps.
            let call = js.function(move |[name, payload, signal]| {
                let callback = js.call(&callbacks, "get", &[name])?;
                js.invoke(&callback, &js.undefined(), &[payload, signal])
            })?;
            let sleep =
                js.function(move |[ms, signal, _]| crate::js_glue::host_effects::timers::sleep_once(js, ms, signal))?;
            let host = js.record_static(&[("call", call), ("sleep", sleep)])?;
            js.set_static(&options, "opaqueErrors", &js.boolean(true))?;
            crate::js_glue::run_task(js, js.array(&[task, host, options])?)
        } else {
            js.invoke(&run, &js.undefined(), &[task, callbacks, options])
        };
        scope.wait_result(result).await
    })
}

fn rehydrate<J: Js>(js: J, error: J::Value) -> JsResult<J> {
    if js.type_of(&error) != Type::Object || js.nullish(&error) || !js.has(&error, "mcpFault")? {
        return Ok(error);
    }
    let fault = js.get_static(&error, "mcpFault")?;
    let class = match js.text(&js.get_static(&fault, "name")?).as_deref() {
        Some("TypeError") => "TypeError",
        Some("RangeError") => "RangeError",
        _ => "Error",
    };
    js.new_instance(class, &[js.get_static(&fault, "message")?])
}

/// Runs every cleanup task under one deadline and keeps only support-safe outcomes.
fn close_plan<J: Js>(js: J, hooks: J::Value, plan: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let facts = [
            js.get_static(&plan, "logger")?,
            js.get_static(&plan, "family")?,
            js.string("close"),
        ];
        let handles = begin_attempt(js, &hooks, facts)?;
        let tasks = js.get_static(&plan, "tasks")?;
        let pending: Vec<J::Value> = js.elements(&tasks)?.iter().map(|_| js.string("pending")).collect();
        let state = js.record_static(&[("tasks", tasks), ("states", js.array(&pending)?)])?;
        let start = bind_callback(js, &state, move |[state, _, _]| start_cleanup(js, &state))?;
        let wait = bind_callback(js, &state, move |[state, _, _]| js.get_static(&state, "cleanup"))?;
        let states = bind_callback(js, &state, move |[state, _, _]| js.get_static(&state, "states"))?;
        let entries = [
            ("startCleanup", start),
            ("waitCleanup", wait),
            ("cleanupStates", states),
        ];
        let callbacks = callback_map(js, entries)?;
        let input = js.record_static(&[("timeoutMs", js.get_static(&plan, "timeoutMs")?)])?;
        let values = [js.string("close"), input, callbacks, js.get_static(&plan, "signal")?];
        let reply = scope.wait_result(run_task(js, hooks.clone(), values, true)).await?;
        let fault = js.get_static(&reply, "error")?;
        let report = js.object()?;
        js.spread(&report, reply)?;
        js.call(
            &js.global_value("Reflect")?,
            "deleteProperty",
            &[report.clone(), js.string("error")],
        )?;
        if js.is_undefined(&fault) {
            settle(js, &handles, "success", &[])?;
        } else {
            let parts = [
                js.get_static(&fault, "code")?,
                js.string("mcp-close"),
                js.get_static(&fault, "message")?,
            ];
            let error = js.invoke(&js.get_static(&hooks, "mcpSupportError")?, &js.undefined(), &parts)?;
            settle(js, &handles, "fail", &[js.get_static(&error, "code")?])?;
            js.set_static(&report, "error", &error)?;
        }
        freeze(js, report)
    })
}

pub(super) fn callback_map<J: Js, const N: usize>(js: J, entries: [(&str, J::Value); N]) -> JsResult<J> {
    let mut pairs = Vec::with_capacity(N);
    for (name, callback) in entries {
        pairs.push(js.array(&[js.string(name), callback])?);
    }
    js.new_instance("Map", &[js.array(&pairs)?])
}

fn start_cleanup<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let states = js.get_static(state, "states")?;
    let mut runs = Vec::new();
    for (index, task) in js.elements(&js.get_static(state, "tasks")?)?.into_iter().enumerate() {
        let started = js.call(&js.call(&js.global_value("Promise")?, "resolve", &[])?, "then", &[task])?;
        let mark = |outcome: &'static str| {
            let key = index.to_string();
            bind_callback(js, &states, move |[states, _, _]| {
                js.set(&states, &key, &js.string(outcome))?;
                Ok(js.undefined())
            })
        };
        runs.push(js.call_static(&started, "then", &[mark("succeeded")?, mark("failed")?])?);
    }
    let cleanup = js.call(&js.global_value("Promise")?, "all", &[js.array(&runs)?])?;
    js.set_static(state, "cleanup", &cleanup)?;
    Ok(js.undefined())
}

fn failure_stage(status: &str) -> &'static str {
    match status {
        "authentication-failed"
        | "authentication-required"
        | "oauth-authorization-required"
        | "scope-authorization-required" => "authentication",
        "connecting" => "handshake",
        _ => "unknown",
    }
}

fn protocol_state<J: Js>(js: J, client: &J::Value, transport: J::Value, fallback: J::Value) -> JsResult<J> {
    let version = js.call_static(client, "getNegotiatedProtocolVersion", &[])?;
    let era = js.call_static(client, "getProtocolEra", &[])?;
    let state = js.record_static(&[("era", if js.nullish(&era) { js.string("legacy") } else { era })])?;
    if !js.is_undefined(&version) {
        js.set_static(&state, "version", &version)?;
    }
    js.set_static(&state, "transport", &transport)?;
    js.set_static(&state, "fallback", &fallback)?;
    freeze(js, state)
}

pub(super) fn read_result<J: Js>(js: J, hooks: &J::Value, result: &J::Value) -> JsResult<J> {
    let check = js.get_static(hooks, "isJsonValue")?;
    let lossless = |value: &J::Value| -> JsResult<J, bool> {
        Ok(js.truthy(&js.invoke(&check, &js.undefined(), std::slice::from_ref(value))?))
    };
    let content = js.get_static(result, "content")?;
    // Lossless arrays contain only own data entries. Otherwise let map
    // perform each observable read immediately before checking its block.
    let detached = if is_array(js, &content)?
        && js.equal(
            &js.call_static(
                &js.global_value("Object")?,
                "getPrototypeOf",
                std::slice::from_ref(&content),
            )?,
            &js.get_static(&js.global_value("Array")?, "prototype")?,
        )
        && lossless(&content)?
    {
        js.call_static(&content, "slice", &[])?
    } else {
        let validate = js.function(move |[check, block, index]| {
            if !js.truthy(&js.invoke(&check, &js.undefined(), std::slice::from_ref(&block))?) {
                let index = js.numeric(&index).unwrap_or_default();
                return Err(js.error(
                    "TypeError",
                    &format!("MCP result content[{index}] is not lossless JSON"),
                ));
            }
            Ok(block)
        })?;
        let validate = js.call_static(&validate, "bind", &[js.undefined(), check.clone()])?;
        js.call_static(&content, "map", &[validate])?
    };
    let output = js.record_static(&[("content", detached)])?;
    let structured = js.get_static(result, "structuredContent")?;
    if !js.is_undefined(&structured) {
        if !lossless(&structured)? {
            return Err(js.error("TypeError", "MCP structuredContent is not lossless JSON"));
        }
        js.set_static(&output, "structuredContent", &structured)?;
    }
    Ok(output)
}
