//! An expiry belongs to a pipeline only if the linked signal still carries
//! that pipeline's reason. Parent cancellation must not become a timeout.
use super::*;

fn expired<J: Js>(js: J, state: &J::Value) -> JsResult<J, bool> {
    let reason = js.get_object_static(state, "reason")?;
    Ok(!js.is_undefined(&reason)
        && js.equal(
            &js.get_static(&js.get_object_static(state, "signal")?, "reason")?,
            &reason,
        ))
}

pub(super) fn check<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    Ok(js.boolean(expired(js, &state)?))
}

fn body_deadline<J: Js>(js: J, limit: &J::Value) -> JsResult<J, bool> {
    Ok(!js.is_undefined(limit) && !js.equal(&js.get_static(limit, "pipeline")?, &js.boolean(true)))
}

pub(super) fn fire<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let read = |k| js.get_object_static(&state, k);
    if js.truthy(&js.get_static(&read("parent")?, "aborted")?) {
        return Ok(js.undefined());
    }
    let ms = js.global_call("String", &[read("milliseconds")?])?;
    let body = body_deadline(js, &read("body")?)?;
    let plan = crate::tool::policy("expiryReason", &serde_json::json!({"body":body,"ms":js.text(&ms)}));
    let message = js.string(
        plan.get("message")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default(),
    );
    let kind = plan.get("kind").and_then(serde_json::Value::as_str).unwrap_or_default();
    let reason = if kind == "Error" {
        js.new_instance("Error", &[message])?
    } else {
        js.new_instance("DOMException", &[message, js.string(kind)])?
    };
    js.set_static(&state, "reason", &reason)?;
    js.call_static(&read("controller")?, "abort", &[reason])?;
    js.call_static(&read("wake")?, "resolve", &[js.undefined()])?;
    Ok(js.undefined())
}

fn cleanup<J: Js>(js: J, state: &J::Value, hold: &J::Value) -> JsResult<J> {
    if js.nullish(hold) {
        return Ok(js.undefined());
    }
    js.invoke(hold, &js.undefined(), &[js.get_object_static(state, "reason")?])
}

fn settled<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.record_static(&[("kind", js.string("settled")), ("value", value)])
}

pub(super) fn read<J: Js>(js: J, [state, invoke, hold]: [J::Value; 3]) -> JsResult<J> {
    if expired(js, &state)? {
        let pending = cleanup(js, &state, &hold)?;
        if js.is_undefined(&pending) {
            return named(js, "expired");
        }
        return js.call_static(&state, "finishTimeout", &[pending]);
    }
    let pending = js.invoke(&invoke, &js.undefined(), &[js.get_object_static(&state, "signal")?])?;
    if !js.is_instance(&pending, &live(js, "Promise")?)? {
        return settled(js, pending);
    }
    js.call_static(
        &state,
        "race",
        &[
            pending,
            hold,
            js.get_static(&js.get_static(&state, "wake")?, "promise")?,
        ],
    )
}

pub(super) fn race<J: Js>(js: J, [state, first, work]: [J::Value; 3]) -> JsResult<J> {
    if expired(js, &state)? || js.is_undefined(&first) {
        let held = cleanup(js, &state, &js.get_object_static(&work, "hold")?)?;
        let pending = if js.nullish(&held) {
            js.get_object_static(&work, "pending")?
        } else {
            held
        };
        return js.call_static(&state, "finishTimeout", &[pending]);
    }
    if matches(js, &first, "kind", "error")? {
        return Err(js.throw(js.get_object_static(&first, "error")?));
    }
    settled(js, js.get_object_static(&first, "value")?)
}

pub(super) fn finish<J: Js>(js: J, [state, done, _]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&done) {
        return named(js, "expired");
    }
    let read = |k| js.get_object_static(&state, k);
    let body = read("body")?;
    let time = read("teardownMs")?;
    let reason = read("reason")?;
    let failure = if body_deadline(js, &body)? {
        js.call_static(&state, "bodyTeardown", &[time, reason])?
    } else {
        let [name, stage] = js.read_slots(&state, ["toolName", "stage"])?;
        js.call_static(&state, "stageTeardown", &[time, name, stage, reason])?
    };
    Err(js.throw(failure))
}

fn complete<J: Js>(js: J, [reply, _, _]: [J::Value; 3]) -> JsResult<J> {
    if matches(js, &reply, "kind", "expired")? {
        named(js, "timedOut")
    } else {
        js.record_static(&[
            ("kind", js.string("result")),
            ("result", js.get_static(&reply, "value")?),
        ])
    }
}

pub(super) fn drive<J: Js>(js: J, [timer, invoke, _]: [J::Value; 3]) -> JsResult<J> {
    // Only a successful promise check transfers disposal to the reader.
    let mut transferred = false;
    let run = || {
        let pending = js.call_static(&timer, "read", &[invoke])?;
        if js.is_instance(&pending, &live(js, "Promise")?)? {
            transferred = true;
            let task = js.call_static(&pending, "then", &[js.entry("deadline-complete", complete)?])?;
            let finally = js.get_static(&task, "finally")?;
            js.invoke(&finally, &task, &[js.get_static(&timer, "dispose")?])
        } else {
            complete(js, [pending, js.undefined(), js.undefined()])
        }
    };
    let result = run();
    if !transferred {
        js.call_static(&timer, "dispose", &[])?;
    }
    result
}
