//! Antigravity credential stores, credential resolvers, and OAuth login callbacks.

use super::{antigravity_http::task, values::freeze};
use crate::js_glue::{
    Js, JsResult,
    callback::callback_with,
    promise::{adopt, promise},
};
use crate::provider_antigravity::memory;
use std::slice::from_ref;

pub(super) fn dispatch<J: Js>(js: J, method: &str, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let [first, second, third, fourth] = [
        js.get(args, "0")?,
        js.get(args, "1")?,
        js.get(args, "2")?,
        js.get(args, "3")?,
    ];
    match method {
        "antigravityValidate" => validate(js, &hooks, first),
        "antigravityMemoryStore" => memory_store(js, hooks, first),
        "antigravityResolver" => {
            let state = js.record(&[("hooks", hooks), ("store", first), ("options", second)])?;
            callback_with(js, &state, |js, state, args| {
                let operation = argument(js, args, 0);
                adopt(js, || resolve(js, &state, operation))
            })
        }
        "antigravityAuthorize" => promise(js, |scope| async move {
            let options = or_empty(js, first)?;
            let pending = task(
                js,
                &hooks,
                ("authorize", js.object()?),
                [options, js.object()?, js.undefined()],
            );
            let authorization = scope.wait_result(pending).await?;
            freeze(js, authorization)
        }),
        "antigravityProject" => adopt(js, || {
            let input = js.record(&[("accessToken", first)])?;
            let options = or_empty(js, second)?;
            task(js, &hooks, ("project", input), [options, js.object()?, js.undefined()])
        }),
        "antigravityRevision" => adopt(js, || {
            let callbacks = js.record(&[("read", store_effect(js, &hooks, first, "read")?)])?;
            let options = js.record(&[("signal", second)])?;
            task(
                js,
                &hooks,
                ("revision", js.object()?),
                [options, callbacks, js.undefined()],
            )
        }),
        _ => adopt(js, || login(js, &hooks, [first, second, third, fourth])),
    }
}

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

/// A parameter default applies only to `undefined`, as in JavaScript.
fn or_empty<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    if js.is_undefined(&value) {
        js.object()
    } else {
        Ok(value)
    }
}

fn with_signal<J: Js>(js: J, base: &J::Value, signal: J::Value) -> JsResult<J> {
    let copy = js.object()?;
    js.spread(&copy, base.clone())?;
    js.set(&copy, "signal", &signal)?;
    Ok(copy)
}

fn policy<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    js.call(&js.call(hooks, "rust", &[])?, "policy", &[js.string(operation), input])
}

fn validate<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    policy(js, hooks, "antigravity.validateFile", value.clone())?;
    js.global_call("structuredClone", &[value])
}

fn revision<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    js.get(state, "revision")
}

fn memory_store<J: Js>(js: J, hooks: J::Value, initial: J::Value) -> JsResult<J> {
    let value = if js.is_undefined(&initial) {
        initial
    } else {
        validate(js, &hooks, initial)?
    };
    let state = js.record(&[
        ("value", value),
        ("revision", js.string(memory::INITIAL)),
        ("hooks", hooks.clone()),
    ])?;
    let read = callback_with(js, &state, |js, state, args| {
        let operation = argument(js, args, 0);
        promise(js, |_| async move {
            js.call(&js.get(&operation, "signal")?, "throwIfAborted", &[])?;
            let value = js.get(&state, "value")?;
            if js.is_undefined(&value) {
                return Ok(value);
            }
            let value = js.global_call("structuredClone", &[value])?;
            js.record(&[("value", value), ("revision", revision(js, &state)?)])
        })
    })?;
    let commit = callback_with(js, &state, |js, state, args| {
        let input = argument(js, args, 0);
        let operation = argument(js, args, 1);
        promise(js, |_| async move { commit(js, &state, &input, &operation) })
    })?;
    let definition = js.record(&[
        ("id", js.string(memory::ID)),
        ("label", js.string(memory::LABEL)),
        ("read", read),
        ("commit", commit),
    ])?;
    js.call(&hooks, "defineCredentialStore", &[definition])
}

fn commit<J: Js>(js: J, state: &J::Value, input: &J::Value, operation: &J::Value) -> JsResult<J> {
    js.call(&js.get(operation, "signal")?, "throwIfAborted", &[])?;
    let hooks = js.get(state, "hooks")?;
    let previous = if js.is_undefined(&js.get(state, "value")?) {
        None
    } else {
        js.text(&revision(js, state)?)
    };
    let (value, next) = memory::replace(
        previous.as_deref(),
        |current| {
            let facts = js.record(&[
                ("expectedRevision", js.get(input, "expectedRevision")?),
                ("revision", current.map_or_else(|| js.null(), |value| js.string(value))),
            ])?;
            policy(js, &hooks, "antigravity.revision", facts).map(|_| ())
        },
        || validate(js, &hooks, js.get(input, "value")?),
    )?;
    js.set(state, "value", &value)?;
    js.set(state, "revision", &js.string(&next))?;
    js.record(&[("revision", revision(js, state)?)])
}

