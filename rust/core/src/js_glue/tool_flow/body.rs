use super::*;

pub(in crate::js_glue) fn classify<J: Js>(js: J, [tool, args, _]: [J::Value; 3]) -> JsResult<J> {
    let classify = || {
        let f = js.get_static(&tool, "isConcurrencySafe")?;
        if js.is_undefined(&f) {
            return Ok(js.boolean(flag("/callbacks/unclassified")));
        }
        // int32y tool-execution-result.ts:15
        js.call_labeled(&f, ("call", "classify.call"), &[tool, args])
    };
    Ok(js.boolean(classify().is_ok_and(|v| js.equal(&v, &js.boolean(true)))))
}

pub(in crate::js_glue) fn outcome<J: Js>(js: J, [receipt, _, _]: [J::Value; 3]) -> JsResult<J> {
    let kind = js.get_object_static(&receipt, "kind")?;
    if js.equal(&kind, &js.string("result")) {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/result"))),
            ("result", js.get_object_static(&receipt, "result")?),
        ])
    } else if js.equal(&kind, &js.string(label("/callbacks/fault"))) {
        reply::relabel(js, &receipt, label("/callbacks/outcome/fault"))
    } else {
        Ok(receipt)
    }
}

pub(super) fn add<J: Js>(js: J, [input, _, _]: [J::Value; 3]) -> JsResult<J> {
    if js.type_of(&input) == Type::String {
        js.array(&[js.record_static(&[("type", js.string("text")), ("text", input)])?])
    } else {
        Ok(input)
    }
}

pub(super) fn render<J: Js>(js: J, [state, value, expired]: [J::Value; 3]) -> JsResult<J> {
    use crate::run_engine::host_plan::render::Render;
    let inspect = || {
        if js.is_undefined(&value) {
            return Ok(0);
        }
        let host = js.get_static(&state, "host")?;
        descriptor_facts(js, &host, &value)
    };
    let observed = || {
        let tool = js.get_static(&state, "tool")?;
        Ok(js.has(&tool, "render")? || js.has(&tool, "meta")?)
    };
    match Render::returned(js.truthy(&expired), observed, inspect)? {
        Render::Content => Ok(js.undefined()),
        Render::Cancelled => {
            let detail = js.record_static(&[
                ("code", js.string(label("/cancelled/code"))),
                ("message", js.string(label("/cancelled/message"))),
            ])?;
            js.record_static(&[("error", detail)])
        }
        Render::Metadata(facts) => {
            let [host, tool] = js.read_slots(&state, ["host", "tool"])?;
            let name = js.call_static(&host, "name", std::slice::from_ref(&tool))?;
            let result = js.record_static(&[("facts", js.number(f64::from(facts))), ("uncapturedTool", name)])?;
            prepare::from_body(js, &host, &state, &result)?;
            Ok(result)
        }
    }
}

pub(super) fn authored<J: Js>(js: J, [state, result, reply]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&js.get_static(&reply, "failed")?) {
        if js.truthy(&js.get_static(&result, "renderedValue")?) {
            js.write_slot(&result, "value", &js.undefined())?;
        }
        js.write_slot(
            &result,
            "concludesTurn",
            &js.get_object_static(&state, "concludesTurn")?,
        )?;
        let message = prepare::message(js, js.get_static(&reply, "cause")?)?;
        js.write_slot(&result, "renderError", &message)?;
        return Ok(result);
    }
    let host = js.get_static(&state, "host")?;
    let [rendered, content, meta, object] = js.read_slots(&reply, ["rendered", "content", "meta", "object"])?;
    match reply::authored(js, &host, &meta, js.truthy(&rendered).then_some(content)) {
        Ok(content) => {
            js.write_slot(&result, "content", &content)?;
            js.write_slot(&result, "meta", &meta)?;
            if js.truthy(&object) {
                js.set_static(&result, "objectMeta", &js.boolean(true))?;
            }
        }
        Err(error) => reply::unshared(js, (&host, &result), meta, error)?,
    }
    Ok(result)
}

pub(super) fn execute<J: Js>(js: J, [prepared, frame, host]: [J::Value; 3]) -> JsResult<J> {
    js.call_static(&host, "execute", &[prepared, frame])
}

pub(super) fn run<J: Js>(js: J, prepared: J::Value, host: J::Value, frame: [J::Value; 6]) -> JsResult<J> {
    execute(js, [prepared, js.array(&frame)?, host])
}
