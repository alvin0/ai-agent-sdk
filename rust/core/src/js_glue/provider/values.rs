use crate::{
    js_glue::{Js, JsResult, Type},
    provider_http::policy::{Fault, dispatch},
};
use serde_json::{Value, json};

pub(in crate::js_glue::provider) use crate::js_glue::handles::Handles;

pub(super) fn policy<J: Js>(
    (js, hooks): (J, &J::Value),
    operation: &str,
    input: &Value,
    mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    let mut thrown = None;
    let result = dispatch(operation, input, &mut |kind, value| match effect(kind, value) {
        Ok(value) => Ok(value),
        Err(error) => {
            thrown = Some(error);
            Err(Fault::type_error("JavaScript provider policy effect failed"))
        }
    });
    if let Some(error) = thrown {
        return Err(error);
    }
    result.map_err(|fault| match rehydrate(js, hooks, fault) {
        Ok(value) => js.throw(value),
        Err(error) => error,
    })
}

pub(super) fn rehydrate<J: Js>(js: J, hooks: &J::Value, fault: Fault) -> JsResult<J> {
    let fault = serde_json::to_value(fault).unwrap_or_default();
    let class = fault.get("type").and_then(Value::as_str).unwrap_or("Error");
    let message = js.string(fault.get("message").and_then(Value::as_str).unwrap_or_default());
    let code = fault.get("code").and_then(Value::as_str).unwrap_or_default();
    match class {
        "AgentSdkError" | "ModelError" => js.construct(&js.get(hooks, class)?, &[message, js.string(code)]),
        "TimeoutError" => js.new_instance("DOMException", &[message, js.string(class)]),
        _ => js.new_instance(class, &[message]),
    }
}

pub(super) fn json_value<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::Undefined | Type::Null => return Ok(Value::Null),
        Type::Boolean => return Ok(Value::Bool(js.truthy(&value))),
        Type::Number
            if let Some(n) = js.numeric(&value)
                && n.fract() == 0.0
                && n.abs() <= 9_007_199_254_740_991.0 =>
        {
            return Ok(crate::js_glue::leaf_effect::json_number(n));
        }
        Type::String
            if let Some(text) = js.text(&value)
                && !text.contains('\u{fffd}') =>
        {
            return Ok(Value::String(text));
        }
        _ => {}
    }
    let encoded = js.stringify(value)?;
    serde_json::from_str(&js.text(&encoded).unwrap_or_default())
        .map_err(|error| js.error("SyntaxError", &error.to_string()))
}

pub(super) fn js_value<J: Js>(js: J, value: &Value) -> JsResult<J> {
    match value {
        Value::Null => Ok(js.null()),
        Value::Bool(v) => Ok(js.boolean(*v)),
        Value::String(v) => Ok(js.string(v)),
        Value::Number(v) if let Some(n) = v.as_f64() => Ok(js.number(n)),
        _ => js.parse(js.string(&value.to_string())),
    }
}

pub(super) fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.freeze_object(value)
}

pub(super) fn is_array<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    js.is_array(value)
}

pub(super) fn plain<J: Js>(js: J, value: &J::Value, label: &str) -> JsResult<J> {
    if js.type_of(value) != Type::Object || is_array(js, value)? {
        return Err(js.error("TypeError", &format!("{label} must be an object")));
    }
    if !plain_prototype(js, value)? {
        return Err(js.error("TypeError", &format!("{label} must be a plain object")));
    }
    Ok(value.clone())
}

pub(super) fn plain_prototype<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    let object = js.global_value("Object")?;
    let prototype = js.call_static(&object, "getPrototypeOf", std::slice::from_ref(value))?;
    Ok(js.type_of(&prototype) == Type::Null || js.equal(&prototype, &js.get_static(&object, "prototype")?))
}

pub(super) fn descriptor<J: Js>(js: J, source: &J::Value, key: J::Value) -> JsResult<J> {
    js.descriptor(source, &key)
}

pub(super) fn own_data<J: Js>(js: J, source: &J::Value, key: J::Value, required: bool) -> JsResult<J> {
    let desc = descriptor(js, source, key.clone())?;
    if js.is_undefined(&desc) {
        if !required {
            return Ok(js.undefined());
        }
        return Err(key_error(js, &key, "Missing ", ""));
    }
    if !js.has(&desc, "value")? {
        return Err(key_error(js, &key, "", " must not be an accessor"));
    }
    js.get_static(&desc, "value")
}

fn key_error<J: Js>(js: J, key: &J::Value, prefix: &str, suffix: &str) -> J::Error {
    let result = (|| {
        let key = js.global_call("String", std::slice::from_ref(key))?;
        let message = js.call(&js.string(prefix), "concat", &[key, js.string(suffix)])?;
        js.new_instance("TypeError", &[message])
    })();
    match result {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

pub(super) fn capture<J: Js>(js: J, source: &J::Value, key: J::Value, required: bool) -> JsResult<J> {
    let function = own_data(js, source, key.clone(), required)?;
    if !required && js.is_undefined(&function) {
        return Ok(function);
    }
    if js.type_of(&function) != Type::Function {
        return Err(key_error(js, &key, "", " must be a function"));
    }
    // The apply trap receives the original argument array without consulting
    // a callable's own properties. Proxies and functions may expose getters.
    let source = source.clone();
    let apply = js.function(move |[_, _, args]| js.invoke(&function, &source, &js.elements(&args)?))?;
    js.new_instance("Proxy", &[apply.clone(), js.record_static(&[("apply", apply)])?])
}

pub(super) fn identifier<J: Js>(js: J, hooks: &J::Value, [value, max, label]: [J::Value; 3]) -> JsResult<J> {
    policy(
        (js, hooks),
        "identifier",
        &json!([js.text(&value), json_value(js, max)?, js.text(&label)]),
        |_, _| Ok(Value::Null),
    )?;
    Ok(value)
}

pub(super) fn entries<J: Js>(js: J, value: J::Value) -> JsResult<J, Vec<J::Value>> {
    js.elements(&js.call(&js.global_value("Object")?, "entries", &[value])?)
}

pub(super) fn from_entries<J: Js>(js: J, values: &[J::Value]) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "fromEntries", &[js.array(values)?])
}

pub(super) fn fields<J: Js>(js: J, value: &Value, handles: &Handles<J>) -> JsResult<J> {
    let record = js.object()?;
    for (key, id) in value.as_object().into_iter().flatten() {
        js.set(&record, key, &handles.get(id))?;
    }
    Ok(record)
}
