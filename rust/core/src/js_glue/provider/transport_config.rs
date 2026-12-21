use super::values::{freeze, js_value, policy};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};
use std::slice::from_ref;

// Read only the requested option, in policy order. A descriptor preflight
// used to visit every field, even on the first invalid bound.
pub(super) fn option<J: Js>(js: J, connection: &J::Value, key: &Value) -> JsResult<J, Value> {
    let name = key.as_str().unwrap_or_default();
    let value = js.get(connection, name)?;
    if js.is_undefined(&value) || (js.nullish(&value) && name != "requestTimeoutMs") {
        return Ok(json!([]));
    }
    // The JS serializer previously canonicalized integral doubles on
    // the way back into the typed request. Keep that representation here.
    let number = js.numeric(&value);
    if let Some(number) = number
        && number.fract() == 0.0
        && let Ok(integer) = number.to_string().parse::<u64>()
    {
        return Ok(json!([integer]));
    }
    Ok(json!([number]))
}

pub(super) fn transport<J: Js>(js: J, connection: &J::Value, hooks: &J::Value) -> JsResult<J, Value> {
    policy((js, hooks), "transportLimits", &json!([null, true]), |_, key| {
        option(js, connection, &key)
    })
}

pub(super) fn limits<J: Js>(js: J, connection: J::Value, hooks: &J::Value) -> JsResult<J> {
    let output = transport(js, &connection, hooks)?;
    let limits = js_value(js, &output)?;
    if js.nullish(&js.get_static(&limits, "requestTimeoutMs")?) {
        js.set_static(&limits, "requestTimeoutMs", &js.number(f64::INFINITY))?;
    }
    freeze(js, limits)
}

pub(super) fn connection<J: Js>(
    js: J,
    action: &str,
    [connection, headers, _]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    if action == "connectionCapture" {
        let keys = js.call(&js.global_value("Reflect")?, "ownKeys", from_ref(&headers))?;
        if js.numeric(&js.get_static(&keys, "length")?) == Some(0.0) {
            return Ok(connection);
        }
        return capture(js, connection, headers, hooks);
    }
    let mut captured = js.get_static(hooks, "captured")?;
    if js.is_undefined(&captured) {
        captured = js.new_instance("WeakSet", &[])?;
        js.set_static(hooks, "captured", &captured)?;
    }
    if action == "connectionMarked" {
        return js.call_static(&captured, "has", &[connection]);
    }
    js.call_static(&captured, "add", from_ref(&connection))?;
    Ok(connection)
}

fn capture<J: Js>(js: J, connection_value: J::Value, transport: J::Value, hooks: &J::Value) -> JsResult<J> {
    let attribution = js.call_static(hooks, "attributionHeaders", &[])?;
    let endpoint = js.get_static(&connection_value, "endpointHeaders")?;
    let endpoint = if js.nullish(&endpoint) { js.object()? } else { endpoint };
    let header_layer = |name, headers| js.record_static(&[("layer", js.string(name)), ("headers", headers)]);
    let layers = js.array(&[
        header_layer("transport", transport)?,
        header_layer("sdk-attribution", attribution)?,
        header_layer("endpoint", endpoint)?,
        header_layer("auth", js.get_static(&connection_value, "headers")?)?,
    ])?;
    let merged = js.call_static(hooks, "mergeHeaderLayers", &[layers])?;
    let captured = js.object()?;
    js.spread(&captured, connection_value.clone())?;
    js.set_static(&captured, "headers", &js.get_static(&merged, "headers")?)?;
    let names = js.get_static(&connection_value, "sensitiveHeaderNames")?;
    let mut names = if matches!(js.type_of(&names), Type::Null | Type::Undefined) {
        Vec::new()
    } else {
        iterable(js, names)?
    };
    names.extend(iterable(js, js.get_static(&merged, "sensitiveHeaderNames")?)?);
    let set = js.new_instance("Set", &[js.array(&names)?])?;
    let names = js.call(&js.global_value("Array")?, "from", &[set])?;
    js.set_static(&captured, "sensitiveHeaderNames", &freeze(js, names)?)?;
    let captured = freeze(js, captured)?;
    connection(js, "connectionMark", [captured, js.undefined(), js.undefined()], hooks)
}

fn iterable<J: Js>(js: J, value: J::Value) -> JsResult<J, Vec<J::Value>> {
    js.elements(&js.call(&js.global_value("Array")?, "from", &[value])?)
}