fn resolve<J: Js>(js: J, state: &J::Value, operation: J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let options = js.get(state, "options")?;
    let extra = js.get(&options, "signal")?;
    let signal = if js.truthy(&extra) {
        let signals = js.array(&[js.get(&operation, "signal")?, extra])?;
        js.call(&js.global_value("AbortSignal")?, "any", &[signals])?
    } else {
        js.get(&operation, "signal")?
    };
    let frame = js.record(&[("store", js.get(state, "store")?), ("operation", operation)])?;
    let read = callback_with(js, &frame, |js, frame, args| {
        let operation = with_signal(js, &js.get(&frame, "operation")?, argument(js, args, 1))?;
        js.call(&js.get(&frame, "store")?, "read", &[operation])
    })?;
    let commit = callback_with(js, &frame, |js, frame, args| {
        let input = argument(js, args, 0);
        let operation = with_signal(js, &js.get(&frame, "operation")?, argument(js, args, 1))?;
        js.call(&js.get(&frame, "store")?, "commit", &[input, operation])
    })?;
    let data = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options.clone()),
        ("callbacks", js.record(&[("read", read.clone()), ("commit", commit)])?),
    ])?;
    let refresh = callback_with(js, &data, refresh)?;
    let config = with_signal(js, &options, signal)?;
    let callbacks = js.record(&[("read", read), ("refresh", refresh)])?;
    task(
        js,
        &hooks,
        ("credentials", js.object()?),
        [config, callbacks, js.undefined()],
    )
}

/// Refresh once per login across concurrent resolvers, then refresh under the bounded signal.
fn refresh<J: Js>(js: J, data: J::Value, args: &[J::Value]) -> JsResult<J> {
    let snapshot = argument(js, args, 0);
    let bounded = argument(js, args, 1);
    let login = js.global_call("String", &[js.get(&snapshot, "loginId")?])?;
    let key = js.string(&memory::refresh_key(&js.text(&login).unwrap_or_default()));
    let frame = js.record(&[
        ("data", data.clone()),
        ("snapshot", snapshot),
        ("bounded", bounded.clone()),
    ])?;
    let run = callback_with(js, &frame, |js, frame, _| {
        let data = js.get(&frame, "data")?;
        let options = with_signal(js, &js.get(&data, "options")?, js.get(&frame, "bounded")?)?;
        task(
            js,
            &js.get(&data, "hooks")?,
            ("refresh", js.get(&frame, "snapshot")?),
            [options, js.get(&data, "callbacks")?, js.undefined()],
        )
    })?;
    js.call(&js.get(&data, "hooks")?, "withCredentialRefresh", &[key, bounded, run])
}

/// A store method called with the host signal and an inert logger.
fn store_effect<J: Js>(js: J, hooks: &J::Value, store: J::Value, method: &'static str) -> JsResult<J> {
    let frame = js.record(&[("store", store), ("logger", js.get(hooks, "NULL_LOGGER")?)])?;
    callback_with(js, &frame, move |js, frame, args| {
        let operation = js.record(&[("signal", argument(js, args, 1)), ("logger", js.get(&frame, "logger")?)])?;
        let store = js.get(&frame, "store")?;
        if method == "read" {
            js.call(&store, "read", &[operation])
        } else {
            js.call(&store, "commit", &[argument(js, args, 0), operation])
        }
    })
}

fn login<J: Js>(js: J, hooks: &J::Value, [store, authorization, params, options]: [J::Value; 4]) -> JsResult<J> {
    let options = or_empty(js, options)?;
    let signal = js.get(&options, "signal")?;
    if !js.nullish(&signal) {
        js.call(&signal, "throwIfAborted", &[])?;
    }
    let input = js.record(&[
        ("authorization", authorization.clone()),
        ("states", js.call(&params, "getAll", &[js.string("state")])?),
        ("codes", js.call(&params, "getAll", &[js.string("code")])?),
        ("denied", js.call(&params, "has", &[js.string("error")])?),
        ("expectedRevision", js.get(&options, "expectedRevision")?),
    ])?;
    let frame = js.record(&[
        ("consumed", js.get(hooks, "consumed")?),
        ("authorization", authorization),
    ])?;
    let consume = callback_with(js, &frame, |js, frame, _| {
        let consumed = js.get(&frame, "consumed")?;
        let authorization = js.get(&frame, "authorization")?;
        let previous = js.call(&consumed, "has", from_ref(&authorization))?;
        js.call(&consumed, "add", &[authorization])?;
        Ok(previous)
    })?;
    let format = js.function(move |[now, _, _]| {
        let date = js.new_instance("Date", &[now])?;
        js.call(&date, "toISOString", &[])
    })?;
    let callbacks = js.record(&[
        ("consumeAuthorization", consume),
        ("formatDate", format),
        ("read", store_effect(js, hooks, store.clone(), "read")?),
        ("commit", store_effect(js, hooks, store, "commit")?),
    ])?;
    task(js, hooks, ("login", input), [options, callbacks, js.undefined()])
}
