use super::{Js, JsResult};

fn take<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let id = js.get_static(state, "operation")?;
    js.set_static(state, "operation", &js.undefined())?;
    Ok(id)
}

pub(super) fn fail<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let state = js.get_static(args, "1")?;
    let id = take(js, &state)?;
    if !js.is_undefined(&id) {
        let status = if js.truthy(&js.get_static(args, "3")?) {
            "aborted"
        } else {
            "error"
        };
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
    let events = js.get_static(&packet, "events")?;
    if js.nullish(&events) {
        return Ok(packet);
    }
    let port = js.get_static(&state, "port")?;
    for event in js.elements(&events)? {
        match js.text(&js.get_static(&event, "type")?).as_deref() {
            Some("turn-start") => {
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
                let id = take(js, &state)?;
                if !js.is_undefined(&id) {
                    finish(js, &port, id, &js.get_static(&event, "outcome")?)?;
                }
            }
            _ => {}
        }
    }
    Ok(packet)
}

fn finish<J: Js>(js: J, port: &J::Value, id: J::Value, outcome: &J::Value) -> JsResult<J, ()> {
    let reason = js.get_static(outcome, "reason")?;
    let kind = js.get_static(&reason, "kind")?;
    let (status, reason, failure) = match js.text(&kind).as_deref() {
        Some("error") => {
            let failure = js.get_static(&reason, "failure")?;
            let copy = js.object()?;
            js.spread(&copy, failure.clone())?;
            (
                "error",
                js.record_static(&[("kind", kind), ("failure", copy)])?,
                Some(failure),
            )
        }
        Some("aborted") => ("aborted", reason, None),
        _ => ("success", reason, None),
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
    js.call_static(port, "endOperation", &[id, js.string(status), input])?;
    Ok(())
}
