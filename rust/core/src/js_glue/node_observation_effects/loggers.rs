//! Exact-wire diagnostics: one exclusive file per provider segment and day, appended in order
//! behind a single tail; shutdown drains, syncs and closes every file. The request logger and the
//! fan-out combinator sit on top.

use super::super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use super::{arg, hook};

/// `options.now?.() ?? new Date()`, borrowed as the journal clock.
fn timestamp<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let options = js.get(state, "options")?;
    let read = callback_with(js, &options, |js, options, _| {
        let now = js.opt_call(&options, "now", &[])?;
        if js.nullish(&now) {
            js.new_instance("Date", &[])
        } else {
            Ok(now)
        }
    })?;
    let runtime = js.get(state, "runtime")?;
    js.call(
        &js.call(&runtime, "borrow", &[js.string("journalClock"), read])?,
        "toISOString",
        &[],
    )
}

/// `createDiagnosticWireLogger(options)`.
pub(super) fn wire<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let full = !js.nullish(&options) && js.equal(&js.get(&options, "content")?, &js.string("full"));
    if !full || !js.equal(&js.get(&options, "allowWireBodies")?, &js.boolean(true)) {
        return Err(js.error(
            "TypeError",
            "wire diagnostics require content: 'full' and allowWireBodies: true",
        ));
    }
    let runtime = hook(js, hooks, "requireRuntime", &[])?;
    let root = hook(js, hooks, "resolve", &[js.get(&options, "rootDir")?])?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("options", options),
        ("runtime", runtime),
        ("root", root),
        ("handles", js.new_instance("Map", &[])?),
        ("tail", js.call(&js.global_value("Promise")?, "resolve", &[])?),
        ("closed", js.boolean(false)),
    ])?;
    let logger = callback_with(js, &state, |js, state, args| log(js, state, arg(js, args, 0)))?;
    let shutdown = callback_with(js, &state, |js, state, _| {
        promise(js, move |scope| async move { shutdown(js, &scope, &state).await })
    })?;
    js.set(&logger, "shutdown", &shutdown)?;
    Ok(logger)
}

fn log<J: Js>(js: J, state: J::Value, record: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        if js.truthy(&js.get(&state, "closed")?) {
            return Err(js.error("TypeError", "wire diagnostic logger is closed"));
        }
        let context = js.record(&[("state", state.clone()), ("record", record)])?;
        let step = callback_with(js, &context, |js, context, _| {
            promise(js, move |scope| async move { write(js, &scope, &context).await })
        })?;
        let pending = js.call(&js.get(&state, "tail")?, "then", &[step])?;
        let ignore = js.function(move |[_, _, _]| Ok(js.undefined()))?;
        js.set(&state, "tail", &js.call(&pending, "catch", &[ignore])?)?;
        scope.wait_result(Ok(pending)).await?;
        Ok(js.undefined())
    })
}

async fn write<J: Js>(js: J, scope: &Scope<J>, context: &J::Value) -> JsResult<J> {
    let state = js.get(context, "state")?;
    let record = js.get(context, "record")?;
    let handle = scope
        .wait_result(handle_for(js, &state, js.get(&record, "provider")?))
        .await?;
    let writer = js.get(&handle, "writeFile")?;
    let line = js.object()?;
    js.spread(&line, record)?;
    js.set(&line, "timestamp", &timestamp(js, &state)?)?;
    let json = js.global_call("String", &[js.call(&js.global_value("JSON")?, "stringify", &[line])?])?;
    let text = js.call(&json, "concat", &[js.string("\n")])?;
    scope
        .wait_result(js.invoke(&writer, &handle, &[text, js.string("utf8")]))
        .await?;
    Ok(js.undefined())
}

/// The provider segment's file, opened once under `root/segment/wire`.
fn handle_for<J: Js>(js: J, state: &J::Value, provider: J::Value) -> JsResult<J> {
    let runtime = js.get(state, "runtime")?;
    let segment = js.call(&runtime, "policy", &[js.string("journal.segment"), provider])?;
    let handles = js.get(state, "handles")?;
    let existing = js.call(&handles, "get", std::slice::from_ref(&segment))?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let opening = {
        let (state, segment) = (state.clone(), segment.clone());
        promise(js, move |scope| async move {
            let hooks = js.get(&state, "hooks")?;
            let directory = hook(
                js,
                &hooks,
                "join",
                &[js.get(&state, "root")?, segment, js.string("wire")],
            )?;
            let root = scope
                .wait_result(hook(js, &hooks, "ensureSafeRoot", &[directory]))
                .await?;
            let day = js.call(&timestamp(js, &state)?, "slice", &[js.number(0.0), js.number(10.0)])?;
            let pid = js.global_call("String", &[js.get(&js.global_value("process")?, "pid")?])?;
            let nonce = js.call(
                &hook(js, &hooks, "randomBytes", &[js.number(8.0)])?,
                "toString",
                &[js.string("hex")],
            )?;
            let name = js.call(
                &js.global_call("String", &[day])?,
                "concat",
                &[js.string("-"), pid, js.string("-"), nonce, js.string(".wire.jsonl")],
            )?;
            scope
                .wait_result(hook(js, &hooks, "openExclusiveFile", &[root, name]))
                .await
        })?
    };
    js.call(&handles, "set", &[segment, opening.clone()])?;
    Ok(opening)
}

