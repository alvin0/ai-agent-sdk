use super::values::freeze;
use crate::js_glue::{Js, JsResult, Type, callback::callback_with};

pub(super) fn capture<J: Js>(js: J, method: &str, source: J::Value, hooks: &J::Value) -> JsResult<J> {
    let codex = method == "codexStore";
    let provider = if codex { "Codex" } else { "Copilot" };
    match capture_store(js, &source, hooks, (provider, codex)) {
        Ok(store) => Ok(store),
        Err(error) => {
            let options = js.record(&[("cause", js.caught(error)?)])?;
            let error = js.construct(
                &js.get(hooks, "AgentSdkError")?,
                &[
                    js.string(&format!("{provider} authStore credential store is invalid")),
                    js.string("CREDENTIAL_STORE_INVALID"),
                    options,
                ],
            )?;
            Err(js.throw(error))
        }
    }
}

fn capture_store<J: Js>(js: J, source: &J::Value, hooks: &J::Value, (provider, codex): (&str, bool)) -> JsResult<J> {
    if js.type_of(source) != Type::Object {
        return Err(js.error("TypeError", "store must be an object"));
    }
    let host = if codex {
        None
    } else {
        Some(js.call_static(hooks, "plainData", &[])?)
    };
    let source = (source, host.as_ref());
    let marker = data(js, source, "kind", false)?;
    let version = js.get(hooks, "CREDENTIAL_CAPABILITY_API_VERSION")?;
    let legacy = if codex {
        codex_legacy(js, source.0, hooks, [marker, version.clone()])?
    } else if js.is_undefined(&marker) {
        true
    } else {
        if !js.equal(&marker, &js.string("credential-store"))
            || !js.equal(&data(js, source, "apiVersion", true)?, &version)
        {
            return Err(js.error("TypeError", "unsupported credential-store marker"));
        }
        false
    };
    let (kind, label, store) = if legacy {
        let location = bounded(
            js,
            source,
            "location",
            (1024., &format!("{provider} auth store location")),
        )?;
        let read = method_value(js, source, "read")?;
        let write = method_value(js, source, "write")?;
        (
            "legacy",
            location.clone(),
            js.record(&[("location", location), ("read", read), ("write", write)])?,
        )
    } else {
        let id = bounded(js, source, "id", (128., "credential store id"))?;
        let label = bounded(js, source, "label", (256., "credential store label"))?;
        let read = method_value(js, source, "read")?;
        let commit = method_value(js, source, "commit")?;
        let store = js.record(&[
            ("kind", js.string("credential-store")),
            ("apiVersion", version),
            ("id", id),
            ("label", label.clone()),
            ("read", read),
            ("commit", commit),
        ])?;
        ("versioned", label, store)
    };
    materialize(js, host, (kind, label, store))
}

fn materialize<J: Js>(js: J, host: Option<J::Value>, (kind, label, store): (&str, J::Value, J::Value)) -> JsResult<J> {
    if let Some(host) = host {
        let packet = js.record_static(&[("kind", js.string(kind)), ("label", label), ("store", store)])?;
        return js.call_static(&host, "materialize", &[js.array(&[packet, js.boolean(true)])?]);
    }
    freeze(
        js,
        js.record(&[
            ("kind", js.string(kind)),
            ("label", label),
            ("store", freeze(js, store)?),
        ])?,
    )
}

fn codex_legacy<J: Js>(
    js: J,
    source: &J::Value,
    hooks: &J::Value,
    [marker, version]: [J::Value; 2],
) -> JsResult<J, bool> {
    let marker = if js.is_undefined(&marker) {
        js.array(&[])?
    } else {
        js.array(&[marker])?
    };
    let marker = js.function(move |_| Ok(marker.clone()))?;
    let original = source.clone();
    let actual = js.function(move |_| data(js, (&original, None), "apiVersion", true))?;
    let required = version;
    let expected = js.function(move |_| Ok(required.clone()))?;
    let effects = js.record(&[("marker", marker), ("apiVersion", actual), ("expected", expected)])?;
    let kind = js.call(hooks, "policy", &[js.string("storeKind"), js.null(), effects])?;
    Ok(js.equal(&kind, &js.string("legacy")))
}

type Source<'a, J> = (&'a <J as Js>::Value, Option<&'a <J as Js>::Value>);
fn data<J: Js>(js: J, source: Source<'_, J>, key: &str, required: bool) -> JsResult<J> {
    let (source, host) = source;
    let descriptor = if let Some(host) = host {
        js.call_static(host, "descriptor", &[source.clone(), js.string(key)])?
    } else {
        lookup(js, source, key)?
    };
    if !js.is_undefined(&descriptor) {
        if !js.has(&descriptor, "value")? {
            return Err(js.error("TypeError", &format!("{key} must not be an accessor")));
        }
        return js.get_static(&descriptor, "value");
    }
    if required {
        return Err(js.error("TypeError", &format!("missing {key}")));
    }
    Ok(js.undefined())
}

fn lookup<J: Js>(js: J, source: &J::Value, key: &str) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let mut owner = source.clone();
    while !js.nullish(&owner) {
        let descriptor = js.call(&object, "getOwnPropertyDescriptor", &[owner.clone(), js.string(key)])?;
        if !js.is_undefined(&descriptor) {
            return Ok(descriptor);
        }
        owner = js.call(&object, "getPrototypeOf", &[owner])?;
    }
    Ok(js.undefined())
}

fn bounded<J: Js>(js: J, source: Source<'_, J>, key: &str, (max, label): (f64, &str)) -> JsResult<J> {
    let value = data(js, source, key, true)?;
    if js
        .string_units(&value)
        .is_some_and(|length| length > 0. && length <= max)
    {
        Ok(value)
    } else {
        Err(js.error("TypeError", &format!("{label} must be a bounded non-empty string")))
    }
}

fn method_value<J: Js>(js: J, source: Source<'_, J>, key: &str) -> JsResult<J> {
    let method = data(js, source, key, true)?;
    if js.type_of(&method) != Type::Function {
        return Err(js.error("TypeError", &format!("{key} must be a function")));
    }
    let (source, host) = source;
    if let Some(host) = host {
        return js.call_static(host, "forward", &[source.clone(), method]);
    }
    let capture = js.array(&[source.clone(), method])?;
    callback_with(js, &capture, |js, state, args| {
        js.invoke(&js.get(&state, "1")?, &js.get(&state, "0")?, args)
    })
}
