//! Managed worker views and waits: dependency reports, the public worker view, member outcome
//! records and agent-event observers, the progress tool, and the bounded worker wait.

use super::super::super::{Js, JsResult, callback::callback_with, promise::promise};
use super::{hook, managed_input};

fn surface<J: Js>(js: J, hooks: &J::Value, operation: &str, input: J::Value) -> JsResult<J> {
    hook(js, hooks, "policy", &[js.string(operation), input])
}

pub(super) fn reports<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match action {
        "dependencies" => {
            let mut rows = Vec::new();
            for runtime in js.elements(&js.get(args, "1")?)? {
                let result = js.get(&runtime, "result")?;
                rows.push(js.record(&[
                    ("name", js.get(&js.get(&runtime, "request")?, "name")?),
                    ("status", js.get(&runtime, "status")?),
                    ("error", js.get(&runtime, "error")?),
                    ("hasResult", js.boolean(!js.is_undefined(&result))),
                    ("text", js.opt_get(&result, "text")?),
                ])?);
            }
            let input = js.record(&[("maxBytes", js.get(args, "2")?), ("workers", js.array(&rows)?)])?;
            let report = surface(js, hooks, "reports.dependencies", input)?;
            Ok(if js.nullish(&report) { js.undefined() } else { report })
        }
        "view" => view(js, hooks, &js.get(args, "1")?),
        _ => Err(js.error("TypeError", "Unknown managed report command")),
    }
}

/// Rust shapes the public worker view; the live references it keeps are attached afterwards.
fn view<J: Js>(js: J, hooks: &J::Value, runtime: &J::Value) -> JsResult<J> {
    let request = js.get(runtime, "request")?;
    let field = |key: &str| js.get(&request, key);
    let (name, task, context) = (field("name")?, field("task")?, field("context")?);
    let (depends_on, writes, role, specialty) = (
        field("dependsOn")?,
        field("writes")?,
        field("role")?,
        field("specialty")?,
    );
    let (status, warnings) = (js.get(runtime, "status")?, js.get(runtime, "warnings")?);
    let (result, error) = (js.get(runtime, "result")?, js.get(runtime, "error")?);
    let session = js.get(runtime, "session")?;
    let warned = js.truthy(&js.get(&warnings, "length")?);
    let input = js.record(&[
        ("name", name),
        ("task", task),
        ("context", context),
        ("status", status),
        ("role", role),
        ("specialty", specialty),
        ("error", error),
        ("agentId", js.get(&js.get(&session, "definition")?, "id")?),
        ("conversationId", js.get(&session, "conversationId")?),
        ("dependsOn", js.boolean(true)),
        ("writes", js.boolean(true)),
        (
            "warnings",
            js.array(&if warned { vec![js.boolean(true)] } else { Vec::new() })?,
        ),
        (
            "result",
            if js.is_undefined(&result) {
                js.undefined()
            } else {
                js.boolean(true)
            },
        ),
    ])?;
    let view = surface(js, hooks, "reports.view", input)?;
    for (key, value) in [
        ("dependsOn", depends_on),
        ("writes", writes),
        ("warnings", warnings),
        ("result", result),
    ] {
        if js.has(&view, key)? {
            js.set(&view, key, &value)?;
        }
    }
    js.call(&js.global_value("Object")?, "freeze", &[view])
}

pub(super) fn lifecycle<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let at = |index: &str| js.get(args, index);
    match action {
        "outcome" => {
            let (member, outcome) = (at("1")?, at("2")?);
            js.set(&member, "outcome", &outcome)?;
            let failed = js.equal(&js.get(&outcome, "kind")?, &js.string("failed"));
            let error = if failed {
                js.get(&outcome, "message")?
            } else {
                js.undefined()
            };
            js.set(&member, "error", &error)?;
            Ok(js.undefined())
        }
        "pending" => js.set(&at("1")?, "pendingStart", &at("2")?).map(|()| js.undefined()),
        "observe" => observe(js, hooks, [at("1")?, at("2")?, at("3")?]),
        _ => Err(js.error("TypeError", "Unknown team lifecycle command")),
    }
}