async fn shutdown<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    if js.truthy(&js.get(state, "closed")?) {
        return Ok(js.undefined());
    }
    js.set(state, "closed", &js.boolean(true))?;
    scope.wait_result(Ok(js.get(state, "tail")?)).await?;
    let handles = js.get(state, "handles")?;
    let pending = js.call(&js.global_value("Array")?, "from", &[js.call(&handles, "values", &[])?])?;
    let mut closing = Vec::new();
    for entry in js.elements(&pending)? {
        closing.push(promise(js, move |scope| async move {
            let handle = scope.wait_result(Ok(entry)).await?;
            let synced = scope.wait_result(js.call(&handle, "datasync", &[])).await;
            scope.wait_result(js.call(&handle, "close", &[])).await?;
            synced.map(|_| js.undefined())
        })?);
    }
    let results = scope
        .wait_result(js.call(&js.global_value("Promise")?, "allSettled", &[js.array(&closing)?]))
        .await?;
    js.call(&handles, "clear", &[])?;
    for result in js.elements(&results)? {
        if js.equal(&js.get(&result, "status")?, &js.string("rejected")) {
            return Err(js.throw(js.get(&result, "reason")?));
        }
    }
    Ok(js.undefined())
}

/// `createDailyJsonlRequestLogger(options)` over the wire logger.
pub(super) fn request<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let root = js.get(&options, "rootDir")?;
    let root = if js.nullish(&root) {
        js.string(".providers")
    } else {
        root
    };
    let input = js.record(&[
        ("rootDir", root),
        ("content", js.get(&options, "content")?),
        ("allowWireBodies", js.get(&options, "allowWireBodies")?),
    ])?;
    if !js.is_undefined(&js.get(&options, "now")?) {
        js.define(&input, "now", &js.get(&options, "now")?)?;
    }
    let wire = wire(js, hooks, input)?;
    let logger = callback_with(js, &wire, |js, wire, args| {
        let record = arg(js, args, 0);
        promise(js, move |scope| async move {
            scope.wait_result(js.invoke(&wire, &js.undefined(), &[record])).await?;
            Ok(js.undefined())
        })
    })?;
    let shutdown = callback_with(js, &wire, |js, wire, _| js.call(&wire, "shutdown", &[]))?;
    js.set(&logger, "shutdown", &shutdown)?;
    Ok(logger)
}

/// `combineProviderRequestLoggers(...loggers)`: every sink sees every record.
pub(super) fn combine<J: Js>(js: J, hooks: &J::Value, loggers: J::Value) -> JsResult<J> {
    let runtime = hook(js, hooks, "requireRuntime", &[])?;
    let sinks = js.call(
        &js.global_value("Object")?,
        "freeze",
        &[js.call(&js.global_value("Array")?, "from", &[loggers])?],
    )?;
    let state = js.record(&[("runtime", runtime), ("sinks", sinks)])?;
    callback_with(js, &state, |js, state, args| {
        let record = arg(js, args, 0);
        promise(js, move |scope| async move {
            let runtime = js.get(&state, "runtime")?;
            let mut effects = Vec::new();
            for logger in js.elements(&js.get(&state, "sinks")?)? {
                let deliver = deliver(js, logger, record.clone())?;
                effects.push(js.call(&runtime, "effect", &[js.string("requestLogger"), deliver])?);
            }
            scope
                .wait_result(js.call(&js.global_value("Promise")?, "all", &[js.array(&effects)?]))
                .await?;
            Ok(js.undefined())
        })
    })
}

/// One sink's delivery, run as a `requestLogger` effect.
fn deliver<J: Js>(js: J, logger: J::Value, record: J::Value) -> JsResult<J> {
    let target = js.record(&[("logger", logger), ("record", record)])?;
    callback_with(js, &target, |js, target, _| {
        promise(js, move |scope| async move {
            let call = js.invoke(
                &js.get(&target, "logger")?,
                &js.undefined(),
                &[js.get(&target, "record")?],
            );
            scope.wait_result(call).await?;
            Ok(js.undefined())
        })
    })
}
