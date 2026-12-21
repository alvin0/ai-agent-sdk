//! `a2aLinkJs('surface', [action, inputs], hooks)`: the a2a package's leaf helpers — limits,
//! cleanup evidence, endpoint checks, effect hosts, integration operations and option snapshots.

use super::{Js, JsResult, policy, text};
use crate::js_glue::{
    callback::{bind_callback, callback_with},
    promise::promise,
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let inputs = js.get(args, "1")?;
    let input = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "positiveInteger" => positive_integer(js, input("0")?, &input("1")?),
        "defaultLimit" => {
            let value = input("0")?;
            let value = if js.nullish(&value) { input("1")? } else { value };
            positive_integer(js, value, &input("2")?)
        }
        "cleanupFailure" => cleanup_failure(js, hooks, [input("0")?, input("1")?, input("2")?]),
        "endpointUrl" => endpoint_url(js, input("0")?, &input("1")?, input("2")?),
        "utf8Bytes" => utf8_bytes(js, input("0")?),
        "byteLength" => byte_length(js, input("0")?, js.truthy(&input("1")?)),
        "effectHost" => companion_host(js, hooks, TASK_HOST, "effect host"),
        "runEffect" => run_effect(js, hooks.clone(), [input("0")?, input("1")?, input("2")?]),
        "execution" => execution(js, hooks.clone(), input("0")?, input("1")?),
        "begin" | "errorCode" | "child" => integration(js, hooks, &action, &inputs),
        "operations" => operations(js, hooks, input("0")?),
        "sessionOptions" => session_options(js, &input("0")?),
        _ => super::surface_client::dispatch(js, &action, &inputs, hooks),
    }
}

/// `callA2A`, turning a Rust policy rejection that starts with `prefix` into a `TypeError`.
pub(super) fn call_mapped<J: Js>(js: J, operation: &str, args: &[J::Value], prefix: &str) -> JsResult<J> {
    let json = js.text(&js.stringify(js.array(args)?)?).unwrap_or_default();
    match crate::a2a::call_json(operation, &json) {
        Ok(result) => js.parse(js.string(&result)),
        Err(message) if message.starts_with(prefix) => Err(js.error("TypeError", &message)),
        Err(message) => Err(js.error("Error", &message)),
    }
}

/// A JavaScript number's decimal text, as a template literal would print it.
pub(super) fn number_text<J: Js>(js: J, value: &J::Value) -> JsResult<J, String> {
    Ok(js.text(&text(js, std::slice::from_ref(value))?).unwrap_or_default())
}

pub(super) fn positive_integer<J: Js>(js: J, value: J::Value, label: &J::Value) -> JsResult<J> {
    if !js.truthy(&policy(js, "positiveInteger", std::slice::from_ref(&value))?) {
        let label = js.text(label).unwrap_or_default();
        return Err(js.error("TypeError", &format!("{label} must be a positive integer")));
    }
    Ok(value)
}

pub(super) fn cleanup_failure<J: Js>(js: J, hooks: &J::Value, [code, stage, message]: [J::Value; 3]) -> JsResult<J> {
    let failure = js.record(&[
        ("code", code),
        ("stage", stage),
        ("message", message),
        ("usageCoverage", js.get(hooks, "NO_USAGE")?),
        ("possiblyBilledAttemptsWithoutUsage", js.number(0.0)),
    ])?;
    js.call(&js.global_value("Object")?, "freeze", &[failure])
}

pub(super) fn endpoint_url<J: Js>(js: J, url: J::Value, options: &J::Value, label: J::Value) -> JsResult<J> {
    let username = js.text(&js.get(&url, "username")?).unwrap_or_default();
    let password = js.text(&js.get(&url, "password")?).unwrap_or_default();
    let facts = js.record(&[
        ("protocol", js.get(&url, "protocol")?),
        ("origin", js.get(&url, "origin")?),
        ("hostname", js.get(&url, "hostname")?),
        ("credentials", js.boolean(!username.is_empty() || !password.is_empty())),
    ])?;
    let https = js.record(&[("requireHttps", js.get(options, "requireHttps")?)])?;
    call_mapped(js, "endpoint", &[facts.clone(), https, label.clone()], "A2A ")?;
    let origins = js.get(options, "allowedOrigins")?;
    let private = js.get(options, "allowPrivateNetwork")?;
    if js.is_undefined(&origins) && !js.equal(&private, &js.boolean(false)) {
        return Ok(url);
    }
    let allowed = if js.is_undefined(&origins) {
        js.undefined()
    } else {
        let mut normalized = Vec::new();
        for origin in js.elements(&origins)? {
            normalized.push(js.get(&js.new_instance("URL", &[origin])?, "origin")?);
        }
        js.array(&normalized)?
    };
    let checked = js.object()?;
    js.spread(&checked, options.clone())?;
    js.set(&checked, "allowedOrigins", &allowed)?;
    call_mapped(js, "endpoint", &[facts, checked, label], "A2A ")?;
    Ok(url)
}

