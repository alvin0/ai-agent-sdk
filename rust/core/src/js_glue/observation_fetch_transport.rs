//! The Fetch observation exporter's transport: a timeout-or-caller signal, signal races, abortable
//! delays, body cancellation and the bounded acknowledgment read.

use std::cmp::Ordering;

use super::{
    Js, JsResult, Type,
    callback::callback_with,
    promise::{Deferred, Scope, promise},
};

const ABORTED: &str = "observation export aborted";

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: J::Value) -> JsResult<J> {
    let at = |index: &'static str| js.get_static(inputs, index);
    match action {
        "combinedSignal" => combined_signal(js, at("0")?, &at("1")?),
        "raceAbort" => race_abort(js, at("0")?, at("1")?),
        "abortableDelay" => {
            let (milliseconds, signal) = (at("0")?, at("1")?);
            promise(js, move |scope| async move {
                scope.wait_result(delay(js, &milliseconds, signal)).await
            })
        }
        "cancelBody" => cancel_body(js, &hooks, at("0")?),
        "boundedText" => bounded_text(js, hooks, [at("0")?, at("1")?, at("2")?]),
        _ => Err(js.error("TypeError", "Unknown Fetch observation operation")),
    }
}

/// `signal.reason ?? fallback()`.
fn reason<J: Js>(js: J, signal: &J::Value, fallback: impl FnOnce() -> JsResult<J>) -> JsResult<J> {
    let reason = js.get(signal, "reason")?;
    if js.nullish(&reason) { fallback() } else { Ok(reason) }
}

fn ignore<J: Js>(js: J) -> JsResult<J> {
    js.function(move |[_, _, _]| Ok(js.undefined()))
}

/// `combinedSignal(external, timeoutMs)`: aborts on the timeout or the caller's signal.
fn combined_signal<J: Js>(js: J, external: J::Value, timeout: &J::Value) -> JsResult<J> {
    let controller = js.new_instance("AbortController", &[])?;
    let expire = callback_with(js, &controller, |js, controller, _| {
        let error = js.new_instance(
            "DOMException",
            &[js.string("observation request timed out"), js.string("TimeoutError")],
        )?;
        js.call(&controller, "abort", &[error])
    })?;
    let timer = js.global_call("setTimeout", &[expire, timeout.clone()])?;
    let state = js.record(&[("controller", controller.clone()), ("external", external.clone())])?;
    let abort = callback_with(js, &state, |js, state, _| {
        let external = js.get(&state, "external")?;
        let reason = reason(js, &external, || {
            js.new_instance("DOMException", &[js.string(ABORTED), js.string("AbortError")])
        })?;
        js.call(&js.get(&state, "controller")?, "abort", &[reason])
    })?;
    if js.truthy(&js.get(&external, "aborted")?) {
        js.invoke(&abort, &js.undefined(), &[])?;
    } else {
        add_listener(js, &external, &abort)?;
    }
    js.set(&state, "timer", &timer)?;
    js.set(&state, "abort", &abort)?;
    let clear = callback_with(js, &state, |js, state, _| {
        js.global_call("clearTimeout", &[js.get(&state, "timer")?])?;
        let external = js.get(&state, "external")?;
        js.call(
            &external,
            "removeEventListener",
            &[js.string("abort"), js.get(&state, "abort")?],
        )
    })?;
    js.record(&[("signal", js.get(&controller, "signal")?), ("clear", clear)])
}

fn add_listener<J: Js>(js: J, signal: &J::Value, callback: &J::Value) -> JsResult<J> {
    let once = js.record(&[("once", js.boolean(true))])?;
    js.call(
        signal,
        "addEventListener",
        &[js.string("abort"), callback.clone(), once],
    )
}

fn aborted_error<J: Js>(js: J, signal: &J::Value) -> JsResult<J> {
    reason(js, signal, || js.new_instance("Error", &[js.string(ABORTED)]))
}

