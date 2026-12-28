use crate::js_glue::{
    Js, JsResult, Type,
    callback::{CallbackScope, callback_with},
    promise::promise,
};
use crate::provider_http::policy::{self as provider_policy, Fault};
use serde_json::Value;
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, action: &str, args: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    let [runtime, inputs, _] = args;
    let first = js.get_static(&inputs, "0")?;
    let second = js.get_static(&inputs, "1")?;
    let third = js.get_static(&inputs, "2")?;
    match action {
        "copilotPolicy" => policy(
            (js, &hooks),
            &js.text(&first).unwrap_or_default(),
            [second, third],
            None,
        ),
        "copilotEffects" => policy(
            (js, &hooks),
            &js.text(&first).unwrap_or_default(),
            [second, js.undefined()],
            Some(third),
        ),
        "copilotOptions" => project(js, &hooks, first, second),
        "copilotRehydrate" => rehydrate(js, &hooks, first, second),
        "copilotTask" => task(js, (&runtime, &hooks), [first, second, third]),
        "copilotEffect" => effect(js, [runtime, hooks], first, second),
        "copilotNumber" => number(js, first),
        _ => Err(js.error("TypeError", "Unknown Copilot bridge runtime operation")),
    }
}

pub(super) fn policy<J: Js>(
    (js, hooks): (J, &J::Value),
    name: &str,
    [input, cause]: [J::Value; 2],
    effects: Option<J::Value>,
) -> JsResult<J> {
    let operation = format!("copilot:{name}");
    let input = json_input(js, input)?;
    let mut thrown = Vec::new();
    let uses_effects = effects.is_some();
    let fault = match provider_policy::dispatch(&operation, &input, &mut |kind, payload| {
        let Some(effects) = &effects else {
            return Ok(Value::Null);
        };
        invoke_effect(js, effects, (kind, payload)).map_err(|error| {
            let id = u32::try_from(thrown.len()).unwrap_or(u32::MAX);
            thrown.push(error);
            Fault::thrown(id)
        })
    }) {
        Ok(value) => return crate::js_glue::leaf_effect::decode(js, &value),
        Err(fault) => fault,
    };
    if uses_effects && let Some(handle) = fault.handle() {
        return Err(thrown
            .into_iter()
            .nth(handle as usize)
            .unwrap_or_else(|| js.throw(js.undefined())));
    }
    let encoded = serde_json::to_string(&fault).map_err(|error| js.error("TypeError", &error.to_string()))?;
    let mut callbacks = CallbackScope::new(js);
    let error = js.parse(js.string(&encoded))?;
    let resolver = if uses_effects {
        js.undefined()
    } else {
        callbacks.function(move |_| Ok(cause.clone()))?
    };
    Err(js.throw(rehydrate(js, hooks, error, resolver)?))
}

fn json_input<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    let encoded = js.stringify(value)?;
    let encoded = js.text(&encoded).unwrap_or_default();
    crate::js_json_utf16::from_host(&encoded).map_err(|error| js.error("TypeError", &error.to_string()))
}

fn invoke_effect<J: Js>(js: J, effects: &J::Value, (kind, payload): (&str, Value)) -> JsResult<J, Value> {
    let value = js.call(effects, kind, &[crate::js_glue::leaf_effect::decode(js, &payload)?])?;
    let envelope = json_input(js, js.record_static(&[("value", value)])?)?;
    Ok(envelope.get("value").cloned().unwrap_or(Value::Null))
}

fn project<J: Js>(js: J, hooks: &J::Value, operation: J::Value, source: J::Value) -> JsResult<J> {
    let operation = js.text(&operation).unwrap_or_default();
    let Some(fields) = crate::provider_copilot::option_fields(&format!("copilot:{operation}")) else {
        return policy((js, hooks), &operation, [js.null(), js.undefined()], None);
    };
    project_fields(js, &source, &fields)
}

pub(super) fn project_fields<J: Js>(js: J, source: &J::Value, fields: &[(&'static str, &'static str)]) -> JsResult<J> {
    let mut entries = Vec::with_capacity(fields.len());
    for (key, target) in fields {
        let value = js.get_object_static(source, key)?;
        if !js.is_undefined(&value) {
            entries.push(js.array(&[js.string(target), value])?);
        }
    }
    js.call_static(&js.global_value("Object")?, "fromEntries", &[js.array(&entries)?])
}

