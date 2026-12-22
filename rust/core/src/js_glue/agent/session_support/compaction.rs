//! Manual runtime compaction.

use super::{Js, JsResult};
use crate::js_glue::{
    agent::turn_support::argument,
    callback::callback_with,
    promise::{Scope, promise},
};

const COMPACTION_STEPS: [&str; 7] = ["prepare", "start", "compact", "failure", "end", "aborted", "report"];

/// Compact now under the run's accounting, reporting what failed without throwing it.
pub(super) fn compact<J: Js>(js: J, input: J::Value, hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let state = js.record(&[
            ("input", input.clone()),
            ("accounting", js.get(&input, "accounting")?),
            ("invocation", js.get(&input, "invocation")?),
            ("result", js.null()),
            ("failure", js.undefined()),
            ("operation", js.undefined()),
            ("report", js.undefined()),
            ("next", js.number(0.0)),
            ("thrown", js.new_instance("Map", &[])?),
        ])?;
        let callbacks = js.object()?;
        for key in COMPACTION_STEPS {
            let callback = callback_with(js, &state, move |js, state, args| step(js, &state, key, args))?;
            js.set(&callbacks, key, &callback)?;
        }
        let describe = callback_with(js, &state, |js, state, args| {
            describe_error(js, &state, argument(js, args, 1))
        })?;
        let options = js.record(&[("opaqueErrors", js.boolean(true)), ("describeCallbackError", describe)])?;
        let label = js.string("sessionCompact");
        let task = js.call(
            &hooks,
            "agentDefinitionTask",
            &[label, js.object()?, callbacks, options],
        );
        scope.wait_result(task).await?;
        outcome(js, &state)
    })
}

fn outcome<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let result = js.record(&[
        ("result", js.get(state, "result")?),
        ("report", js.get(state, "report")?),
    ])?;
    let failure = js.get(state, "failure")?;
    if !js.is_undefined(&failure) {
        js.define(&result, "failure", &failure)?;
    }
    js.call(&js.global_value("Object")?, "freeze", &[result])
}

fn describe_error<J: Js>(js: J, state: &J::Value, error: J::Value) -> JsResult<J> {
    let id = js.get(state, "next")?;
    let next = js.numeric(&id).unwrap_or(0.0) + 1.0;
    js.set(state, "next", &js.number(next))?;
    js.call(&js.get(state, "thrown")?, "set", &[id.clone(), error])?;
    js.record(&[("localError", id)])
}

fn step<J: Js>(js: J, state: &J::Value, key: &str, args: &[J::Value]) -> JsResult<J> {
    let input = js.get(state, "input")?;
    let accounting = js.get(state, "accounting")?;
    let raw = argument(js, args, 0);
    match key {
        "prepare" => js.call(&input, "prepare", &[]),
        "start" => {
            let data = js.record(&[("trigger", js.string("manual"))])?;
            let options = js.record(&[("data", data)])?;
            let operation = js.call(&accounting, "startOperation", &[js.string("compaction"), options])?;
            js.set(state, "operation", &operation)?;
            Ok(js.undefined())
        }
        "compact" => {
            let state = state.clone();
            promise(js, move |scope| async move { compact_now(js, &scope, &state).await })
        }
        "failure" => {
            let failure = js.call(&js.get(state, "thrown")?, "get", &[js.get(&raw, "localError")?])?;
            js.set(state, "failure", &failure)?;
            Ok(js.boolean(!js.is_undefined(&failure)))
        }
        "end" => {
            let mut input = vec![js.get(state, "operation")?, js.get(&raw, "status")?];
            if !js.is_undefined(&js.get(&raw, "error")?) {
                input.push(js.record(&[("error", js.get(state, "failure")?)])?);
            }
            js.call(&accounting, "endOperation", &input)?;
            Ok(js.undefined())
        }
        "aborted" => {
            let signal = js.get(&js.get(state, "invocation")?, "signal")?;
            let aborted = !js.nullish(&signal) && js.equal(&js.get(&signal, "aborted")?, &js.boolean(true));
            Ok(js.boolean(aborted))
        }
        _ => {
            let state = state.clone();
            promise(js, move |scope| async move { finalize(js, &scope, &state, raw).await })
        }
    }
}

async fn compact_now<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    let compactor = js.get(&js.get(state, "input")?, "compactor")?;
    let result = if js.nullish(&compactor) {
        js.undefined()
    } else {
        let signal = js.get(&js.get(state, "invocation")?, "signal")?;
        scope.wait_result(js.call(&compactor, "compactNow", &[signal])).await?
    };
    let result = if js.nullish(&result) { js.null() } else { result };
    js.set(state, "result", &result)?;
    Ok(js.undefined())
}

async fn finalize<J: Js>(js: J, scope: &Scope<J>, state: &J::Value, raw: J::Value) -> JsResult<J> {
    let accounting = js.get(state, "accounting")?;
    let input = [
        js.get(&raw, "status")?,
        js.get(&raw, "completed")?,
        js.get(state, "failure")?,
    ];
    let report = scope.wait_result(js.call(&accounting, "finalize", &input)).await?;
    js.set(state, "report", &report)?;
    Ok(js.undefined())
}
