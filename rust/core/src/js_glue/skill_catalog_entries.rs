use super::{
    Js, JsResult, Type,
    agent::overlay,
    callback::call_value,
    promise::{Scope, promise, race_abort},
    session::freeze,
    skill_catalog::throw_if_aborted,
    skill_provider_definition::{check_ids, sdk_error},
    skill_provider_snapshot::bytes,
};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let name = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let hooks = js.get_static(args, "1")?;
    let value = js.get_static(args, "2")?;
    let second = js.get_static(args, "3")?;
    let third = js.get_static(args, "4")?;
    match name.as_str() {
        "summary" | "runtimeSummary" => summary(js, &value, name == "runtimeSummary"),
        "referenceSummary" => {
            let input = overlay(
                js,
                value,
                &[
                    ("id", js.get_static(&second, "id")?),
                    ("source", js.get_static(&second, "source")?),
                    ("provider", js.get_static(&second, "provider")?),
                ],
            )?;
            js.call_static(
                &hooks,
                "skillSummary",
                &[js.call_static(&hooks, "defineSkill", &[input])?],
            )
        }
        "sources" => capture_sources(js, &hooks, &value),
        "runtime" => Ok(js.boolean(is_runtime(js, &hooks, &value)?)),
        "reference" => reference(js, &value),
        "content" => resource_content(js, &hooks, value, (&second, None)),
        "add" => add(js, &hooks, &value, (second, third)),
        "summaries" => summaries(js, &value),
        "abort" => {
            throw_if_aborted(js, &value)?;
            Ok(js.undefined())
        }
        "bytes" => bytes(js, value).map(|value| js.number(value)),
        "load" => promise(js, |scope| async move {
            load(js, &scope, &hooks, (value, second, third)).await
        }),
        "read" => promise(js, |scope| async move {
            read(js, &scope, &hooks, (value, second, third)).await
        }),
        "referenceInvalid" => reference_error(
            js,
            &hooks,
            "Persisted skill reference is invalid",
            "SKILL_REFERENCE_INVALID",
        ),
        "referenceUnavailable" => reference_error(
            js,
            &hooks,
            "Persisted skill reference is unavailable",
            "SKILL_REFERENCE_UNAVAILABLE",
        ),
        _ => Err(js.error("TypeError", "Unknown skill catalog entry operation")),
    }
}

/// A persisted reference failure as an `AgentSdkError` the caller throws.
fn reference_error<J: Js>(js: J, hooks: &J::Value, message: &str, code: &str) -> JsResult<J> {
    js.construct(
        &js.get_static(hooks, "AgentSdkError")?,
        &[js.string(message), js.string(code)],
    )
}

pub(super) fn summary<J: Js>(js: J, value: &J::Value, runtime: bool) -> JsResult<J> {
    let record = js.record(&[
        ("id", js.get_static(value, "id")?),
        ("name", js.get_static(value, "name")?),
        ("description", js.get_static(value, "description")?),
    ])?;
    optional(js, &record, value, "whenToUse")?;
    let invocation = js.get_static(value, "invocation")?;
    let invocation = if runtime {
        if js.nullish(&invocation) {
            freeze(
                js,
                js.record(&[
                    ("modelInvocable", js.boolean(true)),
                    ("userInvocable", js.boolean(true)),
                ])?,
            )?
        } else {
            invocation
        }
    } else {
        freeze(js, overlay(js, invocation, &[])?)?
    };
    js.define(&record, "invocation", &invocation)?;
    for key in ["source", "provider"] {
        js.define(&record, key, &js.get_static(value, key)?)?;
    }
    if !runtime {
        optional(js, &record, value, "resourceBase")?;
    }
    freeze(js, record)
}

fn optional<J: Js>(js: J, dest: &J::Value, source: &J::Value, key: &'static str) -> JsResult<J, ()> {
    if !js.is_undefined(&js.get_static(source, key)?) {
        js.set(dest, key, &js.get_static(source, key)?)?;
    }
    Ok(())
}

fn descriptor<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    js.call_static(
        &js.global_value("Object")?,
        "getOwnPropertyDescriptor",
        &[source.clone(), js.string("apiVersion")],
    )
}

