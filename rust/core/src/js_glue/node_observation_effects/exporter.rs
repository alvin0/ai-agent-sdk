//! The recommended runtime observation exporter: the durable JSONL journal is created on first
//! readiness; staging and export require it.

use super::super::{Js, JsResult, callback::callback_with, promise::promise};
use super::{arg, hook};

const MEMBERS: [&str; 4] = ["ready", "stage", "export", "shutdown"];

/// `jsonlObservationExporter(options)`.
pub(super) fn exporter<J: Js>(js: J, hooks: &J::Value, options: J::Value) -> JsResult<J> {
    let captured = hook(js, hooks, "captureRuntimeJournalOptions", &[options])?;
    let state = js.record(&[
        ("hooks", hooks.clone()),
        ("captured", captured.clone()),
        ("journal", js.undefined()),
        ("readiness", js.undefined()),
    ])?;
    let plugin = js.record(&[
        ("id", js.get(&captured, "id")?),
        ("supportedBoundaries", js.get(&captured, "supportedBoundaries")?),
    ])?;
    for name in MEMBERS {
        let bound = js.record(&[("state", state.clone()), ("name", js.string(name))])?;
        let member = callback_with(js, &bound, |js, bound, args| {
            let name = js.text(&js.get(&bound, "name")?).unwrap_or_default();
            member(js, &js.get(&bound, "state")?, &name, args)
        })?;
        js.define(&plugin, name, &member)?;
    }
    hook(js, hooks, "defineObservationExporter", &[plugin])
}

fn journal<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let journal = js.get(state, "journal")?;
    if js.is_undefined(&journal) {
        let message = js.string("runtime observation exporter is not ready");
        return Err(js.throw(hook(
            js,
            &js.get(state, "hooks")?,
            "journalFailure",
            &[js.string("io"), message],
        )?));
    }
    Ok(journal)
}

fn member<J: Js>(js: J, state: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    match name {
        "ready" => {
            let readiness = js.get(state, "readiness")?;
            if !js.is_undefined(&readiness) {
                return Ok(readiness);
            }
            let class = js.get(&js.get(state, "hooks")?, "RuntimeJsonlJournal")?;
            let journal = js.construct(&class, &[js.get(state, "captured")?])?;
            js.set(state, "journal", &journal)?;
            let readiness = js.call(&journal, "ready", &[arg(js, args, 0)])?;
            js.set(state, "readiness", &readiness)?;
            let ignore = js.function(move |[_, _, _]| Ok(js.undefined()))?;
            js.call(&js.get(state, "readiness")?, "catch", &[ignore])?;
            js.get(state, "readiness")
        }
        "stage" => js.call(&journal(js, state)?, "stage", &[arg(js, args, 0)]),
        "export" => js.call(&journal(js, state)?, "export", &[arg(js, args, 0), arg(js, args, 1)]),
        _ => {
            let state = state.clone();
            let signal = arg(js, args, 0);
            promise(js, move |scope| async move {
                let journal = js.get(&state, "journal")?;
                if js.is_undefined(&journal) {
                    return Ok(js.undefined());
                }
                let readiness = js.get(&state, "readiness")?;
                let settled = if js.nullish(&readiness) {
                    Ok(js.undefined())
                } else {
                    let ignore = js.function(move |[_, _, _]| Ok(js.undefined()))?;
                    js.call(&readiness, "catch", &[ignore])
                };
                scope.wait_result(settled).await?;
                scope.wait_result(js.call(&journal, "shutdown", &[signal])).await?;
                Ok(js.undefined())
            })
        }
    }
}

/// `recoverRuntimeObservationJournal(rootDir)`.
pub(super) fn recover<J: Js>(js: J, hooks: &J::Value, root: J::Value) -> JsResult<J> {
    let hooks = hooks.clone();
    promise(js, move |scope| async move {
        let safe = scope
            .wait_result(hook(js, &hooks, "ensureRuntimeRoot", &[root]))
            .await?;
        scope
            .wait_result(hook(js, &hooks, "recoverRuntimeJournal", &[safe]))
            .await
    })
}
