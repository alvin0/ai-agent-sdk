//! Driving a run inside an attached or standalone lifecycle scope.

use super::{Js, JsResult};
use crate::js_glue::{agent::turn_support::argument, callback::callback_with, promise::promise};

/// Run `drive` directly, or inside the attached or a standalone lifecycle scope.
pub(super) fn drive<J: Js>(js: J, [options, signal, emit, driver]: [J::Value; 4], hooks: J::Value) -> JsResult<J> {
    let attached = js.get(&options, "lifecycleScope")?;
    let configured = !js.is_undefined(&js.get(&options, "lifecycleHooks")?);
    let facts = js.record(&[
        ("attached", js.boolean(!js.is_undefined(&attached))),
        ("configured", js.boolean(configured)),
    ])?;
    let plan = js.call(&hooks, "agentPolicy", &[js.string("hookLifecycleDrivePlan"), facts])?;
    let plan = js.text(&plan).unwrap_or_default();
    if plan == "direct" {
        return js.invoke(&driver, &js.undefined(), &[options, signal, emit]);
    }
    let scope = if js.nullish(&attached) {
        standalone_scope(js, &options, [&signal, &emit], &hooks)?
    } else {
        attached
    };
    let state = js.record(&[
        ("options", options),
        ("signal", signal),
        ("emit", emit),
        ("drive", driver),
        ("scope", scope),
        ("hooks", hooks.clone()),
        ("failed", js.boolean(false)),
        ("error", js.undefined()),
    ])?;
    let callbacks = js.object()?;
    for key in [
        "begin",
        "drive",
        "classify",
        "abort",
        "failed",
        "finishWorker",
        "notify",
        "end",
        "discard",
    ] {
        let callback = callback_with(js, &state, move |js, state, args| effect(js, &state, key, args))?;
        js.set(&callbacks, key, &callback)?;
    }
    let facts = js.record(&[("standalone", js.boolean(plan == "standalone"))])?;
    let options = js.record(&[("opaqueErrors", js.boolean(true))])?;
    let label = js.string("hookLifecycleDrive");
    js.call(&hooks, "agentDefinitionTask", &[label, facts, callbacks, options])
}

fn standalone_scope<J: Js>(js: J, options: &J::Value, [signal, emit]: [&J::Value; 2], hooks: &J::Value) -> JsResult<J> {
    let configured = js.get(options, "lifecycleHooks")?;
    if js.is_undefined(&configured) {
        return Ok(js.undefined());
    }
    let identity = js.object()?;
    let trace = js.get(options, "trace")?;
    let accounting = js.get(options, "accounting")?;
    let conversation = if js.nullish(&trace) {
        js.undefined()
    } else {
        js.get(&trace, "conversationId")?
    };
    let run = if js.nullish(&accounting) {
        js.undefined()
    } else {
        js.get(&accounting, "runId")?
    };
    for (key, value) in [("conversationId", conversation), ("runId", run)] {
        if !js.is_undefined(&value) {
            js.set(&identity, key, &value)?;
        }
    }
    let scope_options = js.record(&[("emit", emit.clone())])?;
    let logger = js.get(options, "logger")?;
    for (key, value) in [("accounting", accounting), ("logger", logger)] {
        if !js.is_undefined(&value) {
            js.define(&scope_options, key, &value)?;
        }
    }
    let registry = js.construct(&js.get(hooks, "LifecycleRegistry")?, &[configured])?;
    let input = [registry, identity, signal.clone(), scope_options];
    js.construct(&js.get(hooks, "LifecycleScope")?, &input)
}

fn effect<J: Js>(js: J, state: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    let hooks = js.get(state, "hooks")?;
    let scope = js.get(state, "scope")?;
    match key {
        "begin" => {
            let run = js.call(&hooks, "beginStandaloneLifecycle", &[js.get(state, "options")?, scope]);
            capture(js, state, run)
        }
        "drive" => capture(js, state, drive_run(js, state, scope)),
        "classify" => js.call(&hooks, "hookError", &[js.get(state, "error")?]),
        "abort" => js.get(&js.get(state, "signal")?, "aborted"),
        "failed" => js.get(state, "failed"),
        "finishWorker" => js.call(&hooks, "finishWorkerLifecycle", &[scope, js.string("")]),
        "notify" => {
            let fired = js.call(&scope, "fire", &[js.string("StopFailure"), argument(js, args, 0)])?;
            promise(js, move |wait| async move {
                wait.wait_result(Ok(fired)).await?;
                Ok(js.undefined())
            })
        }
        "end" => {
            let failed = js.boolean(js.truthy(&argument(js, args, 0)));
            js.call(&hooks, "endStandaloneLifecycle", &[scope, failed])
        }
        _ => js.call(&scope, "discardBackground", &[]),
    }
}

/// Await a step, remembering what it threw for classification.
fn capture<J: Js>(js: J, state: &J::Value, run: JsResult<J>) -> JsResult<J> {
    let state = state.clone();
    promise(js, move |scope| async move {
        match scope.wait_result(run).await {
            Ok(_) => Ok(js.undefined()),
            Err(error) => {
                let error = js.caught(error)?;
                js.set(&state, "error", &error)?;
                Err(js.throw(error))
            }
        }
    })
}

fn drive_run<J: Js>(js: J, state: &J::Value, scope: J::Value) -> JsResult<J> {
    let options = js.object()?;
    js.spread(&options, js.get(state, "options")?)?;
    js.set(&options, "lifecycleScope", &scope)?;
    let observe = callback_with(js, state, |js, state, args| {
        let event = argument(js, args, 0);
        promise(js, move |scope| async move {
            scope.wait_result(observe_event(js, &state, event)).await?;
            Ok(js.undefined())
        })
    })?;
    let driver = js.get(state, "drive")?;
    js.invoke(&driver, &js.undefined(), &[options, js.get(state, "signal")?, observe])
}

/// Note whether the run ended in error, then pass the event on.
fn observe_event<J: Js>(js: J, state: &J::Value, event: J::Value) -> JsResult<J> {
    if js.text(&js.get(&event, "type")?).as_deref() == Some("agent-end") {
        let kind = js.get(&js.get(&js.get(&event, "outcome")?, "reason")?, "kind")?;
        let failed = js.text(&kind).as_deref() == Some("error");
        js.set(state, "failed", &js.boolean(failed))?;
    }
    js.invoke(&js.get(state, "emit")?, &js.undefined(), &[event])
}
