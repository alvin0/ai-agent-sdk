use super::{capture_effects_with, from_host, preflight::Preflight, scalar, to_host};
use crate::js_glue::{Js, JsResult, session::freeze, sync_policy::overlay};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.get(args, "0")?;
    let input = js.get(args, "1")?;
    let host = Preflight {
        js,
        hooks: js.get(args, "2")?,
        signal: js.get(args, "3")?,
    };
    match js.text(&operation).as_deref() {
        Some("metadata") => metadata(&host, &input),
        Some("plan") => plan(&host, &input, &js.get(args, "4")?, js.get(args, "5")?),
        Some("scan") => scan(&host, input, js.get(args, "4")?, js.truthy(&js.get(args, "5")?)),
        Some("methods") => host.capture(input.clone(), |sources| {
            let providers = js.get(&input, "providers")?;
            let mut views = Vec::new();
            for (index, provider) in js.elements(&providers)?.into_iter().enumerate() {
                host.check()?;
                let source = js.get(&sources, &index.to_string())?;
                let method = host.hook("capturedMethod", &[source, js.string("setup")])?;
                let row = overlay(js, provider)?;
                js.set(&row, "setup", &method)?;
                views.push(freeze(js, row)?);
            }
            host.check()?;
            freeze(js, js.array(&views)?)
        }),
        _ => Err(js.error("TypeError", "Unknown provider preflight operation")),
    }
}

fn metadata<J: Js>(host: &Preflight<J>, source: &J::Value) -> JsResult<J> {
    let js = host.js;
    let result = capture_effects_with::<J>(
        |effect| crate::composition::dispatch("providerMetadata", &json!(0), effect),
        |kind, payload| {
            if kind == "defaultModel" {
                let value = host.field(source, kind, false)?;
                return if js.is_undefined(&value) {
                    Ok(Value::Null)
                } else {
                    from_host(js, host.hook("captureModelTarget", &[value, js.boolean(false)])?)
                };
            }
            let key = payload.get(1).and_then(Value::as_str).unwrap_or_default();
            let value = host.field(source, key, key != "family")?;
            match key {
                "routes" => js
                    .elements(&host.array(value, &json!(128))?)?
                    .into_iter()
                    .map(|value| scalar(js, value))
                    .collect(),
                "family" if js.type_of(&value) == crate::js_glue::Type::Null => Ok(Value::Bool(false)),
                _ => scalar(js, value),
            }
        },
        |_| match host.hook("invalidPreflight", &[]) {
            Ok(value) => js.throw(value),
            Err(error) => error,
        },
    )?;
    let value = to_host(js, &result)?;
    freeze(js, js.get(&value, "routes")?)?;
    let default = js.get(&value, "defaultModel")?;
    if !js.is_undefined(&default) {
        freeze(js, default)?;
    }
    freeze(js, value)
}

fn plan<J: Js>(host: &Preflight<J>, providers: &J::Value, sources: &J::Value, default: J::Value) -> JsResult<J> {
    let js = host.js;
    let clone = |value: &J::Value| freeze(js, super::super::sync_policy::clone_iterable(js, value)?);
    let record = js.record(&[("providers", clone(providers)?)])?;
    if !js.is_undefined(&default) {
        js.define(&record, "defaultProvider", &default)?;
    }
    host.remember(freeze(js, record)?, clone(sources)?)
}

fn scan<J: Js>(host: &Preflight<J>, input: J::Value, selected: J::Value, whole: bool) -> JsResult<J> {
    host.check()?;
    let js = host.js;
    let mut sources = js.undefined();
    let rows = js.array(&[])?;
    let mut facts = json!({"whole": whole});
    if !js.is_undefined(&selected)
        && let Some(fields) = facts.as_object_mut()
    {
        fields.insert("defaultProvider".into(), scalar(js, selected.clone())?);
    }
    let indexes = host.run("providerPreflight", &facts, |kind, payload| {
        if kind == "checkAbort" {
            return host.check().map(|()| Value::Null);
        }
        let mut effect = || {
            if kind == "providers" {
                sources = capture_sources(host, input.clone(), &payload)?;
                return from_host(js, js.get(&sources, "length")?);
            }
            let source = host.at(&sources, &payload)?;
            if kind == "metadata" {
                let value = metadata(host, &source)?;
                js.set(&rows, &payload.to_string(), &value)?;
                return from_host(js, value);
            }
            scalar(js, host.field(&source, kind, false)?)
        };
        match effect() {
            Err(_) if kind == "providers" || !whole => Err(host.invalid()),
            Err(_) if kind == "metadata" => host.check().map(|()| Value::Null),
            Err(_) => Ok(Value::Null),
            result => result,
        }
    })?;
    let pick = |name| -> JsResult<J, (J::Value, J::Value)> {
        let mut providers = Vec::new();
        let mut objects = Vec::new();
        for index in indexes.get(name).and_then(Value::as_array).into_iter().flatten() {
            providers.push(host.at(&rows, index)?);
            objects.push(host.at(&sources, index)?);
        }
        Ok((js.array(&providers)?, js.array(&objects)?))
    };
    let (providers, sources) = pick("generation")?;
    let generation = plan(host, &providers, &sources, selected)?;
    let (providers, sources) = pick("embedding")?;
    js.record(&[
        ("generation", generation),
        ("embedding", js.array(&[providers, sources])?),
    ])
}

fn capture_sources<J: Js>(host: &Preflight<J>, input: J::Value, limit: &Value) -> JsResult<J> {
    let js = host.js;
    let values = js
        .elements(&host.array(input, limit)?)?
        .into_iter()
        .map(|source| host.object(source))
        .collect::<JsResult<J, Vec<_>>>()?;
    js.array(&values)
}
