use super::*;

pub(super) fn classify<J: Js>(js: J, [tool, args, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let classify = || {
        let f = js.get(&tool, "isConcurrencySafe")?;
        if js.is_undefined(&f) {
            return Ok(js.boolean(flag("/callbacks/unclassified")));
        }
        // int32y tool-execution-result.ts:15
        js.call_labeled(&f, ("call", "classify.call"), &[tool, args])
    };
    Ok(js.boolean(classify().is_ok_and(|v| js.equal(&v, &js.boolean(true)))))
}

pub(super) fn outcome<J: Js>(js: J, [receipt, _, _]: [J::Value; 3]) -> JsResult<J> {
    let kind = js.get_object_static(&receipt, "kind")?;
    if js.equal(&kind, &js.string("result")) {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/result"))),
            ("result", js.get_object_static(&receipt, "result")?),
        ])
    } else if js.equal(&kind, &js.string(label("/callbacks/fault"))) {
        js.record_static(&[
            ("kind", js.string(label("/callbacks/outcome/fault"))),
            ("error", js.get_object_static(&receipt, "error")?),
            ("diagnostic", js.get_object_static(&receipt, "diagnostic")?),
        ])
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

pub(super) fn render<J: Js>(js: J, [port, value, _]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    let expired = js.get_object_static(&port, "expired")?;
    if !js.nullish(&expired) && js.equal(&js.invoke(&expired, &js.undefined(), &[])?, &js.boolean(true)) {
        return js.call_static(&port, "cancelled", &[]);
    }
    let facts = if js.is_undefined(&value) {
        0
    } else {
        descriptor_facts(js, &port, &value)?
    };
    if facts != 0 {
        return js.call_static(&port, "invalid", &[js.number(f64::from(facts))]);
    }
    // Read omitResultValue outside the render/meta catch. Both user effects
    // share one call, so meta is skipped if render throws.
    let omit = js.call_static(&port, "omit", &[])?;
    let pair = [value, omit];
    match js.call_static(&port, "render", &pair) {
        Ok(output) => Ok(output),
        Err(error) => {
            let [value, omit] = pair;
            let retained = if js.truthy(&omit) { js.undefined() } else { value };
            js.call_static(&port, "renderFailure", &[retained, omit, js.caught(error)?])
        }
    }
}

pub(super) fn execute<J: Js>(js: J, [prepared, port, caller]: [J::Value; 3]) -> JsResult<J> {
    js.prefer_named_properties();
    if js.has(&prepared, "error")? {
        let output = js.object()?;
        js.spread(&output, prepared)?;
        js.set(&output, "admitted", &js.boolean(flag("/callbacks/admittedFailure")))?;
        return Ok(output);
    }
    // Destructure the live input in order before reading AbortSignal.any.
    let any = js.call_static(&port, "open", &[prepared])?;
    if js.type_of(&any) == Type::Function && !js.equal(&caller, &js.string("caller")) {
        js.call_static(&port, "isolate", &[])?;
    }
    let launch = || -> JsResult<J, (J::Value, bool)> {
        let value = js.call_static(&port, "execute", &[])?;
        if js.type_of(&value) == Type::Object && js.has(&value, "then")? {
            return Ok((js.call_static(&port, "adopt", &[value])?, true));
        }
        Ok((value, false))
    };
    match launch() {
        Ok((pending, true)) => Ok(pending),
        Ok((value, false)) => render(js, [port, value, js.undefined()]),
        Err(error) => js.call_static(&port, "failed", &[js.caught(error)?]),
    }
}
