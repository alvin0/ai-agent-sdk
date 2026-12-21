use super::{Deferred, Js, JsResult, settle};

pub(in crate::js_glue) fn race_abort<J: Js>(
    js: J,
    previous: &J::Value,
    signal: J::Value,
    fallback: &'static str,
) -> JsResult<J> {
    race_abort_discard(js, previous, signal, (fallback, js.undefined()))
}

pub(in crate::js_glue) fn race_abort_discard<J: Js>(
    js: J,
    previous: &J::Value,
    signal: J::Value,
    (fallback, discard): (&'static str, J::Value),
) -> JsResult<J> {
    if js.is_undefined(&signal) {
        return Ok(previous.clone());
    }
    if js.equal(&js.get_static(&signal, "aborted")?, &js.boolean(true)) {
        if !js.is_undefined(&discard) {
            js.call(previous, "then", &[discard, js.function(move |_| Ok(js.undefined()))?])?;
        }
        return abort_reason(js, &signal, fallback);
    }
    let deferred = Deferred::new(js)?;
    let state = js.record_static(&[
        ("signal", signal.clone()),
        ("resolve", deferred.resolve),
        ("reject", deferred.reject),
    ])?;
    let owns_late_value = !js.is_undefined(&discard);
    if owns_late_value {
        js.set(&state, "discard", &discard)?;
    }
    // The state must stay visible to the JS collector: the listener points
    // back to it. Share one native callback across both reactions and abort.
    let finish = js.function(move |[state, branch, value]| {
        let outcome = if js.is_undefined(&branch) {
            Outcome::Abort
        } else if js.truthy(&branch) {
            Outcome::Resolve
        } else {
            Outcome::Reject
        };
        finish_race(js, &state, (outcome, fallback, owns_late_value), value)
    })?;
    let reaction = |branch| js.call_static(&finish, "bind", &[js.undefined(), state.clone(), branch]);
    let listener = reaction(js.undefined())?;
    js.set_static(&state, "listener", &listener)?;
    if let Err(error) = js.listen(&signal, &listener).and_then(|()| {
        js.call(
            previous,
            "then",
            &[reaction(js.boolean(true))?, reaction(js.boolean(false))?],
        )
    }) {
        let _ = js.unlisten(&signal, &listener);
        return Err(error);
    }
    Ok(deferred.promise)
}

#[derive(Clone, Copy)]
enum Outcome {
    Resolve,
    Reject,
    Abort,
}

fn finish_race<J: Js>(
    js: J,
    state: &J::Value,
    (outcome, fallback, owns_late_value): (Outcome, &str, bool),
    value: J::Value,
) -> JsResult<J> {
    let listener = js.get_static(state, "listener")?;
    if js.is_undefined(&listener) {
        if owns_late_value && matches!(outcome, Outcome::Resolve) {
            return js.opt_call(state, "discard", &[value]);
        }
        return Ok(js.undefined());
    }
    if owns_late_value && !matches!(outcome, Outcome::Abort) {
        js.set(state, "discard", &js.undefined())?;
    }
    let signal = js.get_static(state, "signal")?;
    let resolve = js.get_static(state, "resolve")?;
    let reject = js.get_static(state, "reject")?;
    for field in ["listener", "signal", "resolve", "reject"] {
        js.set(state, field, &js.undefined())?;
    }
    let result = js.unlisten(&signal, &listener).and_then(|()| match outcome {
        Outcome::Resolve => Ok(value),
        Outcome::Reject => Err(js.throw(value)),
        Outcome::Abort => abort_reason(js, &signal, fallback),
    });
    settle(js, &resolve, &reject, result);
    Ok(js.undefined())
}

fn abort_reason<J: Js>(js: J, signal: &J::Value, fallback: &str) -> JsResult<J> {
    let reason = js.get_static(signal, "reason")?;
    if js.nullish(&reason) {
        Err(js.error("Error", fallback))
    } else {
        Err(js.throw(reason))
    }
}
