//! Tool usage inside one program run, and the program's output facts.

use super::{
    Js, JsResult,
    callback::callback_with,
    promise::{Scope, promise},
};
use std::slice::from_ref;

fn argument<J: Js>(js: J, args: &[J::Value], index: usize) -> J::Value {
    args.get(index).cloned().unwrap_or_else(|| js.undefined())
}

/// Count every call through the port. Granted names get their own row until
/// the usage policy folds the rest into the not-granted and other-granted buckets.
pub(super) fn counted_bridge<J: Js>(js: J, hooks: &J::Value, port: J::Value, catalog: J::Value) -> JsResult<J> {
    let name = js.function(move |[tool, _, _]| js.get(&tool, "name"))?;
    let names = js.call(&catalog, "map", &[name])?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("port", port),
        ("granted", js.new_instance("Set", &[names])?),
        ("named", js.new_instance("Set", &[])?),
        ("counts", js.new_instance("Map", &[])?),
        ("denied", js.global_call("Symbol", &[js.string("not-granted")])?),
        ("overflow", js.global_call("Symbol", &[js.string("other-granted")])?),
    ])?;
    let load = callback_with(js, &state, |js, state, args| {
        js.call(&js.get(&state, "port")?, "load", &[argument(js, args, 0)])
    })?;
    let call = callback_with(js, &state, |js, state, args| {
        let input = [argument(js, args, 0), argument(js, args, 1), argument(js, args, 2)];
        promise(js, |scope| async move { counted_call(js, &scope, &state, input).await })
    })?;
    let bridge = js.record(&[("load", load), ("call", call)])?;
    js.record(&[("bridge", bridge), ("counts", js.get(&state, "counts")?)])
}

async fn counted_call<J: Js>(
    js: J,
    scope: &Scope<J>,
    state: &J::Value,
    [name, args, options]: [J::Value; 3],
) -> JsResult<J> {
    let count = record_call(js, state, &name)?;
    let port = js.get(state, "port")?;
    let outcome = scope
        .wait_result(js.call(&port, "call", &[name, args, options]))
        .await
        .and_then(|result| {
            if !js.truthy(&js.get(&result, "ok")?) {
                bump(js, &count, "failed")?;
            }
            Ok(result)
        });
    if outcome.is_err() {
        bump(js, &count, "failed")?;
    }
    outcome
}

fn record_call<J: Js>(js: J, state: &J::Value, name: &J::Value) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let granted = js.truthy(&js.call(&js.get(state, "granted")?, "has", from_ref(name))?);
    let named = js.get(state, "named")?;
    let seen = js.call(&js.global_value("Array")?, "from", from_ref(&named))?;
    let candidate = if granted { name.clone() } else { js.null() };
    let row = js.call(&hooks, "callCodeMode", &[js.string("usage"), candidate, seen])?;
    let own = js.has(&row, "name")?;
    let key = if own {
        js.get(&row, "name")?
    } else if js.equal(&js.get(&row, "bucket")?, &js.string("not-granted")) {
        js.get(state, "denied")?
    } else {
        js.get(state, "overflow")?
    };
    if own {
        js.call(&named, "add", &[js.get(&row, "name")?])?;
    }
    let counts = js.get(state, "counts")?;
    let mut count = js.call(&counts, "get", from_ref(&key))?;
    if js.nullish(&count) {
        count = js.object()?;
        js.spread(&count, row)?;
        js.set(&count, "calls", &js.number(0.0))?;
        js.set(&count, "failed", &js.number(0.0))?;
    }
    js.call(&counts, "set", &[key, count.clone()])?;
    bump(js, &count, "calls")?;
    Ok(count)
}

fn bump<J: Js>(js: J, count: &J::Value, key: &str) -> JsResult<J, ()> {
    let next = js.numeric(&js.get(count, key)?).unwrap_or_default() + 1.0;
    js.set(count, key, &js.number(next))
}

/// The facts the program policy needs: the run's diagnostics and a copy of each usage row.
pub(super) fn program_input<J: Js>(js: J, run: &J::Value, counts: &J::Value, result: &J::Value) -> JsResult<J> {
    let facts = js.record(&[
        ("logs", js.get(run, "logs")?),
        ("logsDropped", js.get(run, "logsDropped")?),
        ("error", js.get(run, "error")?),
    ])?;
    if !js.is_undefined(result) {
        let json = js.call(&js.global_value("JSON")?, "stringify", from_ref(result))?;
        let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[json])?;
        js.define(&facts, "result", &js.boolean(true))?;
        js.define(&facts, "resultBytes", &js.get(&encoded, "length")?)?;
    }
    let copy = js.function(move |[count, _, _]| {
        let row = js.object()?;
        js.spread(&row, count)?;
        Ok(row)
    })?;
    let values = js.call(counts, "values", &[])?;
    let rows = js.call(&js.global_value("Array")?, "from", &[values, copy])?;
    js.record(&[("run", facts), ("toolsUsed", rows)])
}

/// A failed program is still a failed tool call; its diagnostics ride in the message.
pub(super) fn program_failure<J: Js>(js: J, hooks: &J::Value, output: &J::Value) -> JsResult<J> {
    let error = js.get(output, "error")?;
    let diagnostics = js.object()?;
    js.copy_except(&diagnostics, output, &["error"])?;
    let json = js.call(&js.global_value("JSON")?, "stringify", &[diagnostics])?;
    let message = crate::code_mode::contract::diagnostics(
        &js.text(&js.get(&error, "message")?).unwrap_or_default(),
        &js.text(&json).unwrap_or_default(),
    );
    let tool_error = js.get(hooks, "ToolError")?;
    js.call(
        &tool_error,
        "respondToModel",
        &[js.string(&message), js.get(&error, "code")?],
    )
}
