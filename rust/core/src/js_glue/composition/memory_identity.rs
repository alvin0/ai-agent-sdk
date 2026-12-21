use super::{Js, JsResult, Type, capture_effects, capture_effects_with, from_host, scalar, to_host};
use serde_json::{Map, Value, json};

pub(super) fn key<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let binding = js.get_static(args, "0")?;
    let agent = js.get_static(args, "1")?;
    let conversation = js.get_static(args, "2")?;
    let result = capture_effects(
        js,
        |host| crate::memory::dispatch_config("key", &Value::Null, host),
        |effect, _| match effect {
            "scopeKind" => scope_field(js, &binding, "kind"),
            "fixedKey" => scope_field(js, &binding, "key"),
            "namespace" => scope_field(js, &binding, "namespace"),
            "agent" => identity(js, &agent),
            "conversation" => identity(js, &conversation),
            _ => Err(js.error("Error", "Unknown memory key effect")),
        },
    )?;
    let value = to_host(js, &result)?;
    if result.is_string() {
        Ok(value)
    } else {
        js.stringify(value)
    }
}

fn scope_field<J: Js>(js: J, binding: &J::Value, name: &'static str) -> JsResult<J, Value> {
    let scope = js.get_static(binding, "scope")?;
    from_host(js, js.get_static(&scope, name)?)
}

fn identity<J: Js>(js: J, value: &J::Value) -> JsResult<J, Value> {
    if js.type_of(value) != Type::String {
        return Ok(Value::Null);
    }
    let bytes = js.utf8_bytes(value).unwrap_or(f64::INFINITY);
    Ok(json!([from_host(js, value.clone())?, from_host(js, js.number(bytes))?]))
}

pub(super) fn resume<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let input = js.get_static(args, "0")?;
    let binding = js.get_static(args, "1")?;
    let error_class = js.get_static(args, "2")?;
    let facts = resume_facts(js, input, &binding)?;
    capture_effects_with::<J>(
        |host| crate::composition::dispatch("memoryResume", &facts, host),
        |_, _| Err(js.error("Error", "Unknown memory resume effect")),
        |fault| {
            let text = |key| js.string(fault.get(key).and_then(Value::as_str).unwrap_or_default());
            match js.construct(&error_class, &[text("message"), text("code")]) {
                Ok(error) => js.throw(error),
                Err(error) => error,
            }
        },
    )?;
    Ok(js.undefined())
}

fn resume_facts<J: Js>(js: J, input: J::Value, binding: &J::Value) -> JsResult<J, Value> {
    let descriptor = js.call_static(
        &js.global_value("Object")?,
        "getOwnPropertyDescriptor",
        &[input, js.string("memoryBindingId")],
    )?;
    let accessor = !js.is_undefined(&descriptor) && !js.has(&descriptor, "value")?;
    let id = js.opt_get(&descriptor, "value")?;
    let binding_id = js.opt_get(binding, "bindingId")?;
    let mut facts = Map::new();
    facts.insert("accessor".into(), json!(accessor));
    if !js.is_undefined(&id) {
        facts.insert("id".into(), scalar(js, id)?);
    }
    if !js.is_undefined(&binding_id) {
        facts.insert("binding".into(), from_host(js, binding_id)?);
    }
    Ok(Value::Object(facts))
}
