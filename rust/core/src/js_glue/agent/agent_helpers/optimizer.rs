//! Context optimizer and turn hook helpers: tool-pair balance, optimizer limits, the hook timeout,
//! and running one optional user hook under the turn's signal and cancellation.

use super::super::super::{Js, JsResult, Type, callback::callback_with, promise::promise};
use super::{hook, policy};

pub(super) fn optimizer<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match action {
        "balanced" => balanced(js, hooks, &js.get(args, "1")?),
        "config" => config(js, hooks, js.get(args, "1")?),
        _ => Err(js.error("TypeError", "Unknown context optimizer helper command")),
    }
}

/// Collects tool-call ids and tool-result call ids in message order for Rust to pair.
fn balanced<J: Js>(js: J, hooks: &J::Value, messages: &J::Value) -> JsResult<J> {
    let (mut calls, mut results) = (Vec::new(), Vec::new());
    for message in js.elements(messages)? {
        for block in js.elements(&js.get(&message, "content")?)? {
            let kind = js.get(&block, "type")?;
            if js.equal(&kind, &js.string("tool-call")) {
                calls.push(js.global_call("String", &[js.get(&block, "id")?])?);
            }
            if js.equal(&kind, &js.string("tool-result")) {
                results.push(js.global_call("String", &[js.get(&block, "toolCallId")?])?);
            }
        }
    }
    let input = js.record(&[("calls", js.array(&calls)?), ("results", js.array(&results)?)])?;
    policy(js, hooks, ("optimizerBalanced", input), None)
}

/// Whether a value is absent or a finite number; anything else Rust reports as invalid.
fn finite_or_absent<J: Js>(js: J, value: &J::Value) -> bool {
    js.nullish(value) || (js.type_of(value) == Type::Number && js.numeric(value).is_some_and(f64::is_finite))
}

fn config<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let read = callback_with(js, &options, |js, options, args| {
        let key = args.first().and_then(|key| js.text(key)).unwrap_or_default();
        let value = js.get(&options, &key)?;
        Ok(if finite_or_absent(js, &value) {
            value
        } else {
            js.boolean(false)
        })
    })?;
    let limits = policy(js, hooks, ("optimizerConfig", js.null()), Some(read))?;
    let resolved = js.object()?;
    js.spread(&resolved, limits)?;
    for key in ["store", "archive", "reducer", "log"] {
        js.set(&resolved, key, &js.get(&options, key)?)?;
    }
    Ok(resolved)
}

pub(super) fn turn_hook<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "timeout" => {
            let value = at("1")?;
            let valid = js.is_undefined(&value) || js.equal(&value, &js.string("auto")) || {
                js.type_of(&value) == Type::Number && js.numeric(&value).is_some_and(f64::is_finite)
            };
            let input = if valid { value } else { js.string("invalid") };
            let timeout = policy(js, hooks, ("turnHookTimeout", input), None)?;
            Ok(if js.nullish(&timeout) { js.undefined() } else { timeout })
        }
        "optional" => optional(js, hooks, [at("1")?, at("2")?, at("3")?, at("4")?]),
        _ => Err(js.error("TypeError", "Unknown turn hook helper command")),
    }
}

/// `runOptionalHook(hook, args, options, { signal, name })`.
fn optional<J: Js>(js: J, hooks: &J::Value, [user, args, options, scope]: [J::Value; 4]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |pending| async move {
        let signal = js.get(&scope, "signal")?;
        let name = js.get(&scope, "name")?;
        if js.is_undefined(&user) {
            return Ok(js.undefined());
        }
        let owned = js.new_instance("AbortController", &[])?;
        let signals = js.array(&[signal.clone(), js.get(&owned, "signal")?])?;
        let hook_signal = js.call(&js.global_value("AbortSignal")?, "any", &[signals])?;
        let mut scoped = Vec::new();
        for arg in js.elements(&args)? {
            scoped.push(if js.type_of(&arg) == Type::Object && js.has(&arg, "signal")? {
                let copy = js.object()?;
                js.spread(&copy, arg)?;
                js.set(&copy, "signal", &hook_signal)?;
                copy
            } else {
                arg
            });
        }
        let target = js.record(&[("hook", user), ("args", js.array(&scoped)?)])?;
        let invoke = callback_with(js, &target, |js, target, _| {
            js.invoke(
                &js.get(&target, "hook")?,
                &js.undefined(),
                &js.elements(&js.get(&target, "args")?)?,
            )
        })?;
        let started = js.call(
            &js.call(&js.global_value("Promise")?, "resolve", &[])?,
            "then",
            &[invoke],
        )?;
        let cancel = callback_with(js, &owned, |js, owned, args| {
            js.call(
                &owned,
                "abort",
                &[args.first().cloned().unwrap_or_else(|| js.undefined())],
            )
        })?;
        let control = js.record(&[("name", name), ("onCancellation", cancel)])?;
        pending
            .wait_result(hook(js, &hooks, "driveTurnHook", &[started, options, signal, control]))
            .await
    })
}
