//! Terminal model outcomes. The host retains iterator, report and timer lifetimes.
use super::{Js, JsResult};

pub(super) fn outcome<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let host = js.get_static(args, "3")?;
    let facts = js.get_static(args, "2")?;
    match js.text(&js.get_static(args, "1")?).as_deref() {
        Some("failure") => failure(js, &host, &facts),
        Some("close") => close::start(js, host, facts, false),
        Some("interrupt") => close::start(js, host, facts, true),
        _ => Err(js.error("TypeError", "Unknown model outcome")),
    }
}
fn seal<J: Js>(js: J, host: &J::Value, seal: &J::Value, failure: J::Value) -> JsResult<J> {
    if !js.truthy(&js.opt_get_static(seal, "aborted")?) {
        return Ok(failure);
    }
    js.record_static(&[
        (
            "message",
            js.call_static(host, "messageOf", &[js.get_static(seal, "reason")?])?,
        ),
        ("code", js.string("RUNTIME_OPERATION_ABORTED")),
        ("sealed", js.boolean(true)),
    ])
}
fn timeout<J: Js>(js: J, host: &J::Value, error: &J::Value) -> JsResult<J, bool> {
    Ok(js.is_instance(error, &js.get_static(host, "ModelError")?)?
        && js.equal(&js.get_static(error, "code")?, &js.string("MODEL_TEARDOWN_TIMEOUT")))
}
fn report<J: Js>(js: J, host: &J::Value, active: &J::Value, snapshot: bool) -> JsResult<J> {
    let publication = js.get_static(active, "publication")?;
    if js.equal(&js.get_static(&publication, "kind")?, &js.string("direct")) {
        return Ok(js.undefined());
    }
    if snapshot {
        return js.call_static(
            host,
            "snapshotUnsettledModelCall",
            &[js.get_static(active, "iterator")?],
        );
    }
    js.get_static(&js.get_static(&publication, "handle")?, "report")
}
fn closed<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let rejection = get("rejection")?;
    let failed = !js.is_undefined(&rejection);
    let close = if failed {
        let error = js.get_static(&rejection, "error")?;
        if !timeout(js, host, &error)? {
            return Err(js.throw(error));
        }
        js.record_static(&[
            ("status", js.string("teardownTimedOut")),
            ("milliseconds", get("timeout")?),
        ])?
    } else {
        js.record_static(&[("status", js.string("closed"))])?
    };
    let receipt = js.record_static(&[("kind", js.string("modelClosed")), ("id", get("id")?), ("close", close)])?;
    js.record_static(&[
        ("receipt", receipt),
        (
            if failed { "report" } else { "pending" },
            report(js, host, &get("active")?, failed)?,
        ),
    ])
}
/// What the stream delivered but the engine has not seen. A value without a
/// JSON form cannot cross, so the engine then does without the tail.
fn tail<J: Js>(js: J, host: &J::Value, facts: &J::Value, active: &J::Value) -> JsResult<J> {
    let rest = js.get_static(&js.get_static(active, "cursor")?, "host")?;
    let [unread, late] = js.read_slots(&rest, ["unread", "late"])?;
    let tail = js.record_static(&[("unread", unread)])?;
    if !js.is_undefined(&late) {
        let error = js.get_static(&late, "error")?;
        if !js.is_undefined(&error) {
            let finish = failed_finish(js, host, facts, js.get_static(&error, "reason")?)?;
            js.set_static(&tail, "late", &finish)?;
        } else if js.truthy(&js.get_static(&late, "done")?) {
            js.set_static(&tail, "ended", &js.boolean(true))?;
        } else {
            js.set_static(&tail, "late", &js.get_static(&late, "value")?)?;
        }
    }
    Ok(match js.stringify(tail.clone()) {
        Ok(_) => tail,
        Err(_) => js.undefined(),
    })
}
fn interrupted<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let active = get("active")?;
    let publication = js.get_static(&active, "publication")?;
    let rejection = get("rejection")?;
    let mut result = get("failure")?;
    let mut value = get("report")?;
    let tail = tail(js, host, facts, &active)?;
    if !js.is_undefined(&rejection) {
        value = report(js, host, &active, true)?;
        result = seal(js, host, &get("seal")?, result)?;
        if timeout(js, host, &js.get_static(&rejection, "error")?)? {
            js.set_static(&result, "teardownExpired", &js.boolean(true))?;
            let marks = get("marks")?;
            if !js.nullish(&marks) {
                js.set_static(&marks, "teardownExpired", &js.boolean(true))?;
            }
        }
    }
    js.set_static(&result, "tail", &tail)?;
    if js.is_undefined(&value) {
        let timing = js.record_static(&[])?;
        js.spread(&timing, js.get_static(&publication, "timing")?)?;
        js.extend(&timing, &[("ended", get("stamp")?)])?;
        js.set_static(&result, "modelTiming", &timing)?;
    } else {
        let record = get("record")?;
        if !js.is_undefined(&record) {
            value = js.invoke(
                &record,
                &js.undefined(),
                &[value, js.get_static(&publication, "request")?],
            )?;
        }
        let pending = js.is_instance(&value, &js.global_value("Promise")?)?;
        js.set_static(&result, if pending { "pending" } else { "modelReport" }, &value)?;
    }
    Ok(result)
}

