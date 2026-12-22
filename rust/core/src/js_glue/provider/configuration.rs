pub(super) mod adapter;
pub(super) mod auth;
pub(super) mod headers;
pub(super) mod runtime;
mod snapshot;

use super::values::{capture, descriptor, entries, freeze, from_entries, identifier, json_value, own_data, plain};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::json;

pub(super) fn data<J: Js>(js: J, operation: &str, args: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let [source, key, required] = args;
    match operation {
        "ownData" => own_data(js, &source, key, js.truthy(&required)),
        "captureMethod" => capture(js, &source, key, js.truthy(&required)),
        "plainObject" => plain(js, &source, &js.text(&key).unwrap_or_default()),
        "identifier" => identifier(js, hooks, [source, key, required]),
        "snapshotJson" => snapshot::snapshot(js, hooks, source, json_value(js, key)?),
        "defineProtocol" => define_protocol(js, hooks, &source, &key),
        "isDefinedProtocol" => is_defined(js, &source, &key).map(|defined| js.boolean(defined)),
        "resolveDialect" => resolve_dialect(js, &source, key),
        _ => Err(js.error("TypeError", "Unknown provider configuration bridge method")),
    }
}

pub(super) fn define_protocol<J: Js>(js: J, hooks: &J::Value, source: &J::Value, state: &J::Value) -> JsResult<J> {
    let bound = super::copilot_install::take_bound(js, source);
    let protocol = if let Some(module) = bound {
        bound_protocol(js, hooks, source, &module)?
    } else {
        plain(js, source, "wire protocol definition")?;
        capture_protocol(js, hooks, source)?
    };
    js.call(&defined_protocols(js, state)?, "add", std::slice::from_ref(&protocol))?;
    Ok(protocol)
}

fn metadata<J: Js>(js: J, hooks: &J::Value, source: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let read = |key| own_data(js, source, js.string(key), true);
    let id = identifier(js, hooks, [read("id")?, js.number(128.0), js.string("protocol id")])?;
    let dialect = snapshot::dialect(
        js,
        hooks,
        read("defaultDialect")?,
        json!({
            "maxDepth": 16, "maxNodes": 4096, "maxObjectFields": 1024,
            "maxArrayItems": 4096, "maxKeyBytes": 1024, "maxBytes": 1024 * 1024,
        }),
    )?;
    Ok((id, dialect))
}

// Only id and the deeply frozen SDK defaults are shared. Each definition
// still owns its methods, router, observer, decisions and per-model cache.
fn bound_protocol<J: Js>(js: J, hooks: &J::Value, source: &J::Value, module: &J::Value) -> JsResult<J> {
    let prior = crate::js_glue::callback::slot(js, module, "dualMetadata")?;
    let (id, dialect) = if js.is_undefined(&prior) {
        let (id, dialect) = metadata(js, hooks, source)?;
        let values = js.array(&[id.clone(), dialect.clone()])?;
        js.set_static(module, "dualMetadata", &freeze(js, values)?)?;
        (id, dialect)
    } else {
        (js.get_static(&prior, "0")?, js.get_static(&prior, "1")?)
    };
    let mut fields = vec![
        ("kind", js.string("http-wire-protocol")),
        ("apiVersion", js.number(1.0)),
        ("id", id),
        ("defaultDialect", dialect),
        ("endpointPath", js.get_static(source, "endpointPath")?),
    ];
    if js.owns_slot(source, "protocolHeaders")? {
        fields.push(("protocolHeaders", js.get_static(source, "protocolHeaders")?));
    }
    fields.push(("serialize", js.get_static(source, "serialize")?));
    fields.push(("translate", js.get_static(source, "translate")?));
    freeze(js, js.record_static(&fields)?)
}

fn capture_protocol<J: Js>(js: J, hooks: &J::Value, source: &J::Value) -> JsResult<J> {
    let (id, dialect) = metadata(js, hooks, source)?;
    let read = |key| own_data(js, source, js.string(key), true);
    let endpoint = capture(js, source, js.string("endpointPath"), true)?;
    let headers = capture(js, source, js.string("protocolHeaders"), false)?;
    let serialize = capture(js, source, js.string("serialize"), true)?;
    let translate = capture(js, source, js.string("translate"), true)?;
    preserve_marker(js, (&read("serialize")?, &serialize), BODY_SERIALIZER)?;
    preserve_codec(js, &read("translate")?, &translate)?;
    let protocol = js.record(&[
        ("kind", js.string("http-wire-protocol")),
        ("apiVersion", js.number(1.0)),
        ("id", id),
        ("defaultDialect", dialect),
        ("endpointPath", endpoint),
    ])?;
    if !js.is_undefined(&headers) {
        js.define(&protocol, "protocolHeaders", &headers)?;
    }
    js.define(&protocol, "serialize", &serialize)?;
    js.define(&protocol, "translate", &translate)?;
    freeze(js, protocol)
}

