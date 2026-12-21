//! provider-http helpers that schedule work: the per-grant credential refresh queue, login
//! ids, operation dispatch, transport streams, query paths and catalog model lookups.

use crate::js_glue::{Js, JsResult, Type, callback::bind_callback, promise::promise};

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "credentialRefresh" => credential_refresh(js, [input("0")?, input("1")?, input("2")?], hooks),
        "loginId" => {
            let digest = bind_callback(js, &input("1")?, move |[token, _, _]| login_digest(js, token))?;
            let callbacks = js.record_static(&[("digest", digest)])?;
            let fields = js.record_static(&[("loginId", input("0")?)])?;
            js.call_static(
                hooks,
                "operation",
                &[js.string("loginId"), callbacks, js.object()?, fields],
            )
        }
        "operation" => {
            let runtime = js.call_static(hooks, "requireProviderHttpRuntime", &[])?;
            let spec = js.record_static(&[("operation", input("0")?)])?;
            js.spread(&spec, input("3")?)?;
            let entries = js.call(&js.global_value("Object")?, "entries", &[input("1")?])?;
            let host = js.record_static(&[("callbacks", js.new_instance("Map", &[entries])?)])?;
            js.call_static(&runtime, "operate", &[spec, host, input("2")?, input("4")?])
        }
        "transportStream" => {
            let state = js.record_static(&[("decode", input("1")?), ("hooks", hooks.clone())])?;
            let open = bind_callback(js, &state, move |[state, session, _]| {
                let decoded = js.invoke(
                    &js.get_object_static(&state, "decode")?,
                    &js.undefined(),
                    std::slice::from_ref(&session),
                )?;
                let hooks = js.get_object_static(&state, "hooks")?;
                js.call_static(
                    &hooks,
                    "withAbortSignal",
                    &[decoded, js.get_static(&session, "signal")?],
                )
            })?;
            js.call_static(hooks, "withTransportSession", &[input("0")?, open])
        }
        "appendQuery" => append_query(js, input("0")?, input("1")?, hooks),
        _ => super::http_surface_data::dispatch(js, action, inputs, hooks),
    }
}

/// Serializes refreshes per grant: each waits for the previous settlement, and the queue entry
/// is dropped once its own refresh settles.
fn credential_refresh<J: Js>(js: J, [key, signal, work]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let tails = js.get_static(hooks, "tails")?;
    let previous = js.call_static(&tails, "get", std::slice::from_ref(&key))?;
    let state = js.record_static(&[("previous", previous), ("signal", signal.clone()), ("work", work)])?;
    let wait = bind_callback(js, &state, move |[state, _, _]| {
        let previous = js.get_object_static(&state, "previous")?;
        if js.is_undefined(&previous) {
            return Ok(previous);
        }
        let settle = js.function(move |_| Ok(js.undefined()))?;
        js.call_static(&previous, "then", &[settle.clone(), settle])
    })?;
    let run = bind_callback(js, &state, move |[state, _, _]| refresh_work(js, state))?;
    let callbacks = js.record_static(&[("wait", wait), ("work", run)])?;
    let started = js.call_static(hooks, "operation", &[js.string("refresh"), callbacks])?;
    let result = bind_callback(js, &state, move |[state, _, _]| js.get_object_static(&state, "result"))?;
    let pending = js.call_static(&started, "then", &[result])?;
    js.call_static(&tails, "set", &[key.clone(), pending.clone()])?;
    let entry = js.record_static(&[("tails", tails), ("key", key), ("pending", pending.clone())])?;
    let cleanup = bind_callback(js, &entry, move |[entry, _, _]| {
        let tails = js.get_static(&entry, "tails")?;
        let key = js.get_static(&entry, "key")?;
        let current = js.call_static(&tails, "get", std::slice::from_ref(&key))?;
        if js.equal(&current, &js.get_static(&entry, "pending")?) {
            js.call_static(&tails, "delete", &[key])?;
        }
        Ok(js.undefined())
    })?;
    js.call_static(&pending, "then", &[cleanup.clone(), cleanup])?;
    js.call_static(hooks, "raceWithSignal", &[pending, signal])
}

fn refresh_work<J: Js>(js: J, state: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        js.call(&js.get_object_static(&state, "signal")?, "throwIfAborted", &[])?;
        let work = js.get_object_static(&state, "work")?;
        let result = scope.wait_result(js.invoke(&work, &js.undefined(), &[])).await?;
        js.set_static(&state, "result", &result)?;
        Ok(js.undefined())
    })
}

fn login_digest<J: Js>(js: J, token: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let bytes = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[token])?;
        let subtle = js.get(&js.global_value("crypto")?, "subtle")?;
        let pending = js.call_static(&subtle, "digest", &[js.string("SHA-256"), bytes]);
        let digest = scope.wait_result(pending).await?;
        let view = js.new_instance("Uint8Array", &[digest])?;
        js.call(&js.global_value("Array")?, "from", &[view])
    })
}

fn append_query<J: Js>(js: J, path: J::Value, query: J::Value, hooks: &J::Value) -> JsResult<J> {
    let resolved = if js.type_of(&query) == Type::Function {
        js.invoke(&query, &js.undefined(), &[])?
    } else {
        query
    };
    let params = js.new_instance("URLSearchParams", &[resolved])?;
    let pairs = js.call(&js.global_value("Array")?, "from", &[params])?;
    let path = js.text(&path).unwrap_or_default();
    let facts = js.array(&[js.boolean(path.contains('?')), pairs])?;
    let suffix = js.call_static(hooks, "policy", &[js.string("appendQuery"), facts])?;
    Ok(js.string(&format!("{path}{}", js.text(&suffix).unwrap_or_default())))
}
