use super::*;

pub(super) fn capture<J: Js>(js: J, [options, host, dispatch]: [J::Value; 3]) -> JsResult<J> {
    let policies = js.get_static(&options, "interceptors")?;
    if !js.is_undefined(&policies) {
        // tool-capture.ts:14
        let policies = js.call_labeled(
            &policies,
            ("map", "options.interceptors.map"),
            &[js.get_static(&host, "captureInterceptor")?],
        )?;
        js.extend(&options, &[("interceptors", policies.clone())])?;
    }
    if js.truthy(&dispatch) {
        let source = js.get_static(&options, "call")?;
        require_destructurable(js, &source, "callId", "options.call")?;
        return js.call_static(&host, "call", &[options, source]);
    }
    Ok(options)
}

pub(super) fn defaults<J: Js>(js: J, [defaults, run, state]: [J::Value; 3]) -> JsResult<J> {
    let result = js.object()?;
    js.write_slot(&state, "defaults", &defaults)?;
    js.write_slot(&state, "result", &result)?;
    js.invoke(
        &run,
        &js.undefined(),
        &[bind_shared(js, "capture-default", &state, field)?],
    )?;
    js.call_static(&state, "deepFreeze", &[result])
}

fn field<J: Js>(js: J, [state, kind, key]: [J::Value; 3]) -> JsResult<J> {
    let defaults = js.get_static(&state, "defaults")?;
    let kind = js.text(&kind).unwrap_or_default();
    if kind == "modalitiesLength" {
        return js.get_static(&js.get_static(&defaults, "inputModalities")?, "length");
    }
    if kind == "uniqueModalities" {
        let set = live(js, "Set")?;
        return js.get_static(
            &js.construct(&set, &[js.get_static(&defaults, "inputModalities")?])?,
            "size",
        );
    }
    let key = js.text(&key).unwrap_or_default();
    let value = js.get(&defaults, &key)?;
    match kind.as_str() {
        "present" => return Ok(js.boolean(!js.is_undefined(&value))),
        "number" => {
            return Ok(if js.type_of(&value) == Type::Number {
                value
            } else {
                js.null()
            });
        }
        "copyList" => js.set(
            &js.get_static(&state, "result")?,
            &key,
            &js.call_static(&state, "copy", &[value])?,
        )?,
        "copy" => js.set(&js.get_static(&state, "result")?, &key, &value)?,
        _ => (),
    }
    Ok(js.undefined())
}
