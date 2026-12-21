use super::{
    Js, JsResult, Type,
    sync_policy::{decode, encode, run, text},
};
use crate::{
    embedding::{defaults::COUNTER_KEYS, validation},
    leaf,
};
use serde_json::{Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get(args, "0")?).unwrap_or_default();
    let value = js.get(args, "1")?;
    match operation.as_str() {
        "embeddingProfile" => default_profile(js, value, &js.get(args, "2")?),
        "embeddingSpace" => space(js, &[value], &operation),
        "embeddingSpaces" => space(js, &[value, js.get(args, "2")?], &operation),
        "embeddingUsage" => {
            let numbers = COUNTER_KEYS
                .iter()
                .map(|key| Ok(counter(js, &value, key)?.map_or(Value::Null, leaf::retry::number_fact)))
                .collect::<JsResult<J, Vec<_>>>()?;
            // Absence must remain distinct from malformed data.
            policy(js, &operation, &json!(numbers))
        }
        "hasEmbeddingUsage" => has_usage(js, &value),
        "usageBatch" => {
            // Capture after all settlements. Never stringify an adapter-owned
            // usage value: even malformed or throwing fields are independent.
            let rows = js
                .elements(&value)?
                .iter()
                .map(|row| usage_evidence(js, row))
                .collect::<JsResult<J, Vec<_>>>()?;
            decode(js, Value::Array(rows))
        }
        "usageEvidence" => decode(js, usage_evidence(js, &value)?),
        "unknownEmbeddingModel" => unknown_model(js, value, js.get(args, "2")?, &js.get(args, "3")?),
        _ => Err(js.error("TypeError", "Unknown embedding facade operation")),
    }
}

fn default_profile<J: Js>(js: J, model: J::Value, request: &J::Value) -> JsResult<J> {
    let output = run(js, (leaf::dispatch, "embeddingProfile", &Value::Null), |kind, field| {
        let field = field.as_str().unwrap_or_default();
        match (kind, field) {
            ("model", "modelRevision") => Ok(json!(!js.is_undefined(&js.get(&model, field)?))),
            ("model", "modelRevisionValue") => optional(js, js.get(&model, "modelRevision")?),
            ("model", _) => text(js, js.call(&js.string(""), "concat", &[js.get(&model, field)?])?),
            ("request", _) => optional(js, js.get(request, field)?),
            ("supported", _) => Ok(json!(
                js.equal(&js.get(&js.get(&model, field)?, "state")?, &js.string("supported"))
            )),
            ("declared", _) => optional(js, js.get(&js.get(&model, field)?, "value")?),
            _ => Err(js.error("Error", "Unknown embedding profile effect")),
        }
    })?;
    decode(js, output)
}

fn optional<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    if js.is_undefined(&value) {
        Ok(Value::Null)
    } else {
        encode(js, value)
    }
}

pub(super) fn space<J: Js>(js: J, profiles: &[J::Value], operation: &str) -> JsResult<J> {
    let mut post = js.undefined();
    let output = run(js, (leaf::dispatch, operation, &Value::Null), |kind, payload| {
        if kind == "postProcessing" {
            post = js.get(profile_at(js, profiles, &payload)?, "postProcessing")?;
            return Ok(json!(!js.is_undefined(&post)));
        }
        let side = payload.get(0).unwrap_or(&Value::Null);
        let field = payload.get(1).and_then(Value::as_str).unwrap_or_default();
        let value = if matches!(field, "kind" | "revision") {
            js.get(&post, field)?
        } else {
            js.get(profile_at(js, profiles, side)?, field)?
        };
        if field == "dimensions" {
            return Ok(json!([text(js, js.global_call("String", &[value])?)?, false]));
        }
        if js.type_of(&value) == Type::String {
            return Ok(json!([text(js, value)?, true]));
        }
        let quoted = escape(js, &value, r"\\", r"\\\\")?;
        let quoted = escape(js, &quoted, r"\|", r"\|")?;
        Ok(json!([text(js, js.global_call("String", &[quoted])?)?, false]))
    })?;
    decode(js, output)
}

fn escape<J: Js>(js: J, value: &J::Value, pattern: &str, replacement: &str) -> JsResult<J> {
    let regex = js.new_instance("RegExp", &[js.string(pattern), js.string("g")])?;
    js.call(value, "replace", &[regex, js.string(replacement)])
}

fn profile_at<'a, J: Js>(js: J, profiles: &'a [J::Value], key: &Value) -> JsResult<J, &'a J::Value> {
    key.as_u64()
        .and_then(|key| usize::try_from(key).ok())
        .and_then(|key| profiles.get(key))
        .ok_or_else(|| js.error("TypeError", "Missing embedding profile argument"))
}

pub(super) fn same_space<J: Js>(js: J, actual: &J::Value, expected: &J::Value) -> JsResult<J> {
    if js.type_of(actual) != Type::String {
        return Ok(js.boolean(false));
    }
    let actual = encode(js, actual.clone())?;
    let expected = encode(js, expected.clone())?;
    let (actual, expected) = (
        actual.as_str().unwrap_or_default(),
        expected.as_str().unwrap_or_default(),
    );
    let actual = crate::js_json_utf16::units(actual);
    let expected = crate::js_json_utf16::units(expected);
    Ok(js.boolean(validation::space_matches(&actual, &expected)))
}

fn counter<J: Js>(js: J, source: &J::Value, key: &str) -> JsResult<J, Option<f64>> {
    if js.nullish(source) || js.type_of(source) != Type::Object {
        return Ok(None);
    }
    match js.get(source, key) {
        Ok(value) if js.is_undefined(&value) => Ok(None),
        Ok(value) => Ok(Some(js.numeric(&value).unwrap_or(f64::NAN))),
        Err(error) => {
            js.caught(error)?;
            Ok(Some(f64::NAN))
        }
    }
}

fn has_usage<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    if !js.is_undefined(value) {
        for &key in COUNTER_KEYS {
            if !js.is_undefined(&js.get(value, key)?) {
                return Ok(js.boolean(true));
            }
        }
    }
    Ok(js.boolean(false))
}

fn usage_evidence<J: Js>(js: J, value: &J::Value) -> JsResult<J, Value> {
    if js.is_undefined(value) {
        return Ok(Value::Null);
    }
    let fact = |key| counter(js, value, key).map(|v| v.map_or(Value::Null, leaf::retry::number_fact));
    Ok(json!({"input":fact("inputTokens")?,"total":fact("totalTokens")?}))
}

fn unknown_model<J: Js>(js: J, provider: J::Value, model: J::Value, capabilities: &J::Value) -> JsResult<J> {
    let result = js.record(&[("provider", provider), ("id", model.clone()), ("name", model)])?;
    js.spread(&result, capabilities.clone())?;
    Ok(result)
}

fn policy<J: Js>(js: J, operation: &str, input: &Value) -> JsResult<J> {
    let output = run(js, (leaf::dispatch, operation, input), |_, _| Ok(Value::Null))?;
    decode(js, output)
}