/// `raceAbort(pending, signal)`: settles with `pending` unless the signal aborts first.
pub(super) fn race_abort<J: Js>(js: J, pending: J::Value, signal: J::Value) -> JsResult<J> {
    if js.truthy(&js.get(&signal, "aborted")?) {
        return js.call(&js.global_value("Promise")?, "reject", &[aborted_error(js, &signal)?]);
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let state = js.record(&[("signal", signal.clone()), ("reject", reject.clone())])?;
    let abort = callback_with(js, &state, |js, state, _| {
        let signal = js.get(&state, "signal")?;
        js.call(
            &signal,
            "removeEventListener",
            &[js.string("abort"), js.get(&state, "abort")?],
        )?;
        js.invoke(
            &js.get(&state, "reject")?,
            &js.undefined(),
            &[aborted_error(js, &signal)?],
        )
    })?;
    js.set(&state, "abort", &abort)?;
    add_listener(js, &signal, &abort)?;
    let settle = |callback: J::Value| {
        let target = js.record(&[("state", state.clone()), ("callback", callback)])?;
        callback_with(js, &target, |js, target, args| {
            let state = js.get(&target, "state")?;
            js.call(
                &js.get(&state, "signal")?,
                "removeEventListener",
                &[js.string("abort"), js.get(&state, "abort")?],
            )?;
            let value = args.first().cloned().unwrap_or_else(|| js.undefined());
            js.invoke(&js.get(&target, "callback")?, &js.undefined(), &[value])
        })
    };
    js.call(&pending, "then", &[settle(resolve)?, settle(reject)?])?;
    Ok(promise)
}

/// `abortableDelay(milliseconds, signal)`: a non-positive delay resolves at once.
pub(super) fn delay<J: Js>(js: J, milliseconds: &J::Value, signal: J::Value) -> JsResult<J> {
    let number = js.numeric(&js.global_call("Number", std::slice::from_ref(milliseconds))?);
    if number.is_some_and(|value| matches!(value.partial_cmp(&0.0), Some(Ordering::Less | Ordering::Equal))) {
        return Ok(js.undefined());
    }
    let Deferred {
        promise,
        resolve,
        reject,
    } = Deferred::new(js)?;
    let state = js.record(&[("signal", signal.clone()), ("resolve", resolve), ("reject", reject)])?;
    let settle = |aborted: bool| {
        callback_with(js, &state, move |js, state, _| {
            js.global_call("clearTimeout", &[js.get(&state, "timer")?])?;
            let signal = js.get(&state, "signal")?;
            js.call(
                &signal,
                "removeEventListener",
                &[js.string("abort"), js.get(&state, "abort")?],
            )?;
            if aborted {
                js.invoke(
                    &js.get(&state, "reject")?,
                    &js.undefined(),
                    &[aborted_error(js, &signal)?],
                )
            } else {
                js.invoke(&js.get(&state, "resolve")?, &js.undefined(), &[])
            }
        })
    };
    let (done, abort) = (settle(false)?, settle(true)?);
    js.set(&state, "abort", &abort)?;
    js.set(
        &state,
        "timer",
        &js.global_call("setTimeout", &[done, milliseconds.clone()])?,
    )?;
    if js.truthy(&js.get(&signal, "aborted")?) {
        js.invoke(&abort, &js.undefined(), &[])?;
    } else {
        add_listener(js, &signal, &abort)?;
    }
    Ok(promise)
}

/// `pending.catch(() => undefined)` settled within one second.
fn settle_quietly<J: Js>(js: J, hooks: &J::Value, pending: J::Value) -> JsResult<J> {
    let quiet = js.call(&pending, "catch", &[ignore(js)?])?;
    js.invoke(
        &js.get(hooks, "waitForSettlement")?,
        &js.undefined(),
        &[quiet, js.number(1_000.0)],
    )
}

/// `cancelBody(response)`: cancels an unread body, waiting at most one second.
fn cancel_body<J: Js>(js: J, hooks: &J::Value, response: J::Value) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let body = js.get(&response, "body")?;
        if js.type_of(&body) == Type::Null {
            return Ok(js.undefined());
        }
        scope
            .wait_result(settle_quietly(js, &hooks, js.call(&body, "cancel", &[])?))
            .await?;
        Ok(js.undefined())
    })
}

/// `boundedText(response, options, signal)`: the acknowledgment text within its byte and chunk limits.
fn bounded_text<J: Js>(js: J, hooks: J::Value, [response, options, signal]: [J::Value; 3]) -> JsResult<J> {
    promise(js, move |scope| async move {
        let length = js.call(&js.get(&response, "headers")?, "get", &[js.string("content-length")])?;
        let declared = js.global_call("Number", &[length])?;
        let limits = Limits {
            runtime: js.invoke(&js.get(&hooks, "requireRuntime")?, &js.undefined(), &[])?,
            bytes: js.get(&options, "maxAckBytes")?,
            chunks: js.get(&options, "maxAckChunks")?,
        };
        if limits.exceeded(js, declared, 0.0)? {
            scope.wait_result(cancel_body(js, &hooks, response)).await?;
            return Err(js.error("RangeError", "observation acknowledgment exceeds its byte limit"));
        }
        let body = js.get(&response, "body")?;
        if js.type_of(&body) == Type::Null {
            return Ok(js.string(""));
        }
        let reader = js.call(&body, "getReader", &[])?;
        let outcome = read_all(js, &scope, (&reader, &signal), &limits).await;
        if outcome.is_err() {
            scope
                .wait_result(settle_quietly(js, &hooks, js.call(&reader, "cancel", &[])?))
                .await?;
        }
        js.call(&reader, "releaseLock", &[])?;
        outcome
    })
}

struct Limits<J: Js> {
    runtime: J::Value,
    bytes: J::Value,
    chunks: J::Value,
}

impl<J: Js> Limits<J> {
    fn exceeded(&self, js: J, bytes: J::Value, chunks: f64) -> JsResult<J, bool> {
        let facts = js.record(&[
            ("bytes", bytes),
            ("chunks", js.number(chunks)),
            ("maxAckBytes", self.bytes.clone()),
            ("maxAckChunks", self.chunks.clone()),
        ])?;
        Ok(js.truthy(&js.call(&self.runtime, "policy", &[js.string("fetch.limit"), facts])?))
    }
}

async fn read_all<J: Js>(
    js: J,
    scope: &Scope<J>,
    (reader, signal): (&J::Value, &J::Value),
    limits: &Limits<J>,
) -> JsResult<J> {
    let decoder = js.new_instance("TextDecoder", &[])?;
    let streaming = js.record(&[("stream", js.boolean(true))])?;
    let mut output = String::new();
    let (mut bytes, mut chunks) = (0.0, 0.0);
    loop {
        let next = scope
            .wait_result(race_abort(js, js.call(reader, "read", &[])?, signal.clone()))
            .await?;
        if js.truthy(&js.get(&next, "done")?) {
            output.push_str(&js.text(&js.call(&decoder, "decode", &[])?).unwrap_or_default());
            return Ok(js.string(&output));
        }
        let value = js.get(&next, "value")?;
        if js.is_undefined(&value) {
            continue;
        }
        bytes += js.numeric(&js.get(&value, "byteLength")?).unwrap_or(f64::NAN);
        chunks += 1.0;
        if limits.exceeded(js, js.number(bytes), chunks)? {
            return Err(js.error("RangeError", "observation acknowledgment exceeds its resource limit"));
        }
        output.push_str(
            &js.text(&js.call(&decoder, "decode", &[value, streaming.clone()])?)
                .unwrap_or_default(),
        );
    }
}