fn rehydrate<J: Js>(js: J, hooks: &J::Value, fault: J::Value, resolver: J::Value) -> JsResult<J> {
    let source = js.get_static(&fault, "cause")?;
    let cause = if js.is_undefined(&resolver) {
        source.clone()
    } else {
        js.invoke(&resolver, &js.undefined(), from_ref(&source))?
    };
    let same = js.equal(&cause, &source);
    let cause = if same && js.type_of(&cause) == Type::Object && js.has(&cause, "type")? {
        rehydrate(js, hooks, cause, js.undefined())?
    } else if same && js.type_of(&cause) == Type::Null {
        js.undefined()
    } else {
        cause
    };
    let kind = js.text(&js.get_static(&fault, "type")?).unwrap_or_default();
    let message = js.get_static(&fault, "message")?;
    match kind.as_str() {
        "AgentSdkError" => {
            let details = if js.is_undefined(&cause) {
                cause
            } else {
                js.record_static(&[("cause", cause)])?
            };
            js.construct(
                &js.get(hooks, &kind)?,
                &[message, js.get_static(&fault, "code")?, details],
            )
        }
        "TypeError" | "RangeError" => js.named_error(&kind, message),
        "TimeoutError" => js.new_instance("DOMException", &[message, js.string(&kind)]),
        "CopilotTokenExchangeError" => {
            let detail = js.call_static(hooks, "credentialFailure", &[message, cause])?;
            js.construct(
                &js.get(hooks, &kind)?,
                &[detail, js.get_static(&fault, "code")?, js.get_static(&fault, "kind")?],
            )
        }
        "CopilotDeviceLoginError" => {
            let detail = js.call_static(hooks, "credentialFailure", &[message, cause])?;
            js.construct(&js.get(hooks, &kind)?, &[detail, js.get_static(&fault, "reason")?])
        }
        _ => js.new_instance("Error", &[message]),
    }
}

pub(super) fn task<J: Js>(
    js: J,
    (runtime, hooks): (&J::Value, &J::Value),
    [input, host, signal]: [J::Value; 3],
) -> JsResult<J> {
    let restore = callback_with(js, hooks, |js, hooks, args| {
        let fault = args.first().cloned().unwrap_or_else(|| js.undefined());
        let resolver = args.get(1).cloned().unwrap_or_else(|| js.undefined());
        rehydrate(js, &hooks, fault, resolver)
    })?;
    let sdk_error = js.get_static(hooks, "AgentSdkError")?;
    let details = js.function(move |[error, _, _]| error_details(js, &sdk_error, error))?;
    let options = js.record_static(&[
        ("settleAfterAbort", js.boolean(true)),
        ("errorDetails", details),
        ("rehydrateError", restore),
    ])?;
    if !js.is_undefined(&signal) {
        js.define(&options, "signal", &signal)?;
    }
    js.call_static(
        runtime,
        "operate",
        &[js.record_static(&[("copilot", input)])?, host, options],
    )
}

fn error_details<J: Js>(js: J, sdk_error: &J::Value, error: J::Value) -> JsResult<J> {
    let result = (|| {
        let name = if js.is_instance(&error, &js.global_value("RangeError")?)? {
            js.string("RangeError")
        } else {
            js.undefined()
        };
        let code = if js.is_instance(&error, sdk_error)? {
            js.get_static(&error, "code")?
        } else {
            js.undefined()
        };
        js.record_static(&[("name", name), ("code", code)])
    })();
    match result {
        Ok(value) => Ok(value),
        Err(error) => {
            js.caught(error)?;
            js.record_static(&[("name", js.undefined()), ("code", js.undefined())])
        }
    }
}

fn effect<J: Js>(js: J, [runtime, hooks]: [J::Value; 2], work: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let slot = js.object()?;
        let retained = slot.clone();
        let work = js.function(move |_| {
            let value = js.invoke(&work, &js.undefined(), &[]);
            let slot = retained.clone();
            promise(js, move |scope| async move {
                let value = scope.wait_result(value).await?;
                js.set_static(&slot, "value", &value)?;
                Ok(js.null())
            })
        })?;
        let callbacks = js.new_instance("Map", &[])?;
        js.call_static(&callbacks, "set", &[js.string("work"), work])?;
        let input = js.record_static(&[("callback", js.string("work"))])?;
        let host = js.record_static(&[("callbacks", callbacks)])?;
        scope
            .wait_result(Ok(task(js, (&runtime, &hooks), [input, host, signal])?))
            .await?;
        js.get_static(&slot, "value")
    })
}

pub(super) fn number<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) || js.numeric(&value).is_some_and(f64::is_finite) {
        Ok(value)
    } else {
        js.global_call("String", &[value])
    }
}
