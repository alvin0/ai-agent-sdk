use super::{Js, JsResult};
use crate::{js_glue::Type, team::member_support::FAILURE_REASONS};

pub(super) fn text<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    let value = js.opt_get(response, "text")?;
    Ok(if js.type_of(&value) == Type::String {
        value
    } else {
        js.string("")
    })
}

fn outcome<J: Js>(js: J, value: &J::Value, property: &str) -> JsResult<J> {
    js.opt_get(&js.get(value, "outcome")?, property)
}

pub(super) fn structured<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    if js.type_of(response) != Type::Object {
        return Ok(js.undefined());
    }
    let value = outcome(js, response, "completion")?;
    if js.nullish(&value) {
        js.get(response, "completion")
    } else {
        Ok(value)
    }
}

pub(in crate::js_glue) fn failure<J: Js>(js: J, response: &J::Value) -> JsResult<J> {
    if js.type_of(response) != Type::Object {
        return Ok(js.undefined());
    }
    let yes = js.boolean(true);
    if js.equal(&outcome(js, response, "yielded")?, &yes) || js.equal(&js.get(response, "yielded")?, &yes) {
        return Ok(js.undefined());
    }
    let reason = outcome(js, response, "reason")?;
    let reason = if js.nullish(&reason) {
        js.get(response, "stopReason")?
    } else {
        reason
    };
    let no = js.boolean(false);
    if js.equal(&outcome(js, response, "completed")?, &no)
        || js.equal(&js.get(response, "completed")?, &no)
        || reason_failed(js, &reason)?
    {
        return failure_message(js, response, &reason);
    }
    Ok(js.undefined())
}

fn reason_failed<J: Js>(js: J, reason: &J::Value) -> JsResult<J, bool> {
    // Preserve the independent reads performed by the original short-circuit checks.
    for kind in FAILURE_REASONS {
        if js.equal(&js.opt_get(reason, "kind")?, &js.string(kind)) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn failure_message<J: Js>(js: J, response: &J::Value, reason: &J::Value) -> JsResult<J> {
    let metadata = js.opt_get(&outcome(js, response, "reason")?, "failure")?;
    let message = js.opt_get(&metadata, "message")?;
    if js.type_of(&message) == Type::String {
        return Ok(message);
    }
    let kind = js.opt_get(reason, "kind")?;
    let kind = if js.nullish(&kind) {
        js.string("unknown")
    } else {
        js.global_call("String", &[kind])?
    };
    let concat = js.get(&js.get(&js.global_value("String")?, "prototype")?, "concat")?;
    js.invoke(
        &concat,
        &js.string("member run did not complete ("),
        &[kind, js.string(")")],
    )
}

pub(super) fn answered<J: Js>(js: J, member: &J::Value) -> JsResult<J> {
    let response = js.opt_call(&js.get(member, "session")?, "lastOutcome", &[])?;
    if !js.is_undefined(&response) {
        let error = failure(js, &response)?;
        js.set(member, "error", &error)?;
        write_outcome(js, member, [&response, &error], true)?;
    }
    Ok(js.undefined())
}

pub(in crate::js_glue) fn record_wake<J: Js>(js: J, member: &J::Value, response: &J::Value) -> JsResult<J> {
    js.set(member, "error", &js.undefined())?;
    let error = failure(js, response)?;
    js.set(member, "error", &error)?;
    write_outcome(js, member, [response, &error], false)?;
    Ok(error)
}

fn write_outcome<J: Js>(
    js: J,
    member: &J::Value,
    [response, error]: [&J::Value; 2],
    answered: bool,
) -> JsResult<J, ()> {
    let completed = js.is_undefined(error);
    let outcome = if completed {
        js.record(&[
            ("kind", js.string("completed")),
            ("text", outcome_text(js, response, answered)?),
        ])?
    } else {
        js.record(&[("kind", js.string("failed")), ("message", error.clone())])?
    };
    let completion = structured(js, response)?;
    if !js.is_undefined(&completion) {
        js.set(&outcome, "structured", &completion)?;
    }
    if !completed && !js.equal(&outcome_text(js, response, answered)?, &js.string("")) {
        js.set(&outcome, "text", &outcome_text(js, response, answered)?)?;
    }
    js.set(member, "outcome", &outcome)
}

fn outcome_text<J: Js>(js: J, response: &J::Value, answered: bool) -> JsResult<J> {
    if answered {
        js.get(response, "text")
    } else {
        text(js, response)
    }
}
