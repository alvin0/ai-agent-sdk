mod recovery;

use super::{Js, JsResult, overlay};
use crate::js_glue::{
    callback::bind_callback,
    promise::{Scope, promise},
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("message") => recovery::message(js, &input, &hooks),
        Some("unanswered") => unanswered(js, &input, &hooks),
        Some("ensure") => promise(js, move |scope| async move {
            let data = js.record(&[
                ("state", input.clone()),
                ("hooks", hooks.clone()),
                ("options", js.get(&input, "options")?),
                ("signal", js.get(&input, "signal")?),
            ])?;
            let callbacks = js.object()?;
            for key in [
                "enabled",
                "aborted",
                "reason",
                "text",
                "image",
                "unanswered",
                "steps",
                "admittedStop",
                "setAdmission",
                "deliver",
                "setReason",
                "publish",
            ] {
                let callback = bind_callback(js, &data, move |[data, input, _]| {
                    let task = Terminal { js, data };
                    task.effect(key, input)
                })?;
                js.set(&callbacks, key, &callback)?;
            }
            scope
                .wait_result(js.call(
                    &hooks,
                    "agentTask",
                    &[js.string("turnTerminalAnswer"), js.null(), callbacks],
                ))
                .await
        }),
        _ => Err(js.error("TypeError", "Unknown terminal answer operation")),
    }
}

fn unanswered<J: Js>(js: J, history: &J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.truthy(&js.call(hooks, "hasQueuedInput", std::slice::from_ref(history))?) {
        return Ok(js.boolean(true));
    }
    let entries = js.get(history, "entries")?;
    let array = js.global_value("Array")?;
    let proto = js.get(&array, "prototype")?;
    if js.equal(&entries, &js.get(hooks, "canonicalHistoryEntries")?)
        && js.equal(&js.get(&proto, "findLast")?, &js.get(hooks, "historyFindLast")?)
        && js.truthy(&js.call(hooks, "usesRawHistorySnapshots", &[])?)
    {
        let indexed = js.call(hooks, "indexedUnansweredInput", std::slice::from_ref(history))?;
        if !js.is_undefined(&indexed) {
            return Ok(indexed);
        }
    }
    let entries = js.invoke(&entries, history, &[])?;
    let user = last_seq(js, &entries, "user")?;
    let assistant = last_seq(js, &entries, "assistant")?;
    Ok(js.boolean(user > assistant))
}

fn last_seq<J: Js>(js: J, entries: &J::Value, kind: &'static str) -> JsResult<J, f64> {
    let task = js.function(move |[entry, _, _]| {
        let event = js.get(&entry, "event")?;
        let matches = js.equal(&js.get(&event, "kind")?, &js.string(kind));
        if !matches || kind != "user" {
            return Ok(js.boolean(matches));
        }
        let event = js.get(&entry, "event")?;
        let source = js.get(&js.get(&event, "message")?, "source")?;
        Ok(js.boolean(js.equal(&js.get(&source, "kind")?, &js.string("user"))))
    })?;
    let entry = js.call(entries, "findLast", &[task])?;
    Ok(js.numeric(&js.opt_get(&entry, "seq")?).unwrap_or_default())
}

struct Terminal<J: Js> {
    js: J,
    data: J::Value,
}

impl<J: Js> Terminal<J> {
    fn get(&self, key: &str) -> JsResult<J> {
        self.js.get(&self.data, key)
    }

    fn effect(self, key: &str, input: J::Value) -> JsResult<J> {
        let js = self.js;
        let state = self.get("state")?;
        let options = self.get("options")?;
        let hooks = self.get("hooks")?;
        match key {
            "enabled" => {
                Ok(js.boolean(!js.is_undefined(&js.opt_get(&js.get(&options, "hooks")?, "onTerminalRecovery")?)))
            }
            "aborted" => js.get(&self.get("signal")?, "aborted"),
            "reason" => reason(js, &state),
            "text" => js.get(&state, "text"),
            "image" => js.call(&hooks, "answeredWithImage", &[js.get(&options, "history")?]),
            "unanswered" => unanswered(js, &js.get(&options, "history")?, &hooks),
            "steps" => js.array(&[js.call(&state, "workSteps", &[])?, js.get(&state, "maxSteps")?]),
            "admittedStop" => Ok(js.boolean(!js.is_undefined(&js.call(&state, "admissionStop", &[])?))),
            "setAdmission" => {
                let reason = js.call(&state, "admissionStop", &[])?;
                let admitted = !js.nullish(&reason);
                if admitted {
                    js.set(&state, "reason", &reason)?;
                }
                Ok(js.boolean(admitted))
            }
            "deliver" => {
                js.call(&hooks, "deliverQueuedInput", &[js.get(&options, "history")?])?;
                Ok(js.undefined())
            }
            "setReason" => {
                js.set(&state, "reason", &input)?;
                Ok(js.undefined())
            }
            _ => promise(js, move |scope| self.publish(scope, state, options)),
        }
    }

    async fn publish(self, scope: Scope<J>, state: J::Value, options: J::Value) -> JsResult<J> {
        let js = self.js;
        let hooks = self.get("hooks")?;
        let history = js.get(&options, "history")?;
        let input = js.record(&[
            ("history", history.clone()),
            ("reason", js.get(&state, "reason")?),
            ("text", js.get(&state, "text")?),
        ])?;
        if js.truthy(&js.get(&options, "tools")?) {
            js.define(&input, "tools", &js.get(&options, "tools")?)?;
        }
        js.define(
            &input,
            "format",
            &js.opt_get(&js.get(&options, "hooks")?, "onTerminalRecovery")?,
        )?;
        let message = recovery::message(js, &input, &hooks)?;
        let event = js.record(&[("kind", js.string("assistant")), ("message", message.clone())])?;
        js.call(&history, "append", &[event])?;
        let text = js.call(&hooks, "textOf", &[js.get(&message, "content")?])?;
        js.set(&state, "text", &text)?;
        let event = js.record(&[
            ("type", js.string("assistant-message")),
            ("message", message.clone()),
            ("trace", js.get(&state, "root")?),
        ])?;
        scope.wait_result(js.call(&state, "emit", &[event])).await?;
        let round = js.record(&[
            ("message", message),
            ("trace", js.get(&state, "root")?),
            ("finish", js.record(&[("kind", js.string("stop"))])?),
            ("calls", js.array(&[])?),
            ("afterToolCallIds", js.array(&[])?),
            ("timing", js.string("standalone")),
        ])?;
        scope
            .wait_result(js.call(&hooks, "emitAssistantContent", &[round, js.get(&state, "emit")?]))
            .await
    }
}

fn reason<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let kind = js.opt_get(&js.get(state, "reason")?, "kind")?;
    let latest = js.get(state, "reason")?;
    let forced = if js.equal(&js.opt_get(&latest, "kind")?, &js.string("budget-exhausted")) {
        js.get(&js.get(state, "reason")?, "forcedFinalAnswer")?
    } else {
        js.boolean(false)
    };
    js.record(&[("kind", kind), ("forcedFinalAnswer", forced)])
}
