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
fn interrupted<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let active = get("active")?;
    let publication = js.get_static(&active, "publication")?;
    let rejection = get("rejection")?;
    let mut result = get("failure")?;
    let mut value = get("report")?;
    if !js.is_undefined(&rejection) {
        value = report(js, host, &active, true)?;
        result = seal(js, host, &get("seal")?, result)?;
        if timeout(js, host, &js.get_static(&rejection, "error")?)? {
            js.set_static(&result, "teardownExpired", &js.boolean(true))?;
        }
    }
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

fn failure<J: Js>(js: J, host: &J::Value, facts: &J::Value) -> JsResult<J> {
    let get = |k| js.get_static(facts, k);
    let failure = js.call_static(host, "normalizeModelFailure", &[get("error")?])?;
    let aborted = js.truthy(&js.get_static(&get("signal")?, "aborted")?);
    let reason = js.record_static(&[
        ("kind", js.string(if aborted { "aborted" } else { "error" })),
        ("failure", failure),
    ])?;
    let chunks = get("chunks")?;
    js.call_static(
        &chunks,
        "push",
        &[js.record_static(&[("type", js.string("finish")), ("reason", reason)])?],
    )?;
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
    let code = js.call_static(host, "errorCodeOf", &[reason])?;
    let failure = js.record_static(&[("message", message)])?;
    if !js.is_undefined(&code) {
        js.extend(&failure, &[("code", code.clone())])?;
    }
    if js.is_undefined(&get("active")?) {
        seal(js, host, &get("seal")?, failure)
    } else {
        Ok(failure)
    }
}
