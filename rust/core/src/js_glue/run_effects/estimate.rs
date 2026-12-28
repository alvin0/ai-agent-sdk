//! The estimator is called synchronously. Install a deadline only for a
//! promise-like result. Attach settlement even after an inline cancellation.
use super::{Js, JsResult, Type, receipts};
use crate::js_glue::{callback::bind_callback, promise::Deferred};

fn settle<J: Js>(js: J, state: J::Value, kind: &'static str, value: J::Value) -> JsResult<J> {
    receipts::usage(js, &js.array(&[js.undefined(), state, js.string(kind), value])?)
}
fn close<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let local = js.get_static(state, "controller")?;
    js.call_static(&js.get_static(state, "scope")?, "dispose", &[])?;
    if !js.truthy(&js.get_static(&js.get_static(&local, "signal")?, "aborted")?) {
        let reason = js.new_instance("Error", &[js.string("usage estimation scope closed")])?;
        js.call_static(&local, "abort", &[reason])?;
    }
    Ok(js.undefined())
}
fn watch<J: Js>(js: J, state: &J::Value, pending: J::Value, ms: J::Value) -> JsResult<J> {
    let deadline = bind_callback(js, &js.get_static(state, "controller")?, move |[controller, _, _]| {
        let reason = js.new_instance("Error", &[js.string("usage estimation deadline exceeded")])?;
        js.call_static(&controller, "abort", &[reason])
    })?;
    let timer = js.invoke(&js.global_value("setTimeout")?, &js.undefined(), &[deadline, ms])?;
    js.set_static(state, "timer", &timer)?;
    let abort = Deferred::new(js)?;
    js.set_static(state, "resolve", &abort.resolve)?;
    let listener = bind_callback(js, state, move |[state, _, _]| {
        let value = settle(js, state.clone(), "aborted", js.undefined())?;
        js.call_static(&state, "resolve", &[value])
    })?;
    let signal = js.get_static(state, "signal")?;
    js.call_static(
        &signal,
        "addEventListener",
        &[
            js.string("abort"),
            listener.clone(),
            js.record_static(&[("once", js.boolean(true))])?,
        ],
    )?;
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        js.invoke(&listener, &js.undefined(), &[])?;
    }
    js.set_static(state, "listener", &listener)?;
    let promise = js.global_value("Promise")?;
    let task = js.call_static(&promise, "resolve", &[pending])?;
    let accept = bind_callback(js, state, move |[s, v, _]| settle(js, s, "value", v))?;
    let reject = bind_callback(js, state, move |[s, v, _]| settle(js, s, "rejected", v))?;
    let projected = js.call_static(&task, "then", &[accept, reject])?;
    let race = js.call_static(&promise, "race", &[js.array(&[abort.promise, projected])?])?;
    let cleanup = bind_callback(js, state, move |[s, _, _]| {
        js.invoke(
            &js.global_value("clearTimeout")?,
            &js.undefined(),
            &[js.get_static(&s, "timer")?],
        )?;
        js.call_static(
            &js.get_static(&s, "signal")?,
            "removeEventListener",
            &[js.string("abort"), js.get_static(&s, "listener")?],
        )?;
        close(js, &s)
    })?;
    js.call_static(&race, "finally", &[cleanup])
}

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |key| js.get_static(args, key);
    let estimator = at("1")?;
    let report = js.get_static(&at("2")?, "report")?;
    let ms = js.get_static(&at("2")?, "milliseconds")?;
    let request = at("3")?;
    let parent = at("4")?;
    let ports = at("5")?;
    js.call_static(&ports, "deepFreeze", std::slice::from_ref(&report))?;
    let controller = js.new_instance("AbortController", &[])?;
    let scope = js.call_static(&ports, "runAbortScope", &[controller.clone(), parent.clone()])?;
    let mut signal = js.get_static(&scope, "signal")?;
    let other = js.get_static(&request, "signal")?;
    if !js.is_undefined(&other) {
        signal = js.call_static(
            &js.global_value("AbortSignal")?,
            "any",
            &[js.array(&[signal, other.clone()])?],
        )?;
    }
    let state = js.record_static(&[
        ("requestSignal", other),
        ("signal", signal.clone()),
        ("controller", controller),
        ("scope", scope),
        ("parent", parent),
        ("report", report.clone()),
        ("messageOf", js.get_static(&ports, "messageOf")?),
        ("errorCodeOf", js.get_static(&ports, "errorCodeOf")?),
    ])?;
    let invoked = (|| {
        js.call_static(&signal, "throwIfAborted", &[])?;
        let mut fields = vec![("signal", signal), ("request", request), ("report", report.clone())];
        for key in ["runId", "modelCallId", "provider", "model"] {
            fields.push((key, js.get_static(&report, key)?));
        }
        let value = super::live::invoke(
            js,
            (&js.get_static(&ports, "performWire")?, &estimator),
            "estimate",
            &[js.record_static(&fields)?],
        )?;
        if js.type_of(&value) == Type::Object
            && js.has(&value, "then")?
            && js.type_of(&js.get_static(&value, "then")?) == Type::Function
        {
            return watch(js, &state, value, ms).map(|p| (true, p));
        }
        Ok((false, value))
    })();
    let result = match invoked {
        Ok((true, p)) => return Ok(p),
        Ok((false, value)) => settle(js, state.clone(), "value", value),
        Err(error) => settle(js, state.clone(), "threw-sync", js.caught(error)?),
    };
    close(js, &state)?;
    result
}

pub(super) fn estimate<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let policy = js.opt_get_static(&at("1")?, "usagePolicy")?;
    let estimator = js.opt_get_static(&policy, "estimator")?;
    let request = js.get_static(&at("2")?, "lastRequest")?;
    if js.is_undefined(&estimator) || js.is_undefined(&request) {
        return Err(js.error("Error", "Missing usage estimator or model request capability"));
    }
    start(
        js,
        &js.array(&[js.undefined(), estimator, at("3")?, request, at("4")?, at("5")?])?,
    )
}
