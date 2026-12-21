//! Keep snapshot and merge continuations in Rust. Only actual host objects,
//! not the policy's bookkeeping, need to escape to JavaScript.
use super::{
    request_slots::Slots,
    values::{is_array, js_value, policy},
};
use crate::js_glue::{Js, JsResult, Type};
use serde_json::{Value, json};

const RECORDS: [&str; 4] = ["headers", "baseHeaders", "query", "body"];

pub(super) fn dispatch<J: Js>(js: J, action: &str, inputs: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = |index: &'static str| js.get_static(inputs, index);
    match action {
        "configuration" => configuration(js, input("0")?, hooks),
        "mergeBody" => merge_body(js, input("0")?, input("1")?, hooks),
        _ => Err(js.error("TypeError", "Unknown provider HTTP surface operation")),
    }
}

fn plain<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if js.type_of(value) != Type::Object || is_array(js, value)? {
        return Ok(false);
    }
    let object = js.global_value("Object")?;
    let proto = js.call(&object, "getPrototypeOf", std::slice::from_ref(value))?;
    Ok(js.type_of(&proto) == Type::Null || js.equal(&proto, &js.get(&object, "prototype")?))
}

fn spread_copy<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    let copy = js.object()?;
    js.spread(&copy, value)?;
    Ok(copy)
}

fn frozen<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn configuration<J: Js>(js: J, options: J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut output = js.undefined();
    let mut models = None;
    let mut auth = js.undefined();
    let mut records = js.undefined();
    // The configuration policy requests these values in getter order. It
    // only passes the opaque fields through, so store them directly here.
    let mut bounds = policy((js, hooks), "configuration", &json!([null, true]), |kind, input| {
        match kind {
            "option" => return super::transport_config::option(js, &options, &input),
            "models" => {
                let catalog = js.get_static(&options, "models")?;
                if !js.is_undefined(&catalog) {
                    let args = [
                        js.get_static(&options, "models")?,
                        js_value(js, input.get("maxCatalogModels").unwrap_or(&Value::Null))?,
                        js_value(js, input.get("maxCatalogBytes").unwrap_or(&Value::Null))?,
                    ];
                    models = Some(js.call_static(hooks, "boundedCatalog", &args)?);
                }
            }
            "spread" => output = spread_copy(js, options.clone())?,
            "auth" => auth = copy_auth(js, &options)?,
            "records" => records = copy_records(js, &options)?,
            _ => return Err(js.error("TypeError", "Unknown configuration effect")),
        }
        Ok(Value::Null)
    })?;
    if let Some(fields) = bounds.as_object_mut() {
        fields.remove("auth");
        fields.remove("records");
    }
    js.spread(&output, js_value(js, &bounds)?)?;
    js.set_static(&output, "auth", &auth)?;
    if let Some(catalog) = models {
        js.set_static(&output, "models", &catalog)?;
    }
    js.spread(&output, records)?;
    frozen(js, output)
}

fn copy_auth<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let auth = js.get_static(options, "auth")?;
    let schemes = if is_array(js, &auth)? {
        js.elements(&auth)?
    } else {
        vec![auth]
    };
    let mut copies = Vec::with_capacity(schemes.len());
    for scheme in schemes {
        copies.push(frozen(js, spread_copy(js, scheme)?)?);
    }
    frozen(js, js.array(&copies)?)
}

fn copy_records<J: Js>(js: J, options: &J::Value) -> JsResult<J> {
    let captured = js.object()?;
    for name in RECORDS {
        if js.is_undefined(&js.get_static(options, name)?) {
            continue;
        }
        if matches!(name, "headers" | "query") && js.type_of(&js.get_static(options, name)?) == Type::Function {
            continue;
        }
        let value = js.get_static(options, name)?;
        js.set(&captured, name, &frozen(js, spread_copy(js, value)?)?)?;
    }
    Ok(captured)
}

fn merge_body<J: Js>(js: J, base: J::Value, overlay: J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut slots = Slots::new(js);
    let facts = Value::Array(vec![slots.put(base), slots.put(overlay), Value::Bool(true)]);
    let merged = policy((js, hooks), "mergeBody", &facts, |kind, input| {
        let at = |i: usize| slots.get(input.get(i).unwrap_or(&Value::Null));
        match kind {
            "spread" => {
                let value = slots.get(&input);
                let copy = if plain(js, &value)? {
                    spread_copy(js, value)?
                } else {
                    js.object()?
                };
                Ok(slots.put(copy))
            }
            "enumerate" => {
                let value = slots.get(&input);
                let entries = js.call(&js.global_value("Object")?, "entries", &[value])?;
                let mut rows = Vec::new();
                for entry in js.elements(&entries)? {
                    let item = js.get_static(&entry, "1")?;
                    let null = js.type_of(&item) == Type::Null;
                    let key = slots.put(js.get_static(&entry, "0")?);
                    rows.push(Value::Array(vec![key, slots.put(item), Value::Bool(null)]));
                }
                Ok(Value::Array(rows))
            }
            "property" => {
                let current = js.get(&at(0), &js.text(&at(1)).unwrap_or_default())?;
                Ok(slots.put(current))
            }
            "plain" => Ok(Value::Bool(plain(js, &slots.get(&input))?)),
            "assign" => {
                js.set(&at(0), &js.text(&at(1)).unwrap_or_default(), &at(2))?;
                Ok(Value::Null)
            }
            "delete" => {
                js.call(&js.global_value("Reflect")?, "deleteProperty", &[at(0), at(1)])?;
                Ok(Value::Null)
            }
            _ => Err(js.error("TypeError", "Unknown body merge effect")),
        }
    })?;
    Ok(slots.get(&merged))
}
