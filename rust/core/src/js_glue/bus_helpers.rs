use super::{Js, JsResult, Type, callback, leaf_effect as effect, promise};
use serde_json::Value;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let value = js.get(args, "1")?;
    let extra = js.get(args, "2")?;
    let hooks = js.get(args, "3")?;
    match action.as_str() {
        "deadline" => deadline(js, value, extra, hooks),
        "race" => race(js, value, extra),
        "timeout" => Ok(js.boolean(is_timeout(js, &value))),
        "eventId" => event_id(js, value, hooks),
        "requiredBoundary" => required_boundary(js, value),
        "publicFlushResult" => public_result(js, value),
        "sameEnvelope" => same_envelope(js, value, extra),
        "resource" => resource(js, value, extra, hooks),
        "safeFailure" => {
            let source = js.call_static(&hooks, "safeErrorRecord", &[value])?;
            let input = js.record(&[("source", source), ("message", extra)])?;
            let failure = policy(js, "safeFailure", &input)?;
            js.call_static(&hooks, "deepFreeze", &[failure])
        }
        _ => Err(js.error("TypeError", "Unknown observation bus helper")),
    }
}

fn policy<J: Js>(js: J, name: &str, input: &J::Value) -> JsResult<J> {
    let input = effect::encode(js, input.clone())?;
    let output = effect::observation(js, name, &input, |_, _| Ok(Value::Null))?;
    effect::decode(js, &output)
}

fn deadline<J: Js>(js: J, timeout: J::Value, external: J::Value, hooks: J::Value) -> JsResult<J> {
    let controller = js.new_instance("AbortController", &[])?;
    let timer = js.new_instance("AbortController", &[])?;
    let cancel = js.get_static(&timer, "signal")?;
    let task = js.call_static(
        &hooks,
        "observationTask",
        &[js.string("deadline"), timeout, cancel.clone()],
    )?;
    let state = js.record(&[
        ("controller", controller.clone()),
        ("timer", timer),
        ("external", external.clone()),
        ("cancel", cancel),
    ])?;
    let fulfilled = callback::bind_callback(js, &state, move |[state, _, _]| {
        abort_with(
            js,
            &state,
            dom_error(js, "observation deadline exceeded", "TimeoutError")?,
        )
    })?;
    let rejected = callback::bind_callback(js, &state, move |[state, reason, _]| {
        if !js.truthy(&js.get_static(&js.get_static(&state, "cancel")?, "aborted")?) {
            abort_with(js, &state, reason)?;
        }
        Ok(js.undefined())
    })?;
    js.call_static(&task, "then", &[fulfilled, rejected])?;
    let abort = callback::bind_callback(js, &state, move |[state, _, _]| {
        let reason = js.opt_get_static(&js.get_static(&state, "external")?, "reason")?;
        let reason = if js.nullish(&reason) {
            dom_error(js, "observation aborted", "AbortError")?
        } else {
            reason
        };
        abort_with(js, &state, reason)
    })?;
    if js.equal(&js.opt_get_static(&external, "aborted")?, &js.boolean(true)) {
        js.invoke(&abort, &js.undefined(), &[])?;
    } else {
        js.listen(&external, &abort)?;
    }
    js.set(&state, "listener", &abort)?;
    let clear = callback::bind_callback(js, &state, move |[state, _, _]| {
        js.call_static(&js.get_static(&state, "timer")?, "abort", &[])?;
        js.unlisten(&js.get_static(&state, "external")?, &js.get_static(&state, "listener")?)?;
        Ok(js.undefined())
    })?;
    js.record(&[("signal", js.get_static(&controller, "signal")?), ("clear", clear)])
}

fn abort_with<J: Js>(js: J, state: &J::Value, reason: J::Value) -> JsResult<J> {
    js.call_static(&js.get_static(state, "controller")?, "abort", &[reason])
}