/// Runs the host's agent-event observer on a later microtask, bounded by its timeout.
fn observe<J: Js>(js: J, hooks: &J::Value, [host, member, event]: [J::Value; 3]) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        if js.is_undefined(&js.get(&host, "onAgentEvent")?) {
            return Ok(js.undefined());
        }
        let timeout = js.get(&host, "observerTimeoutMs")?;
        let target = js.record(&[("host", host), ("member", member), ("event", event)])?;
        let run = callback_with(js, &target, |js, target, _| {
            let host = js.get(&target, "host")?;
            js.opt_call(
                &host,
                "onAgentEvent",
                &[js.get(&target, "member")?, js.get(&target, "event")?],
            )
        })?;
        let started = js.call(&js.call(&js.global_value("Promise")?, "resolve", &[])?, "then", &[run])?;
        scope
            .wait_result(hook(js, &hooks, "waitForSettlement", &[started, timeout]))
            .await?;
        Ok(js.undefined())
    })
}

pub(super) fn progress_tool<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    match action {
        "parse" => managed_input::parse(js, hooks, ("progress", js.get(args, "1")?)),
        "tool" => {
            let progress = js.get(args, "1")?;
            let definition = js.object()?;
            js.spread(&definition, surface(js, hooks, "tools.progress", js.undefined())?)?;
            let data = js.record(&[("hooks", hooks.clone()), ("progress", progress)])?;
            let parse = callback_with(js, &data, |js, data, args| {
                let raw = args.first().cloned().unwrap_or_else(|| js.undefined());
                managed_input::parse(js, &js.get(&data, "hooks")?, ("progress", raw)).or_else(|error| {
                    let error = js.caught(error)?;
                    js.call(&js.get(&data, "progress")?, "stop", &[js.string("replaced")])?;
                    Err(js.throw(error))
                })
            })?;
            let execute = callback_with(js, &data, |js, data, args| {
                let request = args.first().cloned().unwrap_or_else(|| js.undefined());
                js.call(&js.get(&data, "progress")?, "configure", &[request])
            })?;
            js.set(&definition, "parse", &parse)?;
            js.set(&definition, "execute", &execute)?;
            hook(js, hooks, "defineTool", &[definition])
        }
        _ => Err(js.error("TypeError", "Unknown progress tool command")),
    }
}

/// The managed progress binding and the team tool factory kept on their owner instances.
pub(super) fn bindings<J: Js>(js: J, action: &str, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let this = js.get(args, "1")?;
    let at = |index: &str| js.get(args, index);
    let binding = || js.get(&this, "binding");
    match action {
        "progress.init" => {
            let binding = hook(js, hooks, "connectProgress", &[at("2")?, at("3")?])?;
            js.set(&this, "binding", &binding).map(|()| js.undefined())
        }
        "progress.enabled" => js.get(&binding()?, "enabled"),
        "progress.begin" => js.call(&binding()?, "begin", &[at("2")?]),
        "progress.finish" => js
            .call(&binding()?, "finish", &[at("2")?, at("3")?])
            .map(|_| js.undefined()),
        "progress.state" => js.call(&binding()?, "state", &[]),
        "progress.configure" => js.call(&binding()?, "configure", &[at("2")?]),
        "progress.stop" => js.call(&binding()?, "stop", &[at("2")?]).map(|_| js.undefined()),
        "progress.dispose" => js.call(&binding()?, "dispose", &[]).map(|_| js.undefined()),
        "tools.init" => js.set(&this, "host", &at("2")?).map(|()| js.undefined()),
        "tools.for" => {
            let input = js.array(&[js.get(&this, "host")?, at("2")?, at("3")?, at("4")?])?;
            super::super::team_tools::connect(js, input, hooks.clone())
        }
        _ => Err(js.error("TypeError", "Unknown team binding command")),
    }
}
