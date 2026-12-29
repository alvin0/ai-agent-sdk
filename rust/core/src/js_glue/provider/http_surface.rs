//! provider-http leaf helpers behind the `httpSurface` glue: endpoint headers, catalog
//! bounds, the credential-refresh queue, codec markers, error parsing and query paths.

use crate::js_glue::{Js, JsResult, Type, callback::bind_callback};

pub(super) fn dispatch<J: Js>(js: J, [action, inputs, _]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let action = js.text(&action).unwrap_or_default();
    let input = |index: &'static str| js.get_static(&inputs, index);
    match action.as_str() {
        "endpointHeaders" => endpoint_headers(js, input("0")?, input("1")?, hooks),
        "boundedCatalog" => bounded_catalog(js, [input("0")?, input("1")?, input("2")?], hooks),
        "preserveCodec" => {
            let codec = marker_of(js, &input("0")?, hooks)?;
            if !js.is_undefined(&codec) {
                let descriptor = js.record_static(&[("value", codec)])?;
                let args = [input("1")?, js.get_static(hooks, "marker")?, descriptor];
                js.call(&js.global_value("Object")?, "defineProperty", &args)?;
            }
            Ok(js.undefined())
        }
        "retryAfter" => {
            let value = input("0")?;
            if js.is_undefined(&value) {
                return Err(js.error("TypeError", "Cannot read properties of undefined (reading 'trim')"));
            }
            if !matches!(js.type_of(&value), Type::Null | Type::String) {
                return Err(js.error("TypeError", "value.trim is not a function"));
            }
            let date = js.global_value("Date")?;
            let effects = js.record_static(&[
                ("parseDate", js.get_static(&date, "parse")?),
                ("now", js.get_static(&date, "now")?),
            ])?;
            let args = [js.string("retryAfter"), js.array(&[value])?, effects];
            let value = js.call_static(hooks, "policy", &args)?;
            Ok(if js.nullish(&value) { js.undefined() } else { value })
        }
        "requestId" => request_id(js, &input("0")?, hooks),
        "positiveInteger" | "positiveFinite" => {
            let mut value = input("0")?;
            if js.type_of(&value) != Type::Number {
                value = js.null();
            }
            let args = [js.string(&action), js.array(&[value, input("1")?])?];
            js.call_static(hooks, "policy", &args)
        }
        "parseErrorBody" => parse_error_body(js, input("0")?, hooks),
        _ => super::http_surface_io::dispatch(js, &action, &inputs, hooks),
    }
}

fn parse_error_body<J: Js>(js: J, raw: J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.is_undefined(&raw) {
        return Err(js.error("TypeError", "Cannot read properties of undefined (reading 'slice')"));
    }
    if js.type_of(&raw) != Type::String
        && let Err(error) = js.parse(raw.clone())
    {
        js.caught(error)?;
        return Err(js.error("TypeError", "raw.slice is not a function"));
    }
    let args = [js.string("parseErrorBody"), js.array(&[raw])?];
    let parsed = js.call_static(hooks, "policy", &args)?;
    let mut message = js.get_static(&parsed, "message")?;
    if js.nullish(&message) {
        message = js.undefined();
    }
    js.record_static(&[("message", message), ("detail", js.get_static(&parsed, "detail")?)])
}

fn layer<J: Js>(js: J, headers: J::Value) -> JsResult<J> {
    js.record_static(&[("layer", js.string("endpoint")), ("headers", headers)])
}

fn merged<J: Js>(js: J, hooks: &J::Value, layers: &[J::Value]) -> JsResult<J> {
    let result = js.call_static(hooks, "mergeHeaderLayers", &[js.array(layers)?])?;
    js.get_static(&result, "headers")
}

fn endpoint_headers<J: Js>(js: J, headers: J::Value, defaults: J::Value, hooks: &J::Value) -> JsResult<J> {
    // A rejected default must leave even the ownKeys trap of the caller's headers untouched.
    let fixed = merged(js, hooks, &[layer(js, defaults)?])?;
    if js.type_of(&headers) != Type::Function {
        let headers = if js.nullish(&headers) { js.object()? } else { headers };
        let captured = merged(js, hooks, &[layer(js, fixed)?, layer(js, headers)?])?;
        return bind_callback(js, &captured, move |[fixed, _, _]| Ok(fixed));
    }
    let state = js.record_static(&[("fixed", fixed), ("headers", headers), ("hooks", hooks.clone())])?;
    bind_callback(js, &state, move |[state, context, _]| {
        let headers = js.invoke(&js.get_object_static(&state, "headers")?, &js.undefined(), &[context])?;
        let hooks = js.get_object_static(&state, "hooks")?;
        merged(
            js,
            &hooks,
            &[layer(js, js.get_object_static(&state, "fixed")?)?, layer(js, headers)?],
        )
    })
}

fn bounded_catalog<J: Js>(js: J, [value, max_models, max_bytes]: [J::Value; 3], hooks: &J::Value) -> JsResult<J> {
    let facts = serde_json::json!([null, js.numeric(&max_models), js.numeric(&max_bytes), true]);
    super::values::policy((js, hooks), "boundedCatalog", &facts, |kind, _| {
        let size = match kind {
            "length" if super::values::is_array(js, &value)? => js.get_static(&value, "length")?,
            "bytes" => catalog_bytes(js, value.clone())?,
            _ => return Ok(serde_json::Value::Null),
        };
        Ok(serde_json::json!(js.numeric(&size)))
    })?;
    js.call_static(hooks, "detachedFrozen", &[value])
}

pub(super) fn catalog_bytes<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let text = match js.call(&js.global_value("JSON")?, "stringify", &[value]) {
        Ok(text) => text,
        Err(thrown) => {
            let cause = js.caught(thrown)?;
            let options = js.record_static(&[("cause", cause)])?;
            let message = js.string("model catalog must be JSON-serializable");
            let error = js.construct(&js.global_value("TypeError")?, &[message, options])?;
            return Err(js.throw(error));
        }
    };
    let encoded = js.call(&js.new_instance("TextEncoder", &[])?, "encode", &[text])?;
    js.get_static(&encoded, "byteLength")
}

/// The codec a translator carries under the shared marker symbol, read without invoking getters.
pub(super) fn marker_of<J: Js>(js: J, translate: &J::Value, hooks: &J::Value) -> JsResult<J> {
    if js.type_of(translate) != Type::Function {
        return Ok(js.undefined());
    }
    let args = [translate.clone(), js.get_static(hooks, "marker")?];
    let descriptor = js.call(&js.global_value("Object")?, "getOwnPropertyDescriptor", &args)?;
    if js.is_undefined(&descriptor) {
        return Ok(descriptor);
    }
    js.get_static(&descriptor, "value")
}

fn request_id<J: Js>(js: J, headers: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let get = bind_callback(js, headers, move |[headers, name, _]| {
        let value = js.call_static(&headers, "get", &[name])?;
        if js.is_undefined(&value) {
            return Err(js.error("TypeError", "Cannot read properties of undefined (reading 'length')"));
        }
        Ok(value)
    })?;
    let args = [
        js.string("requestId"),
        js.array(&[])?,
        js.record_static(&[("get", get)])?,
    ];
    let id = js.call_static(hooks, "policy", &args)?;
    if js.type_of(&id) == Type::Null {
        return Ok(js.undefined());
    }
    js.call_static(hooks, "ProviderRequestId", &[id])
}
