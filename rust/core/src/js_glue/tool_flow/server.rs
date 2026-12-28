use super::*;

fn standard<J: Js>(js: J, get: &J::Value, registry: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(get, &js.get_static(&js.get_static(registry, "prototype")?, "get")?))
}

pub(super) fn facts<J: Js>(js: J, [config, registry, _]: [J::Value; 3]) -> JsResult<J> {
    let read = |key| js.get_static(&config, key);
    let catalog = read("catalog")?;
    let timeout = read("defaultTimeoutMs")?;
    let teardown = read("teardownTimeoutMs")?;
    let known = js.is_instance(&catalog, &registry)?;
    let direct = known && standard(js, &js.get_static(&catalog, "get")?, &registry)?;
    let set = |v: &J::Value| js.boolean(!js.is_undefined(v));
    let numeric = |v| {
        if js.type_of(&v) == Type::Number {
            v
        } else {
            js.undefined()
        }
    };
    js.record_static(&[
        ("kind", js.string("server")),
        ("registry", js.boolean(known)),
        ("standardGet", js.boolean(direct)),
        ("approvals", set(&read("approvals")?)),
        ("interceptors", set(&read("interceptors")?)),
        ("timeoutSet", set(&timeout)),
        ("teardownSet", set(&teardown)),
        ("timeout", numeric(timeout)),
        ("teardown", numeric(teardown)),
    ])
}

fn guarded<J: Js>(js: J, [tool, key, _]: [J::Value; 3]) -> JsResult<J> {
    let key = js.text(&key).unwrap_or_default();
    Ok(js.boolean(!js.is_undefined(&js.get(&tool, &key)?)))
}
pub(super) fn select<J: Js>(js: J, [catalog, call, hooks]: [J::Value; 3]) -> JsResult<J> {
    let pipeline = || named(js, "pipeline");
    let hook = |key| js.get_static(&hooks, key);
    if js.truthy(&js.get_static(&hook("signal")?, "aborted")?) {
        return pipeline();
    }
    let get = js.get_static(&catalog, "get")?;
    if !standard(js, &get, &hook("ToolRegistry")?)? {
        return pipeline();
    }
    let method = js.get_static(&get, "call")?;
    let tool = js
        .invoke(&method, &get, &[catalog, js.get_static(&call, "toolName")?])
        // int32y single-selection.ts:28
        .or_else(|error| js.member_failure(&method, "get.call", error))?;
    if !js.truthy(&js.call_static(&hook("captured")?, "has", std::slice::from_ref(&tool))?) {
        return pipeline();
    }
    let test = bind_shared(js, "server-guarded", &tool, guarded)?;
    if js.truthy(&js.call_static(&hook("pipelineFields")?, "some", &[test])?) {
        return pipeline();
    }
    let args = js.call_static(
        &hooks,
        "materializeToolArgument",
        &[js.get_static(&call, "rawArguments")?],
    )?;
    if js.is_undefined(&args) {
        return pipeline();
    }
    js.record_static(&[("kind", js.string("invoke")), ("tool", tool), ("args", args)])
}

pub(super) fn describe<J: Js>(js: J, [reply, indent, stringify]: [J::Value; 3]) -> JsResult<J> {
    if !js.truthy(&reply) {
        return named(js, "threw");
    }
    if js.truthy(&js.get_static(&reply, "error")?) {
        let failure = named(js, "failure")?;
        js.spread(&failure, js.get_static(&reply, "error")?)?;
        return Ok(failure);
    }
    let uncaptured = js.get_static(&reply, "uncapturedTool")?;
    if !js.is_undefined(&uncaptured) {
        return js.record_static(&[("kind", js.string("uncaptured")), ("tool", uncaptured)]);
    }
    let value = js.get_static(&reply, "value")?;
    let display = match js.type_of(&value) {
        Type::Undefined => named(js, "undefined")?,
        Type::String => js.record_static(&[("kind", js.string("string")), ("text", value)])?,
        _ => js.record_static(&[
            ("kind", js.string("json")),
            (
                "text",
                js.invoke(&stringify, &js.undefined(), &[value, js.null(), indent])?,
            ),
        ])?,
    };
    let concludes = js.equal(&js.get_static(&reply, "concludesTurn")?, &js.boolean(true));
    js.record_static(&[
        ("kind", js.string("success")),
        ("display", display),
        ("concludes", js.boolean(concludes)),
    ])
}

pub(super) fn exception<J: Js>(js: J, [completion, _, _]: [J::Value; 3]) -> JsResult<J> {
    if js.truthy(&completion) && js.has(&completion, "thrown")? {
        js.get_static(&completion, "thrown")
    } else {
        js.new_instance("TypeError", &[])
    }
}
