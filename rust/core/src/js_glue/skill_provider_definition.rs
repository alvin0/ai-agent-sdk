use super::{Js, JsResult, Type, session::freeze};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let hooks = js.get_static(args, "1")?;
    let value = js.get_static(args, "2")?;
    match operation.as_str() {
        "provider" => provider(js, &hooks, value, js.truthy(&js.get_static(args, "3")?)),
        "providers" | "sources" => capture_list(js, &hooks, value, operation == "sources"),
        _ => Err(js.error("TypeError", "Unknown skill provider definition operation")),
    }
}

fn provider<J: Js>(js: J, hooks: &J::Value, value: J::Value, require_marker: bool) -> JsResult<J> {
    let result = capture(js, hooks, value, require_marker);
    if let Err(error) = result {
        let error = js.caught(error)?;
        if js.is_instance(&error, &js.get_static(hooks, "AgentSdkError")?)? {
            return Err(js.throw(error));
        }
        return sdk_error(
            js,
            hooks,
            "Skill provider definition is invalid",
            "SKILL_PROVIDER_INVALID",
        );
    }
    result
}

fn capture<J: Js>(js: J, hooks: &J::Value, value: J::Value, require_marker: bool) -> JsResult<J> {
    let source = js.call_static(hooks, "objectValue", &[value])?;
    let version = js.get_static(hooks, "version")?;
    if require_marker {
        if !js.equal(&own(js, hooks, &source, ("kind", true))?, &js.string("skill-provider")) {
            return sdk_error(
                js,
                hooks,
                "Skill provider kind is unsupported",
                "SKILL_PROVIDER_KIND_MISMATCH",
            );
        }
        if !js.equal(&own(js, hooks, &source, ("apiVersion", true))?, &version) {
            return sdk_error(
                js,
                hooks,
                "Skill provider API version is unsupported",
                "SKILL_PROVIDER_API_UNSUPPORTED",
            );
        }
    }
    let id = js.call_static(
        hooks,
        "boundedText",
        &[
            own(js, hooks, &source, ("id", true))?,
            js.get_static(hooks, "identityBytes")?,
        ],
    )?;
    js.call_static(hooks, "validateSkillId", &[id.clone(), js.string("skill provider")])?;
    let list = method(js, &source, "list", true)?;
    let load = method(js, &source, "load", true)?;
    let resource = method(js, &source, "readResource", false)?;
    let record = js.record(&[
        ("kind", js.string("skill-provider")),
        ("apiVersion", version),
        ("id", id),
    ])?;
    for (method, key, label) in [
        (list, "list", "list"),
        (load, "load", "load"),
        (resource, "readResource", "read-resource"),
    ] {
        if !js.is_undefined(&method) {
            let invoke = wrapped(js, hooks, &source, (method, label))?;
            js.define(&record, key, &invoke)?;
        }
    }
    freeze(js, record)
}

fn method<J: Js>(js: J, source: &J::Value, key: &'static str, required: bool) -> JsResult<J> {
    let value = match js.get_static(source, key) {
        Ok(value) => value,
        Err(error) => {
            js.caught(error)?;
            return Err(js.error("TypeError", "Method capture failed"));
        }
    };
    if js.type_of(&value) == Type::Function || (!required && js.is_undefined(&value)) {
        return Ok(value);
    }
    Err(js.error("TypeError", "Method is invalid"))
}

