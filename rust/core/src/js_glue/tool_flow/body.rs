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

pub(super) fn render<J: Js>(js: J, [state, value, _]: [J::Value; 3]) -> JsResult<J> {
    let fields = js.read_slots(&state, ["expired", "host", "tool", "args"])?;
    finish(js, state, value, fields)
}

fn object_meta<J: Js>(js: J, meta: Option<&J::Value>) -> JsResult<J, bool> {
    let Some(meta) = meta else { return Ok(false) };
    Ok(js.type_of(meta) == Type::Object && !js.is_array(meta)?)
}

fn finish<J: Js>(js: J, state: J::Value, value: J::Value, [expired, host, tool, args]: [J::Value; 4]) -> JsResult<J> {
    if !js.nullish(&expired) && js.equal(&js.invoke(&expired, &js.undefined(), &[])?, &js.boolean(true)) {
        let detail = js.record_static(&[
            ("code", js.string(label("/cancelled/code"))),
            ("message", js.string(label("/cancelled/message"))),
        ])?;
        return js.record_static(&[("error", detail)]);
    }
    let facts = value_facts(js, &host, &value)?;
    if facts != 0 {
        let result = js.record_static(&[
            ("facts", js.number(f64::from(facts))),
            (
                "uncapturedTool",
                js.call_static(&host, "name", std::slice::from_ref(&tool))?,
            ),
        ])?;
        prepare::failure_metadata(js, &host, (&tool, args), &result)?;
        return Ok(result);
    }
    // run-engine-tools.ts port.render samples concludesTurn before the render hook.
    let omit = js.get_static(&tool, "omitResultValue")?;
    let result = js.call_static(
        &host,
        "result",
        &[state.clone(), js.number(0.), value.clone(), omit.clone()],
    )?;
    let pair = [value, args];
    let hooks = || {
        let content = js.call_present(&tool, ("render", "tool.render"), &pair)?;
        let meta = js.call_present(&tool, ("meta", "tool.meta"), &pair)?;
        let object = object_meta(js, meta.as_ref())?;
        Ok((content, meta.unwrap_or_else(|| js.undefined()), object))
    };
    match hooks() {
        Ok((content, meta, object)) => match reply::authored(js, &host, &meta, content) {
            Ok(content) => {
                js.write_slot(&result, "content", &content)?;
                js.write_slot(&result, "meta", &meta)?;
                if object {
                    js.set_static(&result, "objectMeta", &js.boolean(true))?;
                }
            }
            Err(error) => reply::unshared(js, (&host, &result), meta, error)?,
        },
        Err(error) => {
            let cause = js.caught(error)?;
            if js.truthy(&omit) {
                js.write_slot(&result, "value", &js.undefined())?;
            }
            js.write_slot(
                &result,
                "concludesTurn",
                &js.get_object_static(&state, "concludesTurn")?,
            )?;
            js.write_slot(&result, "renderError", &prepare::message(js, cause)?)?;
        }
    }
    Ok(result)
}

pub(super) fn execute<J: Js>(js: J, [prepared, frame, host]: [J::Value; 3]) -> JsResult<J> {
    js.call_static(&host, "execute", &[prepared, frame])
}

pub(super) fn run<J: Js>(js: J, prepared: J::Value, host: J::Value, frame: [J::Value; 6]) -> JsResult<J> {
    execute(js, [prepared, js.array(&frame)?, host])
}

fn value_facts<J: Js>(js: J, host: &J::Value, value: &J::Value) -> JsResult<J, u32> {
    if js.is_undefined(value) {
        Ok(0)
    } else {
        descriptor_facts(js, host, value)
    }
}