pub(super) fn utf8_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if let Some(size) = js.utf8_bytes(&value) {
        return Ok(js.number(size));
    }
    let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[value])?;
    js.get(&encoded, "byteLength")
}

/// The UTF-8 size of a value's JSON; `strict` rejects values JSON cannot represent.
pub(super) fn byte_length<J: Js>(js: J, value: J::Value, strict: bool) -> JsResult<J> {
    let serialized = js.call(&js.global_value("JSON")?, "stringify", &[value])?;
    if strict && js.is_undefined(&serialized) {
        return Err(js.error("TypeError", "A2A value is not JSON serializable"));
    }
    utf8_bytes(js, serialized)
}

/// A Core runtime host published on `ModelAdapter` under a registered symbol.
pub(super) fn companion_host<J: Js>(js: J, hooks: &J::Value, key: &str, label: &str) -> JsResult<J> {
    let symbol = js.call(&js.global_value("Symbol")?, "for", &[js.string(key)])?;
    let args = [js.get(hooks, "ModelAdapter")?, symbol];
    let host = js.call(&js.global_value("Reflect")?, "get", &args)?;
    let missing = if label == "effect host" {
        js.is_undefined(&host)
    } else {
        !js.truthy(&host)
    };
    if missing {
        return Err(js.error(
            "Error",
            &format!("@alvin0/ai-agent-sdk-a2a requires the Core Rust {label}"),
        ));
    }
    Ok(host)
}

const TASK_HOST: &str = "@alvin0/ai-agent-sdk/companion-task-host";
const INTEGRATION_HOST: &str = "@alvin0/ai-agent-sdk/companion-integration-host";

fn run_effect<J: Js>(js: J, hooks: J::Value, [name, invoke, signal]: [J::Value; 3]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let run = companion_host(js, &hooks, TASK_HOST, "effect host")?;
        let runtime = js.call(&hooks, "requireA2ARustRuntime", &[])?;
        let task = js.call(&runtime, "callHost", &[name.clone(), js.string("null")])?;
        let state = js.record(&[("invoke", invoke)])?;
        let callback = bind_callback(js, &state, move |[state, _, _]| {
            promise(js, move |scope| async move {
                let invoke = js.get(&state, "invoke")?;
                let result = scope.wait_result(js.invoke(&invoke, &js.undefined(), &[])).await?;
                js.set(&state, "result", &result)?;
                Ok(js.null())
            })
        })?;
        let callbacks = js.new_instance("Map", &[js.array(&[js.array(&[name, callback])?])?])?;
        let options = if js.is_undefined(&signal) {
            js.object()?
        } else {
            js.record(&[("signal", any_signal(js, signal)?)])?
        };
        scope
            .wait_result(js.invoke(&run, &js.undefined(), &[task, callbacks, options]))
            .await?;
        js.get(&state, "result")
    })
}

pub(super) fn any_signal<J: Js>(js: J, signal: J::Value) -> JsResult<J> {
    js.call(&js.global_value("AbortSignal")?, "any", &[js.array(&[signal])?])
}

fn execution<J: Js>(js: J, hooks: J::Value, callbacks: J::Value, failures: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let run = companion_host(js, &hooks, TASK_HOST, "effect host")?;
        let runtime = js.call(&hooks, "requireA2ARustRuntime", &[])?;
        let errors = js.new_instance("Map", &[])?;
        let entries = js.call(&js.global_value("Array")?, "from", &[failures])?;
        for entry in js.elements(&entries)? {
            let effect = callback_with(js, &js.get_static(&entry, "1")?, |js, callback, args| {
                let payload = args.first().cloned().unwrap_or_else(|| js.undefined());
                let resolve = args.get(2).cloned().unwrap_or_else(|| js.undefined());
                let resolved = js.invoke(&resolve, &js.undefined(), &[payload])?;
                js.invoke(&callback, &js.undefined(), &[resolved])
            })?;
            js.call(&errors, "set", &[js.get_static(&entry, "0")?, effect])?;
        }
        let options = js.record(&[("errorCallbacks", errors)])?;
        let task = js.call(&runtime, "a2aExecute", &[])?;
        scope
            .wait_result(js.invoke(&run, &js.undefined(), &[task, callbacks, options]))
            .await?;
        Ok(js.undefined())
    })
}

