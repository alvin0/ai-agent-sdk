//! Session input admission and the lifecycle prompt path.

use super::{Js, JsResult, common::user_message};
use crate::js_glue::{
    agent::turn_support::argument,
    callback::callback_with,
    promise::{Scope, promise},
};

/// Append the run's input, capturing the objective first when memory asks for it.
pub(super) fn append<J: Js>(js: J, [host, input, ledger, rewritten]: [J::Value; 4], hooks: &J::Value) -> JsResult<J> {
    let facts = js.record(&[
        ("hasInput", js.boolean(!js.is_undefined(&input))),
        ("rewritten", js.boolean(!js.is_undefined(&rewritten))),
    ])?;
    let state = js.record(&[
        ("host", host),
        ("input", input),
        ("ledger", ledger),
        ("rewritten", rewritten),
        ("hooks", hooks.clone()),
        ("message", js.undefined()),
    ])?;
    let effect = callback_with(js, &state, |js, state, args| {
        let effect = js.text(&argument(js, args, 0)).unwrap_or_default();
        append_effect(js, &state, &effect)
    })?;
    js.call(hooks, "agentPolicy", &[js.string("sessionAppendInput"), facts, effect])?;
    Ok(js.undefined())
}

fn append_effect<J: Js>(js: J, state: &J::Value, effect: &str) -> JsResult<J> {
    let host = js.get(state, "host")?;
    let hooks = js.get(state, "hooks")?;
    match effect {
        "message" => {
            let rewritten = js.get(state, "rewritten")?;
            let message = if js.nullish(&rewritten) {
                user_message(js, js.get(state, "input")?, &hooks)?
            } else {
                rewritten
            };
            js.set(state, "message", &message)?;
            Ok(js.undefined())
        }
        "capture" => js.get(
            &js.get(&js.get(&host, "definition")?, "memory")?,
            "autoCaptureObjective",
        ),
        "objective" => capture_objective(js, state, &host),
        "inspected" => {
            let input = [js.get(&host, "currentHistory")?, js.get(state, "message")?];
            js.call(&hooks, "appendInspectedPrompt", &input)
        }
        "append" => {
            let history = js.get(&host, "currentHistory")?;
            let entry = js.record(&[("kind", js.string("user")), ("message", js.get(state, "message")?)])?;
            js.call(&history, "append", &[entry])?;
            Ok(js.undefined())
        }
        _ => Err(js.error("TypeError", "Unknown session input effect")),
    }
}

fn capture_objective<J: Js>(js: J, state: &J::Value, host: &J::Value) -> JsResult<J> {
    let ledger = js.get(state, "ledger")?;
    let data = js.record(&[("action", js.string("capture-objective"))])?;
    let options = js.record(&[("data", data)])?;
    let operation = js.call(&ledger, "startOperation", &[js.string("memory"), options])?;
    let captured = js
        .get(host, "currentMemory")
        .and_then(|memory| js.call(&memory, "captureOriginalObjective", &[js.get(state, "message")?]))
        .and_then(|_| js.call(&ledger, "endOperation", &[operation.clone(), js.string("success")]));
    if let Err(error) = captured {
        let error = js.caught(error)?;
        let detail = js.record(&[("error", error.clone())])?;
        js.call(&ledger, "endOperation", &[operation, js.string("error"), detail])?;
        return Err(js.throw(error));
    }
    Ok(js.undefined())
}

/// Start the lifecycle for this run and wait until it has begun.
pub(super) fn begin<J: Js>(js: J, [host, input, invocation]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let state = js.record(&[
            ("host", host),
            ("input", input),
            ("invocation", invocation),
            ("hooks", hooks.clone()),
            ("task", js.undefined()),
            ("initial", js.undefined()),
            ("started", js.undefined()),
        ])?;
        let effect = callback_with(js, &state, |js, state, args| {
            let effect = js.text(&argument(js, args, 0)).unwrap_or_default();
            begin_effect(js, &state, &effect)
        })?;
        js.call(
            &hooks,
            "agentPolicy",
            &[js.string("sessionBeginLifecycle"), js.null(), effect],
        )?;
        scope.wait_result(js.get(&state, "started")).await?;
        Ok(js.undefined())
    })
}