fn capture_sources<J: Js>(js: J, hooks: &J::Value, sources: &J::Value) -> JsResult<J> {
    let mut lifetime = super::callback::CallbackScope::new(js);
    let hooks_copy = hooks.clone();
    let capture = lifetime.function(move |[source, _, _]| {
        if js.equal(&js.get_static(&source, "kind")?, &js.string("skill")) {
            js.call_static(&hooks_copy, "validateSkillSource", std::slice::from_ref(&source))?;
            return Ok(source);
        }
        let desc = descriptor(js, &source)?;
        if js.is_undefined(&desc) {
            js.call_static(&hooks_copy, "validateSkillSource", std::slice::from_ref(&source))?;
            return Ok(source);
        }
        if !js.has(&desc, "value")? {
            return sdk_error(
                js,
                &hooks_copy,
                "Persisted skill reference is invalid",
                "SKILL_REFERENCE_INVALID",
            );
        }
        js.call_static(&hooks_copy, "captureSkillProviderPlugin", &[source])
    })?;
    let captured = js.call_static(sources, "map", &[capture])?;
    check_ids(js, hooks, &js.elements(&captured)?, false)?;
    freeze(js, captured)
}

pub(super) fn is_runtime<J: Js>(js: J, hooks: &J::Value, source: &J::Value) -> JsResult<J, bool> {
    Ok(js.equal(&js.get_static(source, "kind")?, &js.string("skill-provider"))
        && js.equal(
            &js.opt_get_static(&descriptor(js, source)?, "value")?,
            &js.get_static(hooks, "version")?,
        ))
}

fn reference<J: Js>(js: J, source: &J::Value) -> JsResult<J> {
    let result = js.record(&[
        ("id", js.get_static(source, "id")?),
        ("source", js.get_static(source, "source")?),
        ("provider", js.get_static(source, "provider")?),
        ("catalogRevision", js.get_static(source, "catalogRevision")?),
    ])?;
    optional(js, &result, source, "locator")?;
    freeze(js, result)
}

pub(super) fn add<J: Js>(
    js: J,
    hooks: &J::Value,
    entries: &J::Value,
    (id, entry): (J::Value, J::Value),
) -> JsResult<J> {
    if !js.is_undefined(&js.call_static(entries, "get", std::slice::from_ref(&id))?) {
        let iter = js.call_static(entries, "keys", &[])?;
        let keys = js.call_static(&js.global_value("Array")?, "from", &[iter])?;
        let position = js.call_static(&keys, "indexOf", &[id])?;
        let error = js.call_static(
            hooks,
            "capabilityIdentityError",
            &[
                js.string("SKILL_ID_CONFLICT"),
                js.string("skill-id"),
                position,
                js.get_static(entries, "size")?,
            ],
        )?;
        return Err(js.throw(error));
    }
    js.call_static(entries, "set", &[id, entry])?;
    Ok(js.undefined())
}

fn summaries<J: Js>(js: J, entries: &J::Value) -> JsResult<J> {
    let get = js.function(move |[entry, _, _]| js.get_static(&entry, "summary"))?;
    let compare = js.function(move |[left, right, _]| {
        js.call_static(
            &js.get_static(&left, "id")?,
            "localeCompare",
            &[js.get_static(&right, "id")?],
        )
    })?;
    let values = js.call_static(entries, "values", &[])?;
    let summaries = js.call_static(&js.global_value("Array")?, "from", &[values, get])?;
    freeze(js, js.call_static(&summaries, "sort", &[compare])?)
}

