use super::*;

pub(super) fn timer<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let get = |key| js.get_static(&state, key);
    let controller = js.new_instance("AbortController", &[])?;
    let parent = get("parent")?;
    let scope = js.call_static(&state, "runAbortScope", &[controller.clone(), parent.clone()])?;
    let wake = js.call_static(&state, "deferred", &[])?;
    let signal = js.get_static(&scope, "signal")?;
    for (key, value) in [
        ("controller", controller),
        ("scope", scope),
        ("wake", wake),
        ("signal", signal.clone()),
        ("reason", js.undefined()),
    ] {
        js.write_slot(&state, key, &value)?;
    }
    let timer = js.call_static(&state, "activeTimer", &[get("milliseconds")?, get("fire")?])?;
    js.write_slot(&state, "timer", &timer)?;
    // run-pipeline-timer.ts:25
    js.call_labeled(
        &parent,
        ("addEventListener", "parent.addEventListener"),
        &[
            js.string("abort"),
            get("disarm")?,
            js.record_static(&[("once", js.boolean(true))])?,
        ],
    )?;
    js.record_static(&[("signal", signal), ("timer", timer)])
}

pub(super) fn dispose<J: Js>(js: J, [state, _, _]: [J::Value; 3]) -> JsResult<J> {
    let disarm = js.get_static(&state, "disarm")?;
    js.invoke(&disarm, &js.undefined(), &[])?;
    // run-pipeline-timer.ts:51
    js.call_labeled(
        &js.get_static(&state, "parent")?,
        ("removeEventListener", "parent.removeEventListener"),
        &[js.string("abort"), disarm],
    )?;
    js.call_static(&js.get_static(&state, "scope")?, "dispose", &[])
}

pub(super) fn arm<J: Js>(js: J, [signal, expire, _]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&js.get_static(&signal, "aborted")?) {
        return js.invoke(&expire, &js.undefined(), &[]);
    }
    // run-pipeline-timer.ts:62
    js.call_labeled(
        &signal,
        ("addEventListener", "scope.signal.addEventListener"),
        &[
            js.string("abort"),
            expire,
            js.record_static(&[("once", js.boolean(true))])?,
        ],
    )
}

pub(super) fn wait<J: Js>(js: J, [state, waiting, _]: [J::Value; 3]) -> JsResult<J> {
    let get = |key| js.get_static(&state, key);
    if js.truthy(&get("terminal")?) {
        return Ok(js.undefined());
    }
    let timer = get("timer")?;
    let now = || js.call_static(&live(js, "performance")?, "now", &[]);
    if js.truthy(&waiting) && !js.is_undefined(&timer) {
        js.invoke(&live(js, "clearTimeout")?, &js.undefined(), &[timer])?;
        js.write_slot(&state, "timer", &js.undefined())?;
        let math = live(js, "Math")?;
        let max = js.get_static(&math, "max")?;
        let remaining = js.numeric(&get("remaining")?).unwrap_or(f64::NAN);
        let elapsed = js.numeric(&now()?).unwrap_or(f64::NAN) - js.numeric(&get("armed")?).unwrap_or(f64::NAN);
        js.write_slot(
            &state,
            "remaining",
            &js.invoke(&max, &math, &[js.number(0.), js.number(remaining - elapsed)])?,
        )?;
    } else if !js.truthy(&waiting) && js.is_undefined(&timer) {
        js.write_slot(&state, "armed", &now()?)?;
        let set = live(js, "setTimeout")?;
        let delay = js.call_static(&live(js, "Math")?, "ceil", &[get("remaining")?])?;
        js.write_slot(
            &state,
            "timer",
            &js.invoke(&set, &js.undefined(), &[get("timeout")?, delay])?,
        )?;
    }
    Ok(js.undefined())
}

pub(super) fn capture<J: Js>(js: J, [input, host, dispatch]: [J::Value; 3]) -> JsResult<J> {
    let options = js.call_static(&host, "snapshot", &[input])?;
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
