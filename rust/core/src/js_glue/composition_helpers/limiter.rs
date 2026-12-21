//! Embedding batch concurrency: Rust schedules the batches while this host reads the caller's
//! iterator, hands each batch to the runner and closes the iterator.

use super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Deferred, promise},
};
use super::{hook, policy};

const CALLBACKS: [&str; 5] = ["aborted", "next", "claim", "run", "close"];

/// `runBatchHost(source, run, options)`.
pub(super) fn run_batch<J: Js>(js: J, hooks: &J::Value, [source, run, options]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let limit = hook(
            js,
            &hooks,
            "resolveEmbeddingConcurrency",
            &[js.opt_get(&options, "concurrency")?],
        )?;
        let iterator = open(js, &hooks, &source)?;
        let Deferred {
            promise: early, reject, ..
        } = Deferred::new(js)?;
        let state = js.record(&[
            ("iterator", iterator),
            ("signal", js.opt_get(&options, "signal")?),
            ("run", run),
            ("rejectEarly", reject),
            ("read", js.new_instance("Map", &[])?),
            ("batches", js.new_instance("Map", &[])?),
        ])?;
        let mut entries = Vec::with_capacity(CALLBACKS.len());
        for name in CALLBACKS {
            let bound = js.record(&[("state", state.clone()), ("name", js.string(name))])?;
            let callback = callback_with(js, &bound, |js, bound, args| {
                let name = js.text(&js.get(&bound, "name")?).unwrap_or_default();
                let value = args.first().cloned().unwrap_or_else(|| js.undefined());
                callback(js, &js.get(&bound, "state")?, &name, value)
            })?;
            entries.push(js.array(&[js.string(name), callback])?);
        }
        let callbacks = js.new_instance("Map", &[js.array(&entries)?])?;
        let host = hook(js, &hooks, "createRustHost", &[js.record(&[("callbacks", callbacks)])?])?;
        let bounded = js.call(&js.global_value("Math")?, "min", &[limit, js.number(4_294_967_295.0)])?;
        let input = js.record(&[("operation", js.string("limit")), ("limit", bounded)])?;
        let json = js.call(&js.global_value("JSON")?, "stringify", &[input])?;
        let runtime = hook(js, &hooks, "requireEmbeddingRuntime", &[])?;
        let task = js.call(&runtime, "embeddingCall", &[json, js.get(&host, "sync")?])?;
        let pending = hook(js, &hooks, "runRustTask", &[task, host])?;
        let race = js.call(&js.global_value("Promise")?, "race", &[js.array(&[pending, early])?])?;
        scope.wait_result(Ok(race)).await
    })
}

/// The source's async iterator when it has one, else its sync iterator.
fn open<J: Js>(js: J, hooks: &J::Value, source: &J::Value) -> JsResult<J> {
    let state = js.record(&[("source", source.clone())])?;
    let effect = callback_with(js, &state, |js, state, args| {
        let kind = args.first().cloned().unwrap_or_else(|| js.undefined());
        let name = if js.equal(&kind, &js.string("async")) {
            "asyncIterator"
        } else {
            "iterator"
        };
        let key = js.get(&js.global_value("Symbol")?, name)?;
        let source = js.get(&state, "source")?;
        let target = if js.nullish(&source) {
            source
        } else {
            js.global_call("Object", &[source])?
        };
        let method = js.call(&js.global_value("Reflect")?, "get", &[target, key])?;
        js.set(&state, "method", &method)?;
        Ok(js.boolean(js.type_of(&method) == super::super::Type::Function))
    })?;
    policy(
        js,
        hooks,
        ("embeddingIterator", js.null()),
        (effect, Some(js.get(hooks, "embeddingFault")?)),
    )?;
    js.invoke(&js.get(&state, "method")?, source, &[])
}

fn callback<J: Js>(js: J, state: &J::Value, name: &str, value: J::Value) -> JsResult<J> {
    let iterator = js.get(state, "iterator")?;
    let (read, batches) = (js.get(state, "read")?, js.get(state, "batches")?);
    match name {
        "aborted" => match js.opt_get(&js.get(state, "signal")?, "aborted") {
            Ok(aborted) => Ok(js.boolean(js.equal(&aborted, &js.boolean(true)))),
            Err(error) if js.truthy(&value) => {
                js.invoke(&js.get(state, "rejectEarly")?, &js.undefined(), &[js.caught(error)?])?;
                Ok(js.null())
            }
            Err(error) => Err(error),
        },
        "next" => promise(js, move |scope| async move {
            let result = scope.wait_result(js.call(&iterator, "next", &[])).await?;
            js.call(&read, "set", &[value, result])?;
            Ok(js.undefined())
        }),
        "claim" => {
            let item = js.call(&read, "get", std::slice::from_ref(&value))?;
            js.call(&read, "delete", std::slice::from_ref(&value))?;
            if js.equal(&js.get(&item, "done")?, &js.boolean(true)) {
                return Ok(js.boolean(true));
            }
            js.call(&batches, "set", &[value, js.get(&item, "value")?])?;
            Ok(js.boolean(false))
        }
        "run" => {
            let (ticket, ordinal) = (js.get(&value, "0")?, js.get(&value, "1")?);
            let batch = js.call(&batches, "get", std::slice::from_ref(&ticket))?;
            js.call(&batches, "delete", &[ticket])?;
            js.invoke(&js.get(state, "run")?, &js.undefined(), &[batch, ordinal])
        }
        _ => promise(js, move |scope| async move {
            scope
                .wait_result(js.opt_call(&iterator, "return", &[js.undefined()]))
                .await?;
            Ok(js.undefined())
        }),
    }
}
