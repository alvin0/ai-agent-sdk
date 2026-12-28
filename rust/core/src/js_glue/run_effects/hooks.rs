use super::{Js, JsResult, Type};
use crate::js_glue::{callback::bind_callback, hook_decision};

pub(super) fn immediate<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let effect = js.get_static(args, "1")?;
    let direct = js.get_static(args, "2")?;
    let action = js.text(&js.get_static(&effect, "kind")?).unwrap_or_default();
    let get = |key| js.get_static(&effect, key);
    let required = |name, missing| {
        let callback = js.opt_get_static(&direct, name)?;
        if js.is_undefined(&callback) {
            return Err(js.error("Error", missing));
        }
        Ok(callback)
    };
    let (kind, key, result) = match action.as_str() {
        "terminalRecovery" => {
            let render = || {
                let hooks = js.opt_get_static(&direct, "hooks")?;
                js.opt_call(&hooks, "onTerminalRecovery", &[get("context")?])
            };
            ("terminalRecovered", "formatted", render())
        }
        "validateOutput" => {
            let callback = required("validateOutput", "Missing output validator")?;
            let validate = || {
                let input = js.call_static(&js.global_value("JSON")?, "parse", &[get("text")?])?;
                js.invoke(&callback, &js.undefined(), &[input])
            };
            ("outputValidated", "valid", validate())
        }
        "renderToolError" => {
            let callback = required("renderToolError", "Missing tool error renderer")?;
            let render = || js.invoke(&callback, &js.undefined(), &[js.freeze_object(get("failure")?)?]);
            ("toolErrorRendered", "text", render())
        }
        "finalPrompt" | "finalConfirmed" => {
            let caller = required("finalize", "Missing finalize callbacks")?;
            return finalize(js, &caller, &effect);
        }
        _ => return Err(js.error("TypeError", "Unknown immediate callback")),
    };
    let value = match result {
        Ok(_) if key == "valid" => js.boolean(true),
        Ok(v) if js.type_of(&v) == Type::String => v,
        other => {
            if let Err(e) = other {
                js.caught(e)?;
            }
            match key {
                "valid" => js.boolean(false),
                "formatted" => js.null(),
                _ => js.undefined(),
            }
        }
    };
    js.record_static(&[("kind", js.string(kind)), ("id", get("id")?), (key, value)])
}

/// Ask the caller of a turn about an answer that has to be confirmed. Its error ends the run.
fn finalize<J: Js>(js: J, caller: &J::Value, effect: &J::Value) -> JsResult<J> {
    let [kind, id, text, reason] = js.read_slots(effect, ["kind", "id", "text", "reason"])?;
    let confirms = js.equal(&kind, &js.string("finalConfirmed"));
    let (kind, answer) = if confirms {
        let confirmed = js.call_static(caller, "confirmed", &[])?;
        let confirmed = js.equal(&confirmed, &js.boolean(true));
        ("finalConfirmed", ("confirmed", js.boolean(confirmed)))
    } else {
        let forced = js.record_static(&[("text", text), ("reason", reason)])?;
        let message = js.call_static(caller, "prompt", &[forced])?;
        ("finalPrompted", ("message", message))
    };
    js.record_static(&[("kind", js.string(kind)), ("id", id), answer])
}

