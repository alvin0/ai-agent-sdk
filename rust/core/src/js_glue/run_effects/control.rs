//! Complete a single team reservation before surfacing a host exception.
use super::{Js, JsResult};

pub(super) fn perform<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "1")?;
    let packet = js.get_static(&host, "packet")?;
    let get = |k| js.get_static(&packet, k);
    let signal = js.get_static(&host, "signal")?;
    match js.text(&get("kind")?).as_deref() {
        Some("cancel") => {
            let cancel = js.get_static(&host, "cancel")?;
            if !js.truthy(&cancel) {
                return Err(js.error("Error", "Missing team cancellation capability"));
            }
            js.invoke(
                &cancel,
                &host,
                &[
                    js.get_static(&get("command")?, "target")?,
                    js.undefined(),
                    js.boolean(true),
                ],
            )
        }
        Some("preparing") => {
            let prepare = js.get_static(&host, "prepare")?;
            if !js.truthy(&prepare) {
                return Err(js.error("Error", "Missing team setup capability"));
            }
            js.invoke(&prepare, &host, &[get("targets")?, signal])
        }
        _ => js.call_static(&host, "wait", &[get("targets")?, get("remainingMs")?, signal]),
    }
}

pub(super) fn settle<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "1")?;
    let packet = js.get_static(args, "2")?;
    let signal = js.get_static(&host, "signal")?;
    let failure = js.get_static(args, "3")?;
    let kind = js.text(&js.get_static(&packet, "kind")?);
    let mut propagate = !js.is_undefined(&failure);
    let reply = if kind.as_deref() == Some("cancel") {
        let id = js.get_static(&js.get_static(&packet, "command")?, "cancellation")?;
        js.record_static(&[("kind", js.string("closed")), ("cancellation", id)])?
    } else {
        let preparing = kind.as_deref() == Some("preparing");
        let wake = js.get_static(args, "4")?;
        let outcome = if js.truthy(&js.get_static(&signal, "aborted")?) {
            propagate = false;
            js.string("cancelled")
        } else if propagate {
            js.string("failed")
        } else if !preparing && matches!(js.text(&wake).as_deref(), Some("timedOut" | "interrupted")) {
            wake
        } else {
            js.string("progress")
        };
        js.record_static(&[
            ("kind", js.string(if preparing { "setup" } else { "wait" })),
            ("effect", js.get_static(&packet, "effect")?),
            ("wake", outcome),
        ])?
    };
    let next = js.call_static(&host, "resume", &[reply])?;
    js.set_static(&host, "packet", &next)?;
    if propagate {
        return Err(js.throw(js.get_static(&failure, "cause")?));
    }
    let preserve = js.equal(&js.get_static(&next, "kind")?, &js.string("complete"))
        && js.equal(&js.get_static(&next, "preserveOnAbort")?, &js.boolean(true));
    if !preserve && js.truthy(&js.get_static(&signal, "aborted")?) {
        js.call_static(&signal, "throwIfAborted", &[])?;
    }
    Ok(js.undefined())
}

pub(super) fn complete<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let result = js.get_static(args, "1")?;
    let error = js.get_static(&result, "error")?;
    if js.equal(&error, &js.null()) {
        return js.get_static(&result, "value");
    }
    let code = js.get_static(&error, "code")?;
    let message = js.get_static(&error, "message")?;
    let value = match js.text(&code).as_deref() {
        Some("INVALID_ARGUMENTS") => js.new_instance("TypeError", &[message])?,
        Some(name) if name.starts_with("TEAM_") => js.construct(&js.get_static(args, "2")?, &[message, code])?,
        _ => js.new_instance("Error", &[message])?,
    };
    Err(js.throw(value))
}
