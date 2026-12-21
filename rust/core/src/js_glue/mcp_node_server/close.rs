//! The reported stdio server close: Rust bounds the upstream close and the transport drain by the
//! close timeout; the report and its error are frozen, and every call shares the first close.

use super::super::{Js, JsResult, callback::callback_with, promise::promise};
use super::{arg, hook};

const CALLBACKS: [&str; 3] = ["node.mcp.start_close", "node.mcp.wait_close", "node.mcp.unsettled"];

/// `createReportedServerClose(handle, transport, closeTimeoutMs, logger)`.
pub(super) fn reported<J: Js>(
    js: J,
    hooks: &J::Value,
    [handle, transport, timeout, logger]: [J::Value; 4],
) -> JsResult<J> {
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("handle", handle),
        ("transport", transport),
        ("timeoutMs", timeout),
        ("logger", logger),
    ])?;
    callback_with(js, &state, |js, state, args| {
        let task = js.get(&state, "task")?;
        if !js.is_undefined(&task) {
            return Ok(task);
        }
        let signal = js.opt_get(&arg(js, args, 0), "signal")?;
        let task = perform(js, state.clone(), signal)?;
        js.set(&state, "task", &task)?;
        Ok(task)
    })
}

fn perform<J: Js>(js: J, state: J::Value, signal: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let hooks = js.get(&state, "hooks")?;
        let operation = super::evidence::begin(js, &hooks, js.get(&state, "logger")?, js.string("close"))?;
        let attempt = js.call(&operation, "attempt", &[js.number(1.0)])?;
        let mut entries = Vec::with_capacity(CALLBACKS.len());
        for name in CALLBACKS {
            let bound = js.record(&[("state", state.clone()), ("name", js.string(name))])?;
            let callback = callback_with(js, &bound, |js, bound, _| {
                let name = js.text(&js.get(&bound, "name")?).unwrap_or_default();
                callback(js, &js.get(&bound, "state")?, &name)
            })?;
            entries.push(js.array(&[js.string(name), callback])?);
        }
        let callbacks = js.new_instance("Map", &[js.array(&entries)?])?;
        let bridge = hook(js, &hooks, "bridge", &[])?;
        let input = js.record(&[("timeoutMs", js.get(&state, "timeoutMs")?)])?;
        let options = js.record(&[("callbacks", callbacks)])?;
        let running = js.call(&bridge, "run", &[js.string("mcpServer.close"), input, options, signal]);
        let outcome = scope.wait_result(running).await?;
        let (status, report) = (js.get(&outcome, "status")?, js.get(&outcome, "report")?);
        let status = js.text(&status).unwrap_or_default();
        let error = js.get(&report, "error")?;
        let code = || js.opt_get(&error, "code");
        js.call(&attempt, &status, &[code()?])?;
        js.call(&operation, &status, &[code()?])?;
        let freeze = |value: J::Value| js.call(&js.global_value("Object")?, "freeze", &[value]);
        if js.truthy(&error) {
            freeze(js.get(&error, "usageCoverage")?)?;
            freeze(error)?;
        }
        freeze(report)
    })
}

fn callback<J: Js>(js: J, state: &J::Value, name: &str) -> JsResult<J> {
    let transport = js.get(state, "transport")?;
    match name {
        "node.mcp.start_close" => {
            let closing = js.call(&js.get(state, "handle")?, "close", &[])?;
            let complete = js.function(move |[_, _, _]| Ok(js.string("complete")))?;
            let failed = js.function(move |[_, _, _]| Ok(js.string("failed")))?;
            let close = js.call(&closing, "then", &[complete, failed])?;
            let idle = js.call(&transport, "whenIdle", &[])?;
            let both = js.call(&js.global_value("Promise")?, "all", &[js.array(&[close, idle])?])?;
            let first = js.function(move |[outcomes, _, _]| js.get(&outcomes, "0"))?;
            js.set(state, "done", &js.call(&both, "then", &[first])?)?;
            Ok(js.undefined())
        }
        "node.mcp.wait_close" => js.get(state, "done"),
        _ => js.get(&transport, "activeRequests"),
    }
}