pub(super) fn start<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "1")?;
    let h = |key| js.get_static(&host, key);
    let effect = h("effect")?;
    let action = js.text(&js.get_static(&effect, "kind")?).unwrap_or_default();
    let direct = h("direct")?;
    let hooks = js.opt_get_static(&direct, "hooks")?;
    let (key, receipt, missing) = hook_name(js, action.as_str(), &effect)?;
    let mut callback = js.opt_get(&hooks, &key)?;
    if js.is_undefined(&callback) && !js.nullish(&hooks) {
        callback = js.entry("removedTurnHook", |js, _| Ok(js.undefined()))?;
    }
    let terminal = receipt == "terminalDecision";
    let outcome = if terminal {
        js.opt_get_static(&h("context")?, "turnOutcome")?
    } else {
        js.undefined()
    };
    if js.is_undefined(&callback) || js.is_undefined(&h("snapshot")?) || terminal && js.is_undefined(&outcome) {
        return Err(js.error("Error", missing));
    }
    js.set_static(&host, "callback", &callback)?;
    js.set_static(&host, "outcome", &outcome)?;
    if receipt == "stepDecision" && js.truthy(&js.opt_get_static(&direct, "inlineStream")?) {
        js.invoke(&h("entered")?, &js.undefined(), &[])?;
    }
    let mut params = vec![bind_callback(js, &host, move |[host, signal, _]| {
        invoke(js, host, signal)
    })?];
    if terminal {
        let signal = h("signal")?;
        params.push(if js.truthy(&js.get_static(&signal, "aborted")?) {
            js.get_static(&js.new_instance("AbortController", &[])?, "signal")?
        } else {
            signal
        });
    }
    let pending = js.invoke(&h("invoke")?, &js.undefined(), &params)?;
    let complete = bind_callback(js, &host, move |[host, value, _]| {
        let decision = terms(js, &host, receipt, &value)?;
        let effect = js.get_static(&host, "effect")?;
        let id = js.get_static(&effect, "id")?;
        let failed = receipt == "retryDecision" && js.equal(&decision, &js.string("fail"));
        let mut fields = vec![("kind", js.string(receipt)), ("id", id), ("decision", decision)];
        if failed {
            fields.push(("failure", js.get_static(&effect, "failure")?));
        }
        if terminal {
            let text = js.get_static(&js.get_static(&host, "outcome")?, "text")?;
            if js.type_of(&text) == Type::String {
                fields.push(("text", text));
            }
        } else {
            fields.push(("events", js.get_static(&host, "events")?));
        }
        js.record_static(&fields)
    })?;
    js.record_static(&[("pending", pending), ("complete", complete)])
}

/// Read the parts of a hook answer that can still change the run.
fn terms<J: Js>(js: J, host: &J::Value, receipt: &str, value: &J::Value) -> JsResult<J> {
    if receipt == "retryDecision" {
        // Only the string itself asks for a retry. JSON can turn an object into it.
        let retry = js.equal(value, &js.string("retry"));
        return Ok(js.string(if retry { "retry" } else { "fail" }));
    }
    if js.nullish(value) {
        return Ok(js.null());
    }
    if receipt == "stepDecision" {
        return hook_decision::step(js, value);
    }
    if js.truthy(&js.get_static(&js.get_static(host, "signal")?, "aborted")?) {
        return Ok(js.null());
    }
    let extends = js.truthy(&js.get_static(&js.get_static(host, "effect")?, "canContinue")?);
    let words = if extends {
        hook_decision::TERMINAL
    } else {
        hook_decision::FINAL
    };
    hook_decision::read(js, value, words)
}

fn invoke<J: Js>(js: J, host: J::Value, signal: J::Value) -> JsResult<J> {
    let h = |key| js.get_static(&host, key);
    let effect = h("effect")?;
    let get = |key| js.get_static(&effect, key);
    let freeze = |v| js.invoke(&h("deepFreeze")?, &js.undefined(), &[v]);
    let action = js.text(&get("kind")?).unwrap_or_default();
    let terminal = action == "terminalHook";
    let mut fields = Vec::new();
    if terminal {
        fields.push(("outcome", h("outcome")?));
    } else {
        fields.extend([("turn", get("turn")?), ("step", get("step")?)]);
        if action == "beforeStep" {
            fields.extend([("workStep", get("workStep")?), ("messages", freeze(get("messages")?)?)]);
        } else {
            fields.extend([
                ("consecutiveFailures", get("consecutiveFailures")?),
                ("retries", get("retries")?),
                ("failure", get("failure")?),
            ]);
        }
    }
    fields.push(("snapshot", freeze(h("snapshot")?)?));
    if terminal {
        fields.push(("canContinue", get("canContinue")?));
    }
    fields.push(("signal", signal));
    if action == "beforeStep" {
        let stage = get("stage")?;
        fields.push((
            "phase",
            if js.nullish(&stage) {
                js.string("standard")
            } else if js.equal(&stage, &js.string("forcedFinal")) {
                js.string("forced-final")
            } else {
                stage
            },
        ));
    }
    let input = js.record_static(&fields)?;
    js.spread(&input, js.invoke(&h("logger")?, &js.undefined(), &[])?)?;
    if action == "beforeStep" && js.truthy(&js.opt_get_static(&h("context")?, "finalizing")?) {
        js.extend(&input, &[("finalizing", js.boolean(true))])?;
    }
    if !terminal {
        js.extend(&input, &[("emit", h("emit")?)])?;
    }
    js.invoke(&h("callback")?, &js.opt_get_static(&h("direct")?, "hooks")?, &[input])
}