fn resource_content<J: Js>(
    js: J,
    hooks: &J::Value,
    content: J::Value,
    (path, provider): (&J::Value, Option<J::Value>),
) -> JsResult<J> {
    if js.is_undefined(&content) {
        return Ok(content);
    }
    if js.type_of(&content) != Type::String {
        let prefix = if let Some(id) = provider {
            js.call_static(&js.string("skill provider '"), "concat", &[id, js.string("' returned")])?
        } else {
            js.string("skill provider returned")
        };
        let message = js.call_static(
            &prefix,
            "concat",
            &[js.string(" a non-text resource '"), path.clone(), js.string("'")],
        )?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    let max = js.get_static(hooks, "maxResourceChars")?;
    if js.string_units(&content).unwrap_or_default() > js.numeric(&max).unwrap_or_default() {
        let message = js.call_static(
            &js.string("skill resource '"),
            "concat",
            &[path.clone(), js.string("' exceeds "), max, js.string(" characters")],
        )?;
        return Err(js.throw(js.new_instance("RangeError", &[message])?));
    }
    Ok(content)
}

async fn load<J: Js>(
    js: J,
    scope: &super::promise::Scope<J>,
    hooks: &J::Value,
    (id, entry, options): (J::Value, J::Value, J::Value),
) -> JsResult<J> {
    let provider = js.opt_get_static(&entry, "provider")?;
    let candidate = js.opt_get_static(&entry, "candidate")?;
    if js.is_undefined(&provider) || js.is_undefined(&candidate) {
        return Ok(js.undefined());
    }
    let abort = js.get_static(&options, "signal")?;
    let input = call_with_signal(js, scope, ("skill.load", abort), || {
        js.call_static(
            &js.get_static(&entry, "provider")?,
            "load",
            &[js.get_static(&entry, "candidate")?, options.clone()],
        )
    })
    .await?;
    throw_if_aborted(js, &js.get_static(&options, "signal")?)?;
    if js.is_undefined(&input) {
        return Ok(input);
    }
    let summary = js.get_static(&entry, "summary")?;
    let resource = js.get_static(&input, "resourceBase")?;
    let resource = if js.nullish(&resource) {
        js.get_static(&summary, "resourceBase")?
    } else {
        resource
    };
    let resolved = overlay(
        js,
        input,
        &[
            ("source", js.get_static(&summary, "source")?),
            ("provider", js.get_static(&provider, "id")?),
            ("invocation", js.get_static(&summary, "invocation")?),
        ],
    )?;
    if !js.is_undefined(&resource) {
        js.set(&resolved, "resourceBase", &resource)?;
    }
    let resolved = js.call_static(hooks, "defineSkill", &[resolved])?;
    if !js.equal(&js.get_static(&resolved, "id")?, &id) {
        let message = js.call_static(
            &js.string("skill provider '"),
            "concat",
            &[
                js.get_static(&provider, "id")?,
                js.string("' loaded '"),
                js.get_static(&resolved, "id")?,
                js.string("' for candidate '"),
                id,
                js.string("'"),
            ],
        )?;
        return Err(js.throw(js.new_instance("TypeError", &[message])?));
    }
    Ok(resolved)
}

async fn read<J: Js>(
    js: J,
    scope: &super::promise::Scope<J>,
    hooks: &J::Value,
    (entry, path, options): (J::Value, J::Value, J::Value),
) -> JsResult<J> {
    let provider = js.opt_get_static(&entry, "provider")?;
    let method = js.opt_get_static(&provider, "readResource")?;
    if js.is_undefined(&method) || js.is_undefined(&js.get_static(&entry, "candidate")?) {
        return Ok(js.undefined());
    }
    let abort = js.get_static(&options, "signal")?;
    let content = call_with_signal(js, scope, ("skill.readResource", abort), || {
        js.call_static(
            &js.get_static(&entry, "provider")?,
            "readResource",
            &[js.get_static(&entry, "candidate")?, path.clone(), options],
        )
    })
    .await?;
    let id = if js.is_undefined(&content) || js.type_of(&content) == Type::String {
        None
    } else {
        Some(js.get_static(&provider, "id")?)
    };
    resource_content(js, hooks, content, (&path, id))
}

async fn call_with_signal<J: Js>(
    js: J,
    scope: &Scope<J>,
    (effect, signal): (&str, J::Value),
    call: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    call_value(js, scope, effect, || {
        throw_if_aborted(js, &signal)?;
        let pending = js.call_static(&js.global_value("Promise")?, "resolve", &[call()?])?;
        race_abort(js, &pending, signal, "skill discovery aborted")
    })
    .await
}