/// The finish chunk that stands for an error of the stream.
fn failed_finish<J: Js>(js: J, host: &J::Value, facts: &J::Value, error: J::Value) -> JsResult<J> {
    let failure = js.call_static(host, "normalizeModelFailure", &[error])?;
    let aborted = js.truthy(&js.get_static(&js.get_static(facts, "signal")?, "aborted")?);
    let reason = js.record_static(&[
        ("kind", js.string(if aborted { "aborted" } else { "error" })),
        ("failure", failure),
    ])?;
    js.record_static(&[("type", js.string("finish")), ("reason", reason)])
}

fn failure<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let chunks = get("chunks")?;
    let finish = failed_finish(js, host, facts, get("error")?)?;
    js.call_static(&chunks, "push", &[finish])?;
    js.record_static(&[
        ("kind", js.string("model")),
        ("id", get("id")?),
        ("chunks", chunks),
        ("eof", js.boolean(true)),
    ])
}

mod close;
fn failure_reason<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let reason = js.get_static(&get("signal")?, "reason")?;
    let message = if js.nullish(&reason) {
        js.string("model stream was aborted")
    } else {
        js.call_static(host, "messageOf", std::slice::from_ref(&reason))?
    };
    let code = js.call_static(host, "errorCodeOf", std::slice::from_ref(&reason))?;
    let failure = js.record_static(&[("message", message)])?;
    if !js.is_undefined(&code) {
        js.extend(&failure, &[("code", code.clone())])?;
    }
    let wrapper = js.new_instance("Error", &[js.string(""), js.record_static(&[("cause", reason)])?])?;
    let causes = js.get_static(&js.call_static(host, "safeErrorRecord", &[wrapper])?, "causeTypes")?;
    if !js.is_undefined(&causes) {
        js.extend(&failure, &[("causeTypes", causes)])?;
    }
    if js.is_undefined(&get("active")?) {
        seal(js, host, &get("seal")?, failure)
    } else {
        Ok(failure)
    }
}

/// JSON skips prototype getters. Read only the payload of the supplied chunk kind.
pub(super) fn inherited_chunk<J: Js>(js: J, chunk: J::Value) -> JsResult<J> {
    let kind = js.get_static(&chunk, "type")?;
    let keys: &[&str] = match js.text(&kind).as_deref() {
        Some("block-start") => &["index", "blockType"],
        Some("text-delta") => &["index", "text", "phase"],
        Some("reasoning-delta") => &["index", "text", "kind"],
        Some("image-delta") => &["index", "itemId", "data", "mediaType", "partialIndex"],
        Some("tool-call-delta") => &["index", "id", "name", "argumentsDelta"],
        Some("block-end") => &["index", "block"],
        Some("usage") => &["usage"],
        Some("usage-progress") => &["usage", "attemptId"],
        Some("finish") => &["reason", "replayState"],
        _ => return Ok(chunk),
    };
    let data = js.record_static(&[("type", kind)])?;
    for key in keys {
        js.set_static(&data, key, &js.get_static(&chunk, key)?)?;
    }
    Ok(data)
}