pub(super) fn batch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let args = args.clone();
    crate::js_glue::promise::promise(js, move |scope| async move {
        let invoke = js.truthy(&js.get_static(&js.get_static(&args, "2")?, "invoke")?);
        let pending = if invoke {
            let handles = js.get_static(&args, "1")?;
            let hooks = js.get_static(&js.get_static(&handles, "direct")?, "hooks")?;
            js.opt_call(
                &hooks,
                "afterToolBatch",
                &[js.get_static(&args, "3")?, js.get_static(&args, "4")?],
            )?
        } else {
            js.undefined()
        };
        // Both the session and its lifecycle adapter await the optional callback.
        let args = if !invoke {
            let (frame, _) = scope.wait_bound(pending, args).await?;
            scope.wait_bound(js.undefined(), frame).await?.0
        } else if js.is_undefined(&pending) {
            args
        } else {
            scope.wait_bound(pending, args).await?.0
        };
        let at = |k| js.get_static(&args, k);
        let [handles, effect] = js.read_slots(&args, ["1", "2"])?;
        let wave = js.get_static(&effect, "hook")?;
        if js.nullish(&wave) {
            return Ok(js.undefined());
        }
        let payload = js.record_static(&[("calls", at("3")?)])?;
        js.spread(&payload, js.get_static(&effect, "position")?)?;
        js.call_static(&handles, "resultWave", &[wave, payload, at("4")?])
    })
}

pub(super) fn teardown<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let ms = js.opt_get_static(&js.get_static(args, "1")?, "modelTeardownMs")?;
    if js.nullish(&ms) {
        js.get_static(args, "2")
    } else {
        Ok(ms)
    }
}

fn hook_name<J: Js>(js: J, action: &str, effect: &J::Value) -> JsResult<J, (String, &'static str, &'static str)> {
    Ok(match action {
        "beforeStep" => (
            "beforeStep".into(),
            "stepDecision",
            "Missing beforeStep capability or snapshot",
        ),
        "requestError" => (
            "onRequestError".into(),
            "retryDecision",
            "Missing onRequestError capability or snapshot",
        ),
        _ => (
            js.text(&js.get_static(effect, "hook")?).unwrap_or_default(),
            "terminalDecision",
            "Missing turn completion capability or outcome",
        ),
    })
}

pub(super) fn lifecycle_admission<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let direct = js.get_static(args, "1")?;
    let lifecycle = js.opt_get_static(&direct, "lifecycle")?;
    if js.is_undefined(&lifecycle) {
        return Err(js.error("Error", "Missing lifecycle admission capability"));
    }
    let at = |k| js.get_static(args, k);
    let timing = js.opt_get_static(&at("4")?, "hookTiming")?;
    if js.is_undefined(&timing) {
        return js.invoke(
            &at("5")?,
            &js.undefined(),
            &[
                lifecycle,
                at("2")?,
                at("3")?,
                js.get_static(&direct, "lifecycleIdentity")?,
            ],
        );
    }
    let data = js.array(&[at("5")?, lifecycle, at("2")?, direct])?;
    let admit = bind_callback(js, &data, move |[data, signal, _]| {
        let get = |k| js.get_static(&data, k);
        js.invoke(
            &get("0")?,
            &js.undefined(),
            &[
                get("1")?,
                get("2")?,
                signal,
                js.get_static(&get("3")?, "lifecycleIdentity")?,
            ],
        )
    })?;
    js.invoke(&at("6")?, &js.undefined(), &[at("3")?, timing, admit])
}

