use super::{Js, JsResult};
use crate::run_engine::{AttemptStatus, host_plan::accounting::AccountHook};

pub(super) fn approval_status<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let answer = js.get_static(args, "1")?;
    let failed = js.truthy(&js.get_static(args, "2")?);
    let aborted = js.truthy(&js.get_static(args, "3")?);
    let status = AttemptStatus::approval(failed, js.equal(&answer, &js.string("abort")), aborted);
    Ok(js.string(status.label()))
}

fn take<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let id = js.get_static(state, "operation")?;
    js.set_static(state, "operation", &js.undefined())?;
    Ok(id)
}

pub(super) fn fail<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.get_static(args, "1")?;
    finish_hook(js, &state, "error", js.get_static(args, "2")?)?;
    let id = take(js, &state)?;
    if !js.is_undefined(&id) {
        let status = AttemptStatus::turn_failure(true, js.truthy(&js.get_static(args, "3")?)).label();
        let data = js.record_static(&[("error", js.get_static(args, "2")?)])?;
        js.call_static(
            &js.get_static(&state, "port")?,
            "endOperation",
            &[id, js.string(status), data],
        )?;
    }
    Ok(js.undefined())
}

pub(super) fn publish<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.get_static(args, "1")?;
    let packet = js.get_static(args, "2")?;
    let failure = js.get_static(&packet, "failure")?;
    let kind = js.text(&js.opt_get_static(&failure, "kind")?);
    let failure = AccountHook::hook_result(Some(failure), kind.as_deref() == Some("host-failure"))
        .unwrap_or_else(|| js.undefined());
    let status = AttemptStatus::turn_failure(!js.nullish(&failure), false).label();
    finish_hook(js, &state, status, failure)?;
    let events = js.get_static(&packet, "events")?;
    if js.nullish(&events) {
        begin_effect(js, &state, &packet)?;
        return Ok(packet);
    }
    let port = js.get_static(&state, "port")?;
    for event in js.elements(&events)? {
        match js.text(&js.get_static(&event, "type")?).as_deref() {
            Some("agent-start") => {
                let mode = js.text(&js.get_static(&event, "mode")?);
                let deep = matches!(mode.as_deref(), Some("deep" | "deep-human-in-loop"));
                js.set_static(&state, "deep", &js.boolean(deep))?;
            }
            Some("turn-start") => {
                js.set_static(&state, "checked", &js.boolean(false))?;
                let data = js.record_static(&[
                    ("turn", js.get_static(&event, "turn")?),
                    ("model", js.get_static(&state, "model")?),
                ])?;
                let id = js.call_static(
                    &port,
                    "startOperation",
                    &[js.string("turn"), js.record_static(&[("data", data)])?],
                )?;
                js.set_static(&state, "operation", &id)?;
            }
            Some("turn-end") => {
                check_completion(js, &state)?;
                let id = take(js, &state)?;
                if !js.is_undefined(&id) {
                    finish(js, &port, id, &js.get_static(&event, "outcome")?)?;
                }
            }
            _ => {}
        }
    }
    begin_effect(js, &state, &packet)?;
    Ok(packet)
}

fn begin_effect<J: Js>(js: J, state: &J::Value, packet: &J::Value) -> JsResult<J, ()> {
    let effects = js.opt_get_static(&js.get_static(packet, "step")?, "effects")?;
    let effect = js.opt_get_static(&effects, "0")?;
    let kind = js.text(&js.opt_get_static(&effect, "kind")?);
    let terminal = if kind.as_deref() == Some("terminalHook") {
        js.text(&js.get_static(&effect, "hook")?)
    } else {
        None
    };
    let hook = AccountHook::select(kind.as_deref().unwrap_or_default(), terminal.as_deref());
    if hook.checks() {
        js.set_static(state, "checked", &js.boolean(true))?;
    }
    match hook {
        AccountHook::AfterCheckpoint => js.set_static(state, "toolCheckpoint", &js.boolean(true)),
        AccountHook::Open(name) => begin_hook(js, state, js.string(name)),
        AccountHook::None => Ok(()),
    }
}

fn begin_hook<J: Js>(js: J, state: &J::Value, name: J::Value) -> JsResult<J, ()> {
    let input = js.record_static(&[("data", js.record_static(&[("name", name)])?)])?;
    let id = js.call_static(
        &js.get_static(state, "port")?,
        "startOperation",
        &[js.string("hook"), input],
    )?;
    js.set_static(state, "hook", &id)
}

fn finish_hook<J: Js>(js: J, state: &J::Value, status: &str, error: J::Value) -> JsResult<J, ()> {
    if js.truthy(&js.get_static(state, "toolCheckpoint")?) {
        js.set_static(state, "toolCheckpoint", &js.boolean(false))?;
        begin_hook(js, state, js.string("checkpoint"))?;
    }
    let id = js.get_static(state, "hook")?;
    if js.is_undefined(&id) {
        return Ok(());
    }
    js.set_static(state, "hook", &js.undefined())?;
    let mut args = vec![id, js.string(status)];
    if !js.nullish(&error) {
        args.push(js.record_static(&[("error", error)])?);
    }
    js.call_static(&js.get_static(state, "port")?, "endOperation", &args)?;
    Ok(())
}

fn check_completion<J: Js>(js: J, state: &J::Value) -> JsResult<J, ()> {
    let deep = js.truthy(&js.get_static(state, "deep")?);
    if let Some(name) = AccountHook::complete(deep, deep && js.truthy(&js.get_static(state, "checked")?)) {
        begin_hook(js, state, js.string(name))?;
        finish_hook(js, state, "success", js.undefined())?;
    }
    Ok(())
}

fn finish<J: Js>(js: J, port: &J::Value, id: J::Value, outcome: &J::Value) -> JsResult<J, ()> {
    let reason = js.get_static(outcome, "reason")?;
    let kind = js.get_static(&reason, "kind")?;
    let label = js.text(&kind);
    let status = AttemptStatus::turn_failure(label.as_deref() == Some("error"), label.as_deref() == Some("aborted"));
    let (reason, failure) = match status {
        AttemptStatus::Error => {
            let failure = js.get_static(&reason, "failure")?;
            let copy = js.object()?;
            js.spread(&copy, failure.clone())?;
            (js.record_static(&[("kind", kind), ("failure", copy)])?, Some(failure))
        }
        _ => (reason, None),
    };
    let data = js.record_static(&[
        ("reason", reason),
        ("steps", js.get_static(outcome, "steps")?),
        ("toolCalls", js.get_static(outcome, "toolCalls")?),
    ])?;
    let input = js.record_static(&[("data", data)])?;
    if let Some(failure) = failure {
        js.extend(&input, &[("error", failure.clone())])?;
    }
    js.call_static(port, "endOperation", &[id, js.string(status.label()), input])?;
    Ok(())
}
