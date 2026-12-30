mod family;

use crate::js_glue::{Js, JsResult, callback::callback_with, sync_policy::overlay};
use std::slice::from_ref;

// Extension callbacks retain their own receiver and Rust runtime. Built-in generation
// exchanges do not create a task or iterator through this bridge.
pub(in crate::js_glue) fn extensions<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let selection = js.get_static(args, "0")?;
    let runtime = js.get_static(&selection, "binding")?;
    let hooks = js.get_static(args, "1")?;
    let data = js.record_static(&[("runtime", runtime.clone()), ("hooks", hooks)])?;
    let bridge = js.record_static(&[
        ("sseChunk", js.get_static(&runtime, "providerSseChunk")?),
        ("SseDecoder", js.get_static(&runtime, "ProviderSseDecoder")?),
        ("family", family::create(js, &data)?),
        ("stream", bridge_action(js, &data, "stream")?),
        ("json", bridge_action(js, &data, "json")?),
        ("operate", bridge_action(js, &data, "operate")?),
    ])?;
    let version = js.opt_call(&runtime, "providerEndpointPolicyVersion", &[])?;
    if js.equal(&version, &js.number(1.0)) {
        for name in ["endpointPolicy", "endpointTask"] {
            js.define(&bridge, name, &bridge_action(js, &data, name)?)?;
        }
    }
    Ok(bridge)
}

fn bridge_action<J: Js>(js: J, data: &J::Value, action: &'static str) -> JsResult<J> {
    callback_with(js, data, move |js, data, args| {
        let [input, host, options, last] = arguments(js, args);
        match action {
            "endpointPolicy" => evaluate(js, &data, [input, host, options, last], true),
            "endpointTask" => {
                let plain = js.object()?;
                let error_details = js.get_static(&host, "errorDetails")?;
                js.copy_except(&plain, &host, &["errorDetails"])?;
                let hooks = js.get_static(&data, "hooks")?;
                let restore = restore(js, &hooks, last, true)?;
                let settings = js.record_static(&[("rehydrateError", restore)])?;
                if !js.is_undefined(&options) {
                    js.define(&settings, "signal", &options)?;
                }
                if !js.is_undefined(&error_details) {
                    js.define(&settings, "errorDetails", &error_details)?;
                }
                operate(js, &data, [input, plain, settings], (true, false))
            }
            "operate" => operate(js, &data, [input, host, options], (true, js.truthy(&last))),
            "stream" => operate(js, &data, [input, host, options], (false, true)),
            _ => operate(js, &data, [input, host, options], (false, false)),
        }
    })
}

fn operate<J: Js>(
    js: J,
    data: &J::Value,
    [input, options, task_options]: [J::Value; 3],
    (auxiliary, stream): (bool, bool),
) -> JsResult<J> {
    let runtime = js.get_static(data, "runtime")?;
    let hooks = js.get_static(data, "hooks")?;
    let host = invoke(js, &hooks, "createRustHost", from_ref(&options))?;
    let input = if auxiliary {
        js.record_static(&[("auxiliary", input)])?
    } else {
        input
    };
    let plan = js.stringify(input)?;
    let sync = js.get_static(&host, "sync")?;
    let task = if !auxiliary && stream {
        let prepared = js.get_static(&options, "preparedBody")?;
        js.opt_call(&prepared, "task", &[plan.clone(), sync.clone()])?
    } else {
        js.undefined()
    };
    let task = if js.nullish(&task) {
        invoke(js, &runtime, "providerHttp", &[plan, sync])?
    } else {
        task
    };
    let method = js.get_static(&task, if stream { "iterateOwned" } else { "runOwned" })?;
    if js.type_of(&method) == super::super::Type::Function {
        // This task and its host were created together above. Give the
        // executor direct access to the fetch capability for their lifetime.
        let redirect = js.get_static(&hooks, "RedirectError")?;
        let check = js.get_static(&redirect, "is")?;
        let args = js.array(&[task.clone(), host, task_options, check, options, redirect])?;
        return js.invoke(&method, &task, &[args]);
    }
    if stream {
        crate::js_glue::attempt_stream::start(js, &hooks, [task, host, task_options])
    } else {
        invoke(js, &hooks, "runRustTask", &[task, host, task_options])
    }
}