fn wrapped<J: Js>(
    js: J,
    hooks: &J::Value,
    source: &J::Value,
    (method, label): (J::Value, &'static str),
) -> JsResult<J> {
    let data = js.record(&[("method", method), ("source", source.clone()), ("hooks", hooks.clone())])?;
    super::callback::callback_with(js, &data, move |js, data, args| {
        let count = match label {
            "list" => 1,
            "load" => 2,
            _ => 3,
        };
        let args: Vec<_> = (0..count)
            .map(|index| args.get(index).cloned().unwrap_or_else(|| js.undefined()))
            .collect();
        let options = args
            .last()
            .ok_or_else(|| js.error("TypeError", "Skill provider options are required"))?;
        let logger = js.get_static(options, "logger")?;
        let signal = js.get_static(options, "signal")?;
        let source = js.get_static(&data, "source")?;
        let method = js.get_static(&data, "method")?;
        let hooks = js.get_static(&data, "hooks")?;
        let input = js.record(&[("family", js.string("core-skill-provider")), ("name", js.string(label))])?;
        let call = js.function(move |_| js.invoke(&method, &source, &args))?;
        js.call_static(&hooks, "runCoreCapabilityMaybeAsync", &[logger, input, signal, call])
    })
}

fn capture_list<J: Js>(js: J, hooks: &J::Value, value: J::Value, sources: bool) -> JsResult<J> {
    if js.is_undefined(&value) {
        return freeze(js, js.array(&[])?);
    }
    let raw = js.call_static(hooks, "arrayData", &[value, js.get_static(hooks, "maxProviders")?])?;
    let mut captured = Vec::new();
    for item in js.elements(&raw)? {
        captured.push(if sources {
            capture_source(js, hooks, item)?
        } else {
            provider(js, hooks, item, true)?
        });
    }
    check_ids(js, hooks, &captured, true)?;
    freeze(js, js.array(&captured)?)
}

fn capture_source<J: Js>(js: J, hooks: &J::Value, value: J::Value) -> JsResult<J> {
    let source = js.call_static(hooks, "objectValue", &[value])?;
    let kind = own(js, hooks, &source, ("kind", true))?;
    if js.equal(&kind, &js.string("skill")) {
        js.call_static(hooks, "validateSkillSource", std::slice::from_ref(&source))?;
        return Ok(source);
    }
    if !js.equal(&kind, &js.string("skill-provider")) {
        return sdk_error(
            js,
            hooks,
            "Skill provider kind is unsupported",
            "SKILL_PROVIDER_KIND_MISMATCH",
        );
    }
    if js.is_undefined(&own(js, hooks, &source, ("apiVersion", false))?) {
        js.call_static(hooks, "validateSkillSource", std::slice::from_ref(&source))?;
        return Ok(source);
    }
    provider(js, hooks, source, true)
}

pub(super) fn check_ids<J: Js>(js: J, hooks: &J::Value, sources: &[J::Value], providers_only: bool) -> JsResult<J, ()> {
    let ids = js.new_instance("Map", &[])?;
    let mut filtered = 0_u32;
    for (index, source) in sources.iter().enumerate() {
        let kind = js.get_static(source, "kind")?;
        if (providers_only && !js.equal(&kind, &js.string("skill-provider")))
            || (!providers_only && js.equal(&kind, &js.string("skill")))
        {
            continue;
        }
        let index = if providers_only {
            filtered
        } else {
            u32::try_from(index).map_err(|_| js.error("RangeError", "Too many skill providers"))?
        };
        let id = js.get_static(source, "id")?;
        let first = js.call_static(&ids, "get", std::slice::from_ref(&id))?;
        if !js.is_undefined(&first) {
            let error = js.call_static(
                hooks,
                "capabilityIdentityError",
                &[
                    js.string("SKILL_PROVIDER_ID_CONFLICT"),
                    js.string("skill-provider-id"),
                    first,
                    js.number(f64::from(index)),
                ],
            )?;
            return Err(js.throw(error));
        }
        js.call_static(
            &ids,
            "set",
            &[js.get_static(source, "id")?, js.number(f64::from(index))],
        )?;
        filtered += 1;
    }
    Ok(())
}

fn own<J: Js>(js: J, hooks: &J::Value, value: &J::Value, (key, required): (&str, bool)) -> JsResult<J> {
    js.call_static(hooks, "ownData", &[value.clone(), js.string(key), js.boolean(required)])
}

pub(super) fn sdk_error<J: Js, T>(js: J, hooks: &J::Value, message: &str, code: &str) -> JsResult<J, T> {
    Err(js.throw(js.construct(
        &js.get_static(hooks, "AgentSdkError")?,
        &[js.string(message), js.string(code)],
    )?))
}