pub(super) fn sources<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let direct = at("1")?;
    let skills = at("2")?;
    let mut snapshot = js.opt_call(&direct, "prepareToolSources", &[at("3")?])?;
    if js.nullish(&snapshot) {
        if js.is_undefined(&skills) {
            return Err(js.error("Error", "Missing tool-source snapshot capability"));
        }
        snapshot = js.record_static(&[
            ("tools", js.array(&[])?),
            ("references", js.array(&[])?),
            ("requestLimit", js.get_static(&skills, "requestLimit")?),
        ])?;
    }
    if !js.is_undefined(&direct) && !js.is_undefined(&skills) {
        js.set_static(&direct, "forcedSystem", &js.get_static(&skills, "forcedSystem")?)?;
    }
    let get = |k| js.get_static(&snapshot, k);
    let tools = js.call_static(&at("4")?, "concat", &[get("tools")?])?;
    js.invoke(&at("5")?, &js.undefined(), &[tools])?;
    let registrations = js.invoke(&at("6")?, &js.undefined(), &[get("tools")?])?;
    let row = js.record_static(&[
        ("tools", registrations),
        ("references", get("references")?),
        ("requestLimit", get("requestLimit")?),
    ])?;
    js.record_static(&[
        ("kind", js.string("toolSourcesPrepared")),
        ("id", at("7")?),
        ("snapshot", row),
    ])
}

pub(super) fn wave<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let at = |k| js.get_static(args, k);
    let direct = at("1")?;
    let life = js.opt_get_static(&direct, "lifecycle")?;
    if js.is_undefined(&life) {
        return Err(js.error("Error", "Missing lifecycle callback registry"));
    }
    let mut identity = js.get_static(&direct, "lifecycleIdentity")?;
    if js.nullish(&identity) {
        identity = js.record_static(&[
            ("conversationId", js.get_static(&direct, "conversationId")?),
            ("runId", js.get_static(&direct, "runId")?),
        ])?;
    }
    let payload = js.object()?;
    let source = at("3")?;
    let clock = js.get_static(&source, "toolClock")?;
    if js.is_undefined(&clock) {
        js.spread(&payload, source)?;
    } else {
        js.spread(&payload, js.get_static(&source, "fields")?)?;
        let result = js.get_static(&payload, "result")?;
        if js.truthy(&js.get_static(&result, "isError")?) {
            js.set_static(&payload, "error", &js.get_static(&result, "error")?)?;
        }
        if let (Some(start), Some(end)) = (
            js.numeric(&js.get_static(&clock, "start")?),
            js.numeric(&js.get_static(&clock, "end")?),
        ) {
            js.set_static(&payload, "durationMs", &js.number(end - start))?;
        }
    }
    if !js.is_undefined(&js.get_static(&identity, "conversationId")?) {
        js.spread(&payload, identity)?;
    }
    let signal = at("4")?;
    let background = js.get_static(&life, "signal")?;
    let options = js.record_static(&[
        ("wave", at("2")?),
        ("payload", payload),
        ("foreground", signal.clone()),
        ("background", if js.nullish(&background) { signal } else { background }),
        ("awaitForegroundTeardown", js.boolean(false)),
        ("retain", at("5")?),
        ("completeBackground", js.get_static(&life, "completeBackground")?),
    ])?;
    js.invoke(
        &at("6")?,
        &js.undefined(),
        &[js.get_static(&life, "callbacks")?, options],
    )
}