fn evaluate<J: Js>(
    js: J,
    data: &J::Value,
    [name, input, effects, custom]: [J::Value; 4],
    endpoint: bool,
) -> JsResult<J> {
    use super::values::{js_value, json_value};
    use crate::provider_http::policy::{Fault, dispatch};
    let operation = js.text(&name).unwrap_or_default();
    let input = json_value(js, input)?;
    let mut errors = Vec::new();
    // The installed bridge already runs in Rust. Only an actual policy
    // effect needs the host, and its exception must keep object identity.
    let reply = dispatch(&operation, &input, &mut |kind, payload| {
        let effect = || {
            let handler = js.get(&effects, kind)?;
            let value = js.invoke(&handler, &effects, &[js_value(js, &payload)?])?;
            let mut packet = json_value(js, js.record_static(&[("value", value)])?)?;
            Ok(packet
                .get_mut("value")
                .map_or(serde_json::Value::Null, serde_json::Value::take))
        };
        effect().map_err(|error| {
            let Ok(handle) = u32::try_from(errors.len()) else {
                return Fault::range("Provider effect error capacity exceeded");
            };
            errors.push(error);
            Fault::thrown(handle)
        })
    });
    let fault = match reply {
        Ok(value) => return js_value(js, &value),
        Err(fault) => fault,
    };
    if let Some(handle) = fault.handle().and_then(|id| usize::try_from(id).ok())
        && handle < errors.len()
    {
        return Err(errors.swap_remove(handle));
    }
    let hooks = js.get_static(data, "hooks")?;
    let fault = js_value(js, &serde_json::json!(fault))?;
    Err(js.throw(rehydrate(js, (&hooks, &custom), fault, endpoint)?))
}

fn restore<J: Js>(js: J, hooks: &J::Value, custom: J::Value, endpoint: bool) -> JsResult<J> {
    let hooks = hooks.clone();
    js.function(move |[mut fault, resolve, _]| {
        if endpoint {
            let cause = js.get_static(&fault, "cause")?;
            if !js.is_undefined(&cause) {
                fault = overlay(js, fault)?;
                js.set_static(&fault, "cause", &js.invoke(&resolve, &js.undefined(), &[cause])?)?;
            }
        }
        rehydrate(js, (&hooks, &custom), fault, endpoint)
    })
}

fn rehydrate<J: Js>(js: J, (hooks, custom): (&J::Value, &J::Value), fault: J::Value, endpoint: bool) -> JsResult<J> {
    let name = js.text(&js.get_static(&fault, "type")?).unwrap_or_default();
    let message = js.get_static(&fault, "message")?;
    match name.as_str() {
        "TypeError" if js.equal(&js.get_static(&fault, "code")?, &js.string("ERR_INVALID_URL")) => {
            let error = js.named_error(&name, message)?;
            js.define(&error, "code", &js.get_static(&fault, "code")?)?;
            let details = js.get_static(&fault, "details")?;
            js.define(&error, "input", &js.get_static(&details, "input")?)?;
            Ok(error)
        }
        "TypeError" | "RangeError" => js.named_error(&name, message),
        "SyntaxError" if endpoint => js.named_error(&name, message),
        "TimeoutError" => js.new_instance("DOMException", &[message, js.string(&name)]),
        "AgentSdkError" | "ModelError" => {
            js.construct(&js.get(hooks, &name)?, &[message, js.get_static(&fault, "code")?])
        }
        _ => {
            if !js.nullish(custom) {
                let error = js.invoke(custom, &js.undefined(), &[fault])?;
                if !js.nullish(&error) {
                    return Ok(error);
                }
            }
            js.new_instance("Error", &[message])
        }
    }
}

fn invoke<J: Js>(js: J, target: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get(target, name)?, &js.undefined(), args)
}

fn arguments<J: Js, const N: usize>(js: J, args: &[J::Value]) -> [J::Value; N] {
    std::array::from_fn(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()))
}

fn is_sdk_error<J: Js>(js: J, hooks: &J::Value, error: J::Value) -> JsResult<J> {
    let constructor = js.get_static(hooks, "AgentSdkError")?;
    match js.is_instance(&error, &constructor) {
        Ok(result) => js.record_static(&[("agentSdkError", js.boolean(result))]),
        Err(error) => {
            js.caught(error)?;
            js.object()
        }
    }
}