fn dom_error<J: Js>(js: J, message: &str, name: &str) -> JsResult<J> {
    js.new_instance("DOMException", &[js.string(message), js.string(name)])
}

fn race<J: Js>(js: J, pending: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        let ignore = js.function(move |_| Ok(js.undefined()))?;
        js.call_static(&pending, "catch", &[ignore])?;
        let reason = js.get_static(&signal, "reason")?;
        let reason = if js.nullish(&reason) {
            js.new_instance("Error", &[js.string("observation aborted")])?
        } else {
            reason
        };
        return js.call_static(&js.global_value("Promise")?, "reject", &[reason]);
    }
    promise::race_abort(js, &pending, signal, "observation aborted")
}

fn is_timeout<J: Js>(js: J, signal: &J::Value) -> bool {
    let result = (|| {
        let reason = js.get_static(signal, "reason")?;
        Ok(js.type_of(&reason) == Type::Object
            && js.text(&js.get_static(&reason, "name")?).as_deref() == Some("TimeoutError"))
    })();
    match result {
        Ok(value) => value,
        Err(error) => {
            let _ = js.caught(error);
            false
        }
    }
}

fn event_id<J: Js>(js: J, event: J::Value, hooks: J::Value) -> JsResult<J> {
    match js.call_static(&js.global_value("Reflect")?, "get", &[event, js.string("eventId")]) {
        Ok(value) if js.string_units(&value).is_some_and(|length| length > 0.0) => return Ok(value),
        Err(error) => {
            let _ = js.caught(error);
        }
        _ => {}
    }
    js.call_static(&hooks, "createOperationId", &[])
}

fn required_boundary<J: Js>(js: J, rows: J::Value) -> JsResult<J> {
    let mut ids = Vec::new();
    for row in js.elements(&rows)? {
        if js.text(&js.get_static(&row, "requirement")?).as_deref() == Some("required") {
            ids.push(js.get_static(&row, "boundary")?);
        }
    }
    policy(js, "busRequiredBoundary", &js.array(&ids)?)
}

fn public_result<J: Js>(js: J, outcome: J::Value) -> JsResult<J> {
    let result = js.object()?;
    for key in [
        "complete",
        "exportedEvents",
        "pendingEvents",
        "rejectedCritical",
        "timedOut",
    ] {
        js.set(&result, key, &js.get_static(&outcome, key)?)?;
    }
    effect::freeze(js, result)
}

fn same_envelope<J: Js>(js: J, left: J::Value, right: J::Value) -> JsResult<J> {
    let envelope = |event: J::Value| {
        let mut values = Vec::new();
        for key in [
            "eventId",
            "sequence",
            "name",
            "phase",
            "occurredAt",
            "monotonicMs",
            "priority",
        ] {
            values.push(js.get_static(&event, key)?);
        }
        let json = js.global_value("JSON")?;
        for key in ["resource", "correlation"] {
            values.push(js.call_static(&json, "stringify", &[js.get_static(&event, key)?])?);
        }
        js.array(&values)
    };
    policy(js, "busEnvelope", &js.array(&[envelope(left)?, envelope(right)?])?)
}

fn resource<J: Js>(js: J, value: J::Value, version: J::Value, hooks: J::Value) -> JsResult<J> {
    let option = |key| js.opt_get_static(&js.get_static(&value, "resource")?, key);
    let default = |key, fallback| {
        let value = option(key)?;
        Ok(if js.nullish(&value) { fallback } else { value })
    };
    let result = js.record(&[
        ("sdkName", js.string("ai-agent-sdk")),
        ("sdkVersion", default("sdkVersion", version)?),
    ])?;
    for key in ["serviceName", "serviceVersion"] {
        if !js.is_undefined(&option(key)?) {
            js.define(&result, key, &js.get_static(&js.get_static(&value, "resource")?, key)?)?;
        }
    }
    js.define(&result, "runtime", &default("runtime", js.string("unknown"))?)?;
    js.call_static(&hooks, "deepFreeze", &[result])
}
