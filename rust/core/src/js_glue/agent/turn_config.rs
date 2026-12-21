use super::{Js, JsResult, overlay};
use crate::{agent_loop::config, io::bridge::policy::Fault, js_glue::Type, tool::definition::positive_safe_integer};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let input = js.get(args, "1")?;
    match js.text(&js.get(args, "0")?).as_deref() {
        Some("bounds") => bounds(js, hooks, input),
        Some("snapshot") => snapshot(js, hooks, &input),
        Some(rule) => {
            let name = js.get(args, "2")?;
            let name = js.global_call("String", &[name])?;
            let facts = json!({"rule": rule, "name": js.text(&name), "value": js.numeric(&input)});
            config::dispatch("turnPositive", &facts, &mut |_, _| Ok(Value::Null))
                .map_err(|error| js.error(error.name, &error.message))?;
            Ok(input)
        }
        None => Err(js.error("TypeError", "Unknown turn configuration operation")),
    }
}

fn freeze<J: Js>(js: J, value: J::Value) -> JsResult<J> {
    js.call(&js.global_value("Object")?, "freeze", &[value])
}

fn bounds<J: Js>(js: J, hooks: &J::Value, input: J::Value) -> JsResult<J> {
    let mut base = js.get(hooks, "defaults")?;
    if js.is_undefined(&base) {
        let value = config::dispatch("turnDefaults", &Value::Null, &mut |_, _| Ok(Value::Null))
            .map_err(|error| js.error(error.name, &error.message))?;
        base = js.parse(js.string(&value.to_string()))?;
        js.set(hooks, "defaults", &base)?;
    }
    freeze(js, js.get(&base, "toolBudgetRemindAt")?)?;
    let result = overlay(js, base.clone(), &[])?;
    js.spread(&result, input)?;
    let reminders = js.get(&result, "toolBudgetRemindAt")?;
    let keys = js.call(&js.global_value("Object")?, "keys", &[base])?;
    let mut facts = serde_json::Map::new();
    for key in js.elements(&keys)? {
        let name = js.text(&key).unwrap_or_default();
        let field = if name == "toolBudgetRemindAt" {
            js.undefined()
        } else {
            js.get(&result, &name)?
        };
        let data = match js.type_of(&field) {
            Type::Number => json!(js.numeric(&field)),
            Type::String => json!(js.text(&field)),
            _ => Value::Null,
        };
        facts.insert(name, data);
    }
    let mut thrown = None;
    let unlimited = config::dispatch("turnBounds", &Value::Object(facts), &mut |_, _| {
        reminder_facts(js, &reminders)
            .map(|value| json!(value))
            .map_err(|error| {
                thrown = Some(error);
                Fault {
                    handle: Some(0),
                    ..Fault::new("Error", "Turn reminder read failed")
                }
            })
    })
    .map_err(|error| thrown.unwrap_or_else(|| js.error(error.name, &error.message)))?;
    for key in unlimited.as_array().into_iter().flatten().filter_map(Value::as_str) {
        js.set(&result, key, &js.number(f64::INFINITY))?;
    }
    freeze(js, result)
}

fn reminder_facts<J: Js>(js: J, reminders: &J::Value) -> JsResult<J, bool> {
    if !js.is_array(reminders)? {
        return Ok(false);
    }
    let invalid =
        js.function(move |[value, _, _]| Ok(js.boolean(!js.numeric(&value).is_some_and(positive_safe_integer))))?;
    Ok(!js.truthy(&js.call(reminders, "some", &[invalid])?))
}

fn snapshot<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J> {
    let config = js.object()?;
    let options = js.object()?;
    let mut copied = js.undefined();
    let mut thrown = None;
    config::dispatch("turnSnapshot", &Value::Null, &mut |effect, data| {
        let value = if effect == "spread" {
            overlay(js, input.clone(), &[]).map(|value| {
                copied = value;
                Value::Null
            })
        } else {
            snapshot_field(js, input, (&config, &options), (effect, &data))
        };
        value.map_err(|error| {
            thrown = Some(error);
            Fault {
                handle: Some(0),
                ..Fault::new("Error", "Turn option capture failed")
            }
        })
    })
    .map_err(|error| thrown.unwrap_or_else(|| js.error(error.name, &error.message)))?;
    js.set(&copied, "config", &freeze(js, config)?)?;
    js.spread(&copied, options)?;
    let copied = freeze(js, copied)?;
    js.call(
        hooks,
        "captureRunImageRetention",
        &[copied.clone(), js.get(input, "imageRetention")?],
    )?;
    Ok(copied)
}

fn snapshot_field<J: Js>(
    js: J,
    input: &J::Value,
    (config, options): (&J::Value, &J::Value),
    (effect, data): (&str, &Value),
) -> JsResult<J, Value> {
    let is_config = matches!(effect, "config" | "hasConfig");
    let source = if is_config {
        js.get(input, "config")?
    } else {
        input.clone()
    };
    if effect.starts_with("has") {
        return Ok(json!(
            !js.is_undefined(&js.get(&source, data.as_str().unwrap_or_default())?)
        ));
    }
    let key = data.get(0).and_then(Value::as_str).unwrap_or_default();
    let value = js.get(&source, key)?;
    let captured = if data.get(1).is_some_and(|flag| flag == true) {
        freeze(js, js.call(&js.global_value("Array")?, "from", &[value])?)?
    } else if is_config {
        value
    } else {
        freeze(js, overlay(js, value, &[])?)?
    };
    js.set(if is_config { config } else { options }, key, &captured)?;
    Ok(Value::Null)
}
