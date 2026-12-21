use super::values::{Handles, freeze, js_value, json_value, policy};
use crate::js_glue::{Js, JsResult};
use serde_json::{Map, Value, json};
use std::slice::from_ref;

const FIELDS: &[&str] = &[
    "id",
    "name",
    "description",
    "dimensions",
    "defaultDimensions",
    "maxInputTokens",
    "maxBatchItems",
    "maxBatchTokens",
    "maxBatchBytes",
    "purposeHandling",
    "normalization",
    "compatibilityIdentity",
];

pub(super) fn read<J: Js>(
    js: J,
    method: &str,
    [provider, selector, models]: [J::Value; 3],
    hooks: &J::Value,
) -> JsResult<J> {
    let mut handles = Handles::new(js)?;
    let provider = json_value(js, js.array(&[provider])?)?;
    let provider = provider.get(0);
    let info = if method == "embeddingCatalogModel" {
        let captured = capture(js, &mut handles, &selector)?;
        policy((js, hooks), "embedding", &json!([provider, captured]), |_, _| {
            Ok(Value::Null)
        })?
    } else {
        let encoded_id = json_value(js, js.array(from_ref(&selector))?)?;
        policy(
            (js, hooks),
            "resolvedEmbedding",
            &json!([provider, encoded_id.get(0), 0]),
            |_, _| {
                let id = selector.clone();
                let matches =
                    js.function(move |[model, _, _]| Ok(js.boolean(js.equal(&js.get(&model, "id")?, &id))))?;
                capture(js, &mut handles, &js.call(&models, "find", &[matches])?)
            },
        )?
    };
    let output = js.object()?;
    for (key, value) in info.as_object().into_iter().flatten() {
        let value = match value.get("state").and_then(Value::as_str) {
            Some("supported") => freeze(
                js,
                js.record(&[
                    ("state", js.string("supported")),
                    (
                        "value",
                        decode(js, &handles, value.get("value").unwrap_or(&Value::Null))?,
                    ),
                ])?,
            )?,
            Some(state @ ("unknown" | "unsupported")) => marker(js, hooks, state)?,
            _ => decode(js, &handles, value)?,
        };
        js.set(&output, key, &value)?;
    }
    Ok(output)
}

fn capture<J: Js>(js: J, handles: &mut Handles<J>, model: &J::Value) -> JsResult<J, Value> {
    if !js.truthy(model) {
        return Ok(Value::Null);
    }
    let mut captured = Map::new();
    for &key in FIELDS {
        let value = js.get(model, key)?;
        if js.is_undefined(&value) || (matches!(key, "id" | "name") && js.nullish(&value)) {
            continue;
        }
        let value = if key == "purposeHandling" && js.equal(&value, &js.string("unsupported")) {
            Value::String("unsupported".into())
        } else {
            json!({ "handle": handles.put(value)? })
        };
        captured.insert(key.into(), value);
    }
    Ok(Value::Object(captured))
}

fn marker<J: Js>(js: J, hooks: &J::Value, state: &str) -> JsResult<J> {
    let existing = js.get(hooks, state)?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let marker = freeze(js, js.record(&[("state", js.string(state))])?)?;
    js.set(hooks, state, &marker)?;
    Ok(marker)
}

fn decode<J: Js>(js: J, handles: &Handles<J>, value: &Value) -> JsResult<J> {
    if let Some(handle) = value.get("handle") {
        Ok(handles.get(handle))
    } else {
        js_value(js, value)
    }
}
