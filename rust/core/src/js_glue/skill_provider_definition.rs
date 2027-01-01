use super::{Js, JsResult, Type, session::freeze};
use crate::skill::provider::{
    SkillCatalogError,
    identity::{PROVIDER_KIND, Providers},
};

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
            &SkillCatalogError::InvalidProvider.to_string(),
            SkillCatalogError::InvalidProvider.code().unwrap_or_default(),
        );
    }
    result
}

fn capture<J: Js>(js: J, hooks: &J::Value, value: J::Value, require_marker: bool) -> JsResult<J> {
    let source = js.call_static(hooks, "objectValue", &[value])?;
    let version = js.get_static(hooks, "version")?;
    if require_marker {
        if !js.equal(&own(js, hooks, &source, ("kind", true))?, &js.string(PROVIDER_KIND)) {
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
    let record = js.record(&[("kind", js.string(PROVIDER_KIND)), ("apiVersion", version), ("id", id)])?;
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
    if !js.equal(&kind, &js.string(PROVIDER_KIND)) {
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
    let mut ids = Providers::default();
    for (index, source) in sources.iter().enumerate() {
        let kind = js.get_static(source, "kind")?;
        if (providers_only && !js.equal(&kind, &js.string(PROVIDER_KIND)))
            || (!providers_only && js.equal(&kind, &js.string(crate::skill::INLINE_KIND)))
        {
            continue;
        }
        let slot = ids
            .index(index, providers_only)
            .ok_or_else(|| js.error("RangeError", "Too many skill providers"))?;
        let id = js.get_static(source, "id")?;
        if let Err(conflict) = ids.check(&js.text(&id).unwrap_or_default(), slot) {
            let error = js.call_static(
                hooks,
                "capabilityIdentityError",
                &[
                    js.string(conflict.code()),
                    js.string(conflict.namespace),
                    js.number(f64::from(conflict.first)),
                    js.number(f64::from(conflict.second)),
                ],
            )?;
            return Err(js.throw(error));
        }
        let stored = js.get_static(source, "id")?;
        ids.claim(js.text(&stored).unwrap_or_default(), slot);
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
