use super::{Js, JsResult, Type};

pub(super) fn checkpoint<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let handles = js.get_static(args, "1")?;
    let effect = js.get_static(args, "2")?;
    let slot = js.get_static(&effect, "slot")?;
    let id = js.get_static(&effect, "id")?;
    let result = js.get_static(args, "3")?;
    let reply = js.record_static(&[("kind", js.string("toolCheckpoint")), ("id", id.clone())])?;
    if js.equal(&js.opt_get_static(&result, "kind")?, &js.string("expired")) {
        js.call_static(&handles, "retireTimer", std::slice::from_ref(&slot))?;
        js.call_static(&handles, "forget", &[slot])?;
        return js.record_static(&[("kind", js.string("toolDeadline")), ("id", id)]);
    }
    js.call_static(
        &handles,
        "remember",
        &[js.get_static(&effect, "args")?, js.get_static(args, "4")?],
    )?;
    Ok(reply)
}

pub(super) fn checkpoint_failure<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let handles = js.get_static(args, "1")?;
    let effect = js.get_static(args, "2")?;
    let cause = js.get_static(args, "3")?;
    let host = js.get_static(args, "4")?;
    js.call_static(&handles, "forget", &[js.get_static(&effect, "slot")?])?;
    if js.is_instance(&cause, &js.get_static(&host, "ToolError")?)?
        && js.equal(&js.get_static(&cause, "code")?, &js.string("TOOL_TEARDOWN_TIMEOUT"))
    {
        return Err(js.throw(cause));
    }
    let diagnostic = crate::js_glue::tool_flow::diagnostic(js, &cause, &host)?;
    let failure = js.call_static(&host, "messageOf", &[cause])?;
    js.record_static(&[
        ("kind", js.string("toolCheckpoint")),
        ("id", js.get_static(&effect, "id")?),
        ("failure", failure),
        ("diagnostic", diagnostic),
    ])
}

pub(super) fn model<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let prepared = js.get_static(args, "1")?;
    if !js.equal(&js.opt_get_static(&prepared, "id")?, &js.get_static(args, "2")?) {
        return Err(js.error("Error", "Missing checkpointed model request"));
    }
    js.get_static(&prepared, "input")
}

pub(super) fn spill<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let saved = js.get_static(args, "2")?;
    let notice_bytes = js.get_static(&saved, "bytes")?;
    let notice = js.invoke(&js.global_value("String")?, &js.undefined(), &[notice_bytes])?;
    let mut fields = vec![("noticeBytes", notice)];
    for name in ["retrieval", "locator"] {
        let value = js.get_static(&saved, name)?;
        fields.push((
            name,
            if js.type_of(&value) == Type::String {
                value
            } else {
                js.null()
            },
        ));
    }
    // The store can report a different byte count for the retained record.
    let bytes = js.get_static(&saved, "bytes")?;
    fields.push((
        "bytes",
        if js.type_of(&bytes) == Type::Number {
            bytes
        } else {
            js.null()
        },
    ));
    js.record_static(&[
        ("kind", js.string("toolOutputSpilled")),
        ("id", js.get_static(args, "1")?),
        ("record", js.record_static(&fields)?),
    ])
}
