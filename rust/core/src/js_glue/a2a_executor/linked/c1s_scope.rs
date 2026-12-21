use crate::js_glue::{Js, JsResult, callback::bind_callback, promise::Deferred};

pub(super) fn dispatch<J: Js>(js: J, action: J::Value, args: &J::Value) -> JsResult<J> {
    let first = js.get_static(args, "1")?;
    let second = js.get_static(args, "2")?;
    match js.text(&action).as_deref() {
        Some("deadline") => deadline(js, first, second),
        Some("race") => race(js, first, second, true),
        Some("abortable") => race(js, first, second, false),
        _ => Err(js.error("TypeError", "Unknown A2A cancellation operation")),
    }
}

pub(super) fn deadline<J: Js>(js: J, timeout: J::Value, parent: J::Value) -> JsResult<J> {
    if js
        .numeric(&timeout)
        .is_some_and(|timeout| timeout > f64::from(u32::MAX))
    {
        return Err(js.error("RangeError", "A2A timeout exceeds the unsigned 32-bit limit"));
    }
    let controller = js.new_instance("AbortController", &[])?;
    let signal = js.get_static(&controller, "signal")?;
    let signal = if js.is_undefined(&parent) {
        signal
    } else {
        js.combine_abort_signals(&[parent, signal])?
    };
    let expire = bind_callback(js, &controller, move |[controller, _, _]| {
        let reason = js.new_instance(
            "DOMException",
            &[
                js.string("The operation was aborted due to timeout"),
                js.string("TimeoutError"),
            ],
        )?;
        js.call_static(&controller, "abort", &[reason])
    })?;
    let timer = js.global_call("setTimeout", &[expire, timeout])?;
    js.opt_call(&timer, "unref", &[])?;
    // Bound arguments keep the listener's self-reference visible to the JS collector.
    let state = js.record(&[("signal", signal.clone()), ("timer", timer)])?;
    let dispose = bind_callback(js, &state, move |[state, _, _]| {
        js.clear_timer(js.get_static(&state, "timer")?)?;
        let signal = js.get_static(&state, "signal")?;
        js.unlisten(&signal, &js.get_static(&state, "dispose")?)?;
        Ok(js.undefined())
    })?;
    js.set_static(&state, "dispose", &dispose)?;
    js.listen(&signal, &dispose)?;
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        js.invoke(&dispose, &js.undefined(), &[])?;
    }
    js.record(&[("signal", signal), ("dispose", dispose)])
}

fn race<J: Js>(js: J, pending: J::Value, parent: J::Value, fallback: bool) -> JsResult<J> {
    let signal = js.combine_abort_signals(std::slice::from_ref(&parent))?;
    let reason_signal = if fallback { parent } else { signal.clone() };
    if js.truthy(&js.get_static(&reason_signal, "aborted")?) {
        js.call_static(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        if fallback {
            return Err(js.throw(reason(js, &reason_signal, fallback)?));
        }
        js.call_static(&signal, "throwIfAborted", &[])?;
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let state = js.record(&[
        ("signal", signal.clone()),
        ("reasonSignal", reason_signal),
        ("reject", reject.clone()),
    ])?;
    let abort = bind_callback(js, &state, move |[state, _, _]| {
        if fallback {
            unlisten(js, &state)?;
        }
        let reason = reason(js, &js.get_static(&state, "reasonSignal")?, fallback)?;
        js.invoke(&js.get_static(&state, "reject")?, &js.undefined(), &[reason])
    })?;
    js.set_static(&state, "abort", &abort)?;
    js.listen(&signal, &abort)?;
    if fallback {
        let settle = |done: J::Value| {
            let context = js.record(&[("state", state.clone()), ("done", done)])?;
            bind_callback(js, &context, move |[context, value, _]| {
                unlisten(js, &js.get_static(&context, "state")?)?;
                js.invoke(&js.get_static(&context, "done")?, &js.undefined(), &[value])
            })
        };
        js.call_static(&pending, "then", &[settle(resolve)?, settle(reject)?])?;
    } else {
        let settled = js.call_static(&pending, "then", &[resolve, reject])?;
        let dispose = bind_callback(js, &state, move |[state, _, _]| {
            unlisten(js, &state)?;
            Ok(js.undefined())
        })?;
        js.call_static(&settled, "finally", &[dispose])?;
    }
    Ok(promise)
}

fn unlisten<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    js.unlisten(&js.get_static(state, "signal")?, &js.get_static(state, "abort")?)
}

fn reason<J: Js>(js: J, signal: &J::Value, fallback: bool) -> JsResult<J> {
    let reason = js.get_static(signal, "reason")?;
    if fallback && js.nullish(&reason) {
        return js.new_instance("Error", &[js.string("A2A operation aborted")]);
    }
    Ok(reason)
}