fn begin_effect<J: Js>(js: J, state: &J::Value, effect: &str) -> JsResult<J> {
    let host = js.get(state, "host")?;
    match effect {
        "hasInput" => Ok(js.boolean(!js.is_undefined(&js.get(state, "input")?))),
        "worker" => {
            let scope = js.get(&js.get(&host, "lifecycle")?, "scope")?;
            let agent = if js.nullish(&scope) {
                js.undefined()
            } else {
                js.get(&js.get(&scope, "identity")?, "agentId")?
            };
            Ok(js.boolean(!js.is_undefined(&agent)))
        }
        "task" => {
            let message = user_message(js, js.get(state, "input")?, &js.get(state, "hooks")?)?;
            let task = task_text(js, &js.get(&message, "content")?)?;
            js.set(state, "task", &js.string(&task))?;
            Ok(js.undefined())
        }
        "runtime" => Ok(js.boolean(!js.is_undefined(&js.call(&host, "runtime", &[])?))),
        "initial" => {
            let initial = js.call(&host, "callConfig", &[])?;
            js.set(state, "initial", &initial)?;
            Ok(js.undefined())
        }
        "begin" => {
            let lifecycle = js.get(&host, "lifecycle")?;
            let begin = js.get(&lifecycle, "begin")?;
            let config = js.call(&host, "callConfig", &[js.get(state, "invocation")?])?;
            let input = [config, js.get(state, "task")?, js.get(state, "initial")?];
            let started = js.invoke(&begin, &lifecycle, &input)?;
            js.set(state, "started", &started)?;
            Ok(js.undefined())
        }
        _ => Err(js.error("TypeError", "Unknown session lifecycle effect")),
    }
}

/// The text blocks of a message, one per line.
fn task_text<J: Js>(js: J, content: &J::Value) -> JsResult<J, String> {
    let mut lines = Vec::new();
    for block in js.elements(content)? {
        if js.text(&js.get(&block, "type")?).as_deref() == Some("text") {
            lines.push(js.text(&js.get(&block, "text")?).unwrap_or_default());
        }
    }
    Ok(lines.join("\n"))
}

/// Inspect stored prompts, let lifecycle hooks rewrite the input, then append it.
pub(super) fn append_lifecycle<J: Js>(js: J, [host, input, ledger]: [J::Value; 3], hooks: J::Value) -> JsResult<J> {
    promise(js, move |scope| async move {
        let facts = js.record(&[("hasInput", js.boolean(!js.is_undefined(&input)))])?;
        let state = js.record(&[
            ("host", host),
            ("input", input),
            ("ledger", ledger),
            ("hooks", hooks.clone()),
            ("rewritten", js.undefined()),
        ])?;
        let callbacks = js.object()?;
        let inspect = callback_with(js, &state, |js, state, _| {
            js.call(
                &js.get(&js.get(&state, "host")?, "lifecycle")?,
                "inspectStoredPrompts",
                &[],
            )
        })?;
        js.set(&callbacks, "inspect", &inspect)?;
        let prompt = callback_with(js, &state, |js, state, _| {
            promise(js, move |scope| async move { rewrite(js, &scope, &state).await })
        })?;
        js.set(&callbacks, "prompt", &prompt)?;
        let append_input = callback_with(js, &state, |js, state, _| {
            let input = ["host", "input", "ledger", "rewritten"].map(|key| js.get(&state, key));
            let [host, input, ledger, rewritten] = input;
            append(js, [host?, input?, ledger?, rewritten?], &js.get(&state, "hooks")?)
        })?;
        js.set(&callbacks, "append", &append_input)?;
        let options = js.record(&[("opaqueErrors", js.boolean(true))])?;
        let label = js.string("sessionHookAppendInput");
        let task = js.call(&hooks, "agentDefinitionTask", &[label, facts, callbacks, options]);
        scope.wait_result(task).await?;
        Ok(js.undefined())
    })
}

async fn rewrite<J: Js>(js: J, scope: &Scope<J>, state: &J::Value) -> JsResult<J> {
    let lifecycle = js.get(&js.get(state, "host")?, "lifecycle")?;
    let message = user_message(js, js.get(state, "input")?, &js.get(state, "hooks")?)?;
    let rewritten = scope.wait_result(js.call(&lifecycle, "prompt", &[message])).await?;
    js.set(state, "rewritten", &rewritten)?;
    Ok(js.undefined())
}