fn integration<J: Js>(js: J, hooks: &J::Value, action: &str, inputs: &J::Value) -> JsResult<J> {
    let host = companion_host(js, hooks, INTEGRATION_HOST, "integration host")?;
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "begin" => js.call(
            &host,
            "begin",
            &[js.string("a2a"), input("0")?, input("1")?, input("2")?],
        ),
        "errorCode" => js.call(&host, "errorCode", &[js.string("a2a"), input("0")?]),
        _ => js.call(&host, "child", &[input("0")?, input("1")?]),
    }
}

/// The request and execute operations (with one attempt each) for a server execution.
fn operations<J: Js>(js: J, hooks: &J::Value, logger: J::Value) -> JsResult<J> {
    let host = companion_host(js, hooks, INTEGRATION_HOST, "integration host")?;
    let logger = js.call(&host, "child", &[logger, js.string("a2a-server-request")])?;
    let begin = |operation: &str| {
        let host = companion_host(js, hooks, INTEGRATION_HOST, "integration host")?;
        js.call(
            &host,
            "begin",
            &[
                js.string("a2a"),
                logger.clone(),
                js.string("a2a-server"),
                js.string(operation),
            ],
        )
    };
    let request = begin("request")?;
    let request_attempt = js.call(&request, "attempt", &[js.number(1.0)])?;
    let execute = begin("execute")?;
    let execute_attempt = js.call(&execute, "attempt", &[js.number(1.0)])?;
    let handles = js.array(&[request_attempt, request, execute_attempt, execute])?;
    let settle = |method: &'static str| {
        bind_callback(js, &handles, move |[handles, code, _]| {
            let args = if method == "fail" { vec![code] } else { vec![] };
            for handle in js.elements(&handles)? {
                js.call(&handle, method, &args)?;
            }
            Ok(js.undefined())
        })
    };
    js.record(&[
        ("success", settle("success")?),
        ("abort", settle("abort")?),
        ("fail", settle("fail")?),
    ])
}

const FROZEN_LISTS: [&str; 2] = ["skills", "interceptors"];
const FROZEN_RECORDS: [&str; 2] = ["trace", "team"];

fn frozen_copy<J: Js>(js: J, value: J::Value, list: bool) -> JsResult<J> {
    let copy = if list {
        js.array(&js.elements(&value)?)?
    } else {
        js.object()?
    };
    if !list {
        js.spread(&copy, value)?;
    }
    js.call(&js.global_value("Object")?, "freeze", &[copy])
}

/// A frozen session option snapshot whose nested collections cannot change underneath it.
fn session_options<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let output = js.object()?;
    js.spread(&output, options.clone())?;
    for name in ["historyLimits", "runtimeLimits"] {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) {
            js.set(&output, name, &frozen_copy(js, value, false)?)?;
        }
    }
    let tools = js.get(options, "tools")?;
    if js.truthy(&js.call(&js.global_value("Array")?, "isArray", std::slice::from_ref(&tools))?) {
        js.set(&output, "tools", &frozen_copy(js, tools, true)?)?;
    }
    for name in FROZEN_LISTS {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) {
            js.set(&output, name, &frozen_copy(js, value, true)?)?;
        }
    }
    let hooks = js.get(options, "hooks")?;
    if !js.is_undefined(&hooks) {
        js.set(&output, "hooks", &frozen_copy(js, hooks, false)?)?;
    }
    let compaction = js.get(options, "compaction")?;
    if !js.is_undefined(&compaction) && !js.equal(&compaction, &js.boolean(false)) {
        js.set(&output, "compaction", &frozen_copy(js, compaction, false)?)?;
    }
    for name in FROZEN_RECORDS {
        let value = js.get(options, name)?;
        if !js.is_undefined(&value) {
            js.set(&output, name, &frozen_copy(js, value, false)?)?;
        }
    }
    js.call(&js.global_value("Object")?, "freeze", &[output])
}