fn defined_protocols<J: Js>(js: J, state: &J::Value) -> JsResult<J> {
    let mut set = js.get(state, "defined")?;
    if js.is_undefined(&set) {
        set = js.new_instance("WeakSet", &[])?;
        js.set(state, "defined", &set)?;
    }
    Ok(set)
}

pub(super) fn is_defined<J: Js>(js: J, protocol: &J::Value, state: &J::Value) -> JsResult<J, bool> {
    if js.type_of(protocol) != Type::Object {
        return Ok(false);
    }
    let present = js.call(&defined_protocols(js, state)?, "has", std::slice::from_ref(protocol))?;
    Ok(js.truthy(&present))
}

pub(super) const BODY_SERIALIZER: &str = "@alvin0/ai-agent-sdk/provider-http-serialize-body";

pub(super) fn marker_value<J: Js>(js: J, source: &J::Value, name: &str) -> JsResult<J> {
    let marker = marker_symbol(js, name)?;
    js.opt_get(&descriptor(js, source, marker)?, "value")
}

fn marker_symbol<J: Js>(js: J, name: &str) -> JsResult<J> {
    js.call(&js.global_value("Symbol")?, "for", &[js.string(name)])
}

pub(super) fn preserve_codec<J: Js>(js: J, source: &J::Value, target: &J::Value) -> JsResult<J, ()> {
    preserve_marker(js, (source, target), "@alvin0/ai-agent-sdk/provider-http-codec")
}

pub(super) fn preserve_marker<J: Js>(js: J, (source, target): (&J::Value, &J::Value), name: &str) -> JsResult<J, ()> {
    if js.type_of(source) == Type::Function {
        let marker = marker_symbol(js, name)?;
        let value = js.opt_get(&descriptor(js, source, marker.clone())?, "value")?;
        if !js.is_undefined(&value) {
            js.call(
                &js.global_value("Object")?,
                "defineProperty",
                &[target.clone(), marker, js.record(&[("value", value)])?],
            )?;
        }
    }
    Ok(())
}

fn resolve_dialect<J: Js>(js: J, protocol: &J::Value, overrides: J::Value) -> JsResult<J> {
    if js.is_undefined(&overrides) {
        return js.get(protocol, "defaultDialect");
    }
    let mut defined = Vec::new();
    for entry in entries(js, overrides)? {
        if !js.is_undefined(&js.get(&entry, "1")?) {
            defined.push(entry);
        }
    }
    frozen_overlay(
        js,
        js.get_static(protocol, "defaultDialect")?,
        from_entries(js, &defined)?,
    )
}

pub(super) fn adapter_encoded_body<J: Js>(
    js: J,
    target: adapter::Target<'_, J::Value>,
    (build, request): (&J::Value, &J::Value),
) -> JsResult<J, Option<J::Value>> {
    let serializer = marker_value(js, build, BODY_SERIALIZER)?;
    if js.type_of(&serializer) != Type::Function {
        return Ok(None);
    }
    let body = adapter::invoke(
        js,
        target,
        ("configuredEncodedBody", &serializer),
        std::slice::from_ref(request),
    )?;
    if js.type_of(&body) == Type::Undefined {
        return Ok(None);
    }
    if js.type_of(&body) != Type::String {
        return Err(js.error("TypeError", "Provider body codec must return a string"));
    }
    Ok(Some(body))
}

// Merge two data records in one host operation. A null target keeps
// __proto__ and inherited setters inert until all own keys are installed.
fn frozen_overlay<J: Js>(js: J, base: J::Value, fields: J::Value) -> JsResult<J> {
    let object = js.global_value("Object")?;
    let target = js.call_static(&object, "create", &[js.null()])?;
    let merged = js.call_static(&object, "assign", &[target, base, fields])?;
    let prototype = js.get_static(&object, "prototype")?;
    let result = js.call_static(&object, "setPrototypeOf", &[merged, prototype])?;
    freeze(js, result)
}
