use super::{
    Js, JsResult,
    promise::{Deferred, promise},
};

pub(super) fn combine<J: Js>(js: J, signals: &[J::Value]) -> JsResult<J> {
    let active = signals
        .iter()
        .filter(|value| !js.is_undefined(value))
        .cloned()
        .collect::<Vec<_>>();
    if let [signal] = active.as_slice() {
        return Ok(signal.clone());
    }
    js.combine_abort_signals(&active)
}

pub(super) fn abortable<J: Js>(js: J, pending: J::Value, signal: &J::Value) -> JsResult<J> {
    if js.is_undefined(signal) {
        return js.call(&js.global_value("Promise")?, "resolve", &[pending]);
    }
    if js.truthy(&js.get(signal, "aborted")?) {
        js.call(&pending, "catch", &[js.function(move |_| Ok(js.undefined()))?])?;
        let reason = reason(js, signal)?;
        return js.call(&js.global_value("Promise")?, "reject", &[reason]);
    }
    let Deferred {
        promise: result,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let listener = js.object()?;
    let callback = js.function(move |[listener, signal, reject]| {
        js.unlisten(&signal, &js.get(&listener, "abort")?)?;
        js.invoke(&reject, &js.undefined(), &[reason(js, &signal)?])
    })?;
    let abort = js.call(
        &callback,
        "bind",
        &[js.undefined(), listener.clone(), signal.clone(), reject.clone()],
    )?;
    js.set(&listener, "abort", &abort)?;
    js.listen(signal, &abort)?;
    let reaction = |settle| {
        let callback = js.function5(move |[signal, abort, settle, value, _]| {
            js.unlisten(&signal, &abort)?;
            js.invoke(&settle, &js.undefined(), &[value])
        })?;
        js.call(
            &callback,
            "bind",
            &[js.undefined(), signal.clone(), abort.clone(), settle],
        )
    };
    js.call(&pending, "then", &[reaction(resolve)?, reaction(reject)?])?;
    // The JS async helper used to adopt the raced promise before exposing it.
    promise(js, |scope| async move { scope.wait_result(Ok(result)).await })
}

fn reason<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) {
        js.new_instance("Error", &[js.string("managed worker aborted")])
    } else {
        Ok(reason)
    }
}

pub(super) fn optional_deadline<J: Js>(js: J, timeout: J::Value) -> JsResult<J> {
    if js.is_undefined(&timeout) {
        return Ok(timeout);
    }
    js.call(&js.global_value("AbortSignal")?, "timeout", &[timeout])
}
