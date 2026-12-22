//! Register hooks without serializing opaque callback handles.
use super::*;
use crate::js_glue::iterable::for_each;

fn scalar<J: Js>(js: J, v: J::Value) -> JsResult<J> {
    if js.is_undefined(&v) || matches!(js.type_of(&v), Type::String | Type::Boolean) {
        Ok(v)
    } else {
        js.object()
    }
}

pub(super) fn capture<J: Js>(js: J, [sources, _, _]: [J::Value; 3]) -> JsResult<J> {
    let callbacks = js.array(&[])?;
    let metadata = js.array(&[])?;
    for_each(js, &sources, |source| {
        let entries = js.call_static(&live(js, "Object")?, "entries", &[source])?;
        for_each(js, &entries, |entry| {
            let [event, rows] = js.read_slots(&entry, ["0", "1"])?;
            for_each(js, &rows, |row| {
                require_destructurable(js, &row, "onFailure", "row")?;
                let [failure, background, matcher, timeout] =
                    js.read_slots(&row, ["onFailure", "async", "matcher", "timeoutMs"])?;
                js.call_static(&callbacks, "push", &[row])?;
                let push = js.get_static(&metadata, "push")?;
                let data = js.array(&[
                    event.clone(),
                    failure,
                    scalar(js, background)?,
                    scalar(js, matcher)?,
                    timeout,
                ])?;
                js.invoke(&push, &metadata, &[data]).map(drop)
            })
        })
    })?;
    js.record_static(&[("callbacks", callbacks), ("metadata", metadata)])
}

pub(super) fn inbox<J: Js>(js: J, [state, op, value]: [J::Value; 3]) -> JsResult<J> {
    let get = |k| js.get_object_static(&state, k);
    let set = |k, v| js.write_slot(&state, k, &v);
    match js.text(&op).as_deref() {
        Some("signal") => {
            let mut controller = get("controller")?;
            if !js.truthy(&get("closed")?) && js.is_undefined(&controller) {
                controller = js.new_instance("AbortController", &[])?;
                set("controller", controller.clone())?;
            }
            js.opt_get_static(&controller, "signal")
        }
        Some("complete") => {
            if !js.truthy(&get("closed")?) {
                let mut ready = get("ready")?;
                if js.is_undefined(&ready) {
                    ready = js.array(&[])?;
                    set("ready", ready.clone())?;
                }
                js.call_static(&ready, "push", &[value])?;
            }
            Ok(js.undefined())
        }
        Some("drain") => {
            let ready = get("ready")?;
            set("ready", js.undefined())?;
            Ok(ready)
        }
        _ => {
            set("closed", js.boolean(true))?;
            let controller = get("controller")?;
            if !js.nullish(&controller) {
                // run-lifecycle-wave.ts close
                js.call_labeled(&controller, ("abort", "controller?.abort"), &[])?;
            }
            set("ready", js.undefined())?;
            Ok(js.undefined())
        }
    }
}

pub(super) fn timing<J: Js>(js: J, [options, _, _]: [J::Value; 3]) -> JsResult<J> {
    require_destructurable(js, &options, "hookTimeoutMs", "options")?;
    let [timeout, teardown] = js.read_slots(&options, ["hookTimeoutMs", "hookTeardownTimeoutMs"])?;
    if js.is_undefined(&timeout) && js.is_undefined(&teardown) {
        return Ok(js.undefined());
    }
    let duration = if js.equal(&timeout, &js.string("auto")) {
        js.undefined()
    } else {
        timeout
    };
    js.record_static(&[("timeoutMs", duration), ("teardownMs", teardown)])
}

pub(super) fn result<J: Js>(js: J, [state, reply, _]: [J::Value; 3]) -> JsResult<J> {
    if !js.equal(&reply, &js.string("cancelled"))
        && !js.truthy(&js.get_static(
            &js.get_static(&js.get_static(&state, "deadline")?, "signal")?,
            "aborted",
        )?)
    {
        if matches(js, &js.get_static(&reply, "0")?, "status", "rejected")? {
            return Err(js.throw(js.get_static(&js.get_static(&reply, "0")?, "reason")?));
        }
        return js.record_static(&[
            ("done", js.boolean(true)),
            ("value", js.get_static(&js.get_static(&reply, "0")?, "value")?),
        ]);
    }
    let timing = js.get_static(&state, "timing")?;
    let timeout = if js
        .numeric(&js.get_static(&timing, "teardownMs")?)
        .is_some_and(|v| v > 2147483647.)
    {
        js.number(1.)
    } else {
        js.get_static(&timing, "teardownMs")?
    };
    js.record_static(&[("done", js.boolean(false)), ("timeout", timeout)])
}

pub(super) fn expired<J: Js>(js: J, [state, settled, _]: [J::Value; 3]) -> JsResult<J> {
    let get = |key| js.get_static(&state, key);
    let signal = js.get_static(&get("deadline")?, "signal")?;
    let cause = js.construct(&get("StreamAbortError")?, &[js.get_static(&signal, "reason")?])?;
    let (method, ms) = if !js.truthy(&settled) {
        ("hookTeardown", "teardownMs")
    } else if js.truthy(&js.get_static(&get("parent")?, "aborted")?) {
        return Err(js.throw(cause));
    } else {
        ("hookExpired", "timeoutMs")
    };
    let timing = get("timing")?;
    Err(js.throw(js.call_static(
        &state,
        method,
        &[js.get_static(&timing, ms)?, js.get_static(&timing, "name")?, cause],
    )?))
}
