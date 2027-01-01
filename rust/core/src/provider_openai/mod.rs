//! OpenAI generation configuration and embedding wire policy.
pub mod constants;
pub mod decision_defaults;
pub mod dual;
pub mod embedding;

use crate::provider_http::policy::{Fault, Host, string};
use serde_json::{Map, Value, json};

pub(crate) fn dispatch(operation: &str, input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    match operation {
        "embeddingBody" => embedding::body(input),
        "embeddingDecode" => embedding::decode(input),
        "embeddingCredential" => embedding::credential(input),
        "embeddingIdentity" => Ok(json!(format!("openai:{}", string(Some(input))))),
        "generationDefaults" => Ok(json!({"api": default_api(), "displayName": "OpenAI", "family": "openai"})),
        "generationDialect" => dialect(input, host),
        "generationRoutes" => routes(input, host),
        "generationKey" => prompt_key(host),
        "generationFallback" => Ok(json!(
            input.get(0).and_then(Value::as_u64) == Some(400)
                && string(input.get(1)).to_lowercase().contains("prompt_cache_key")
        )),
        "generationIsChat" => Ok(json!(
            dual::OpenAiApi::select(string(Some(input))) == dual::OpenAiApi::ChatCompletions
        )),
        "generationThinkTags" => think_tags(host),
        "embeddingBase" => Ok(json!(string(Some(input)).trim_end_matches('/'))),
        "composition" => {
            let preferred =
                host.call("identified", Value::Null)? == true || host.call("credential", Value::Null)? != "function";
            let mut id = if preferred {
                host.call("id", Value::Null)?
            } else {
                Value::Null
            };
            if id.is_null() {
                id = json!("openai");
            }
            Ok(json!({ "preferred": preferred, "id": id }))
        }
        "defaultModel" => {
            let Some(id) = input.get(0).and_then(Value::as_str) else {
                return Ok(Value::Null);
            };
            let routes = input.get(1).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
            let [provider] = routes else {
                return Err(Fault::type_error(
                    "A string defaultModel requires exactly one OpenAI route",
                ));
            };
            Ok(json!({ "provider": provider, "id": id }))
        }
        _ => Err(Fault::type_error("Unknown OpenAI provider operation")),
    }
}

fn think_tags(host: &mut Host<'_>) -> Result<Value, Fault> {
    let explicit = host.call("thinkTags", Value::Null)?;
    if !explicit.is_null() {
        return Ok(explicit);
    }
    let hostname = host.call("hostname", Value::Null)?;
    Ok(json!(!matches!(
        hostname.as_str(),
        Some("api.openai.com" | "api.openai.com.")
    )))
}

/// OpenAI Chat sends the effort directly unless a compatibility profile says otherwise.
pub(crate) fn chat_reasoning_format(configured: Option<&Value>) -> Value {
    configured.cloned().unwrap_or_else(|| json!("openai"))
}

fn dialect(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut output = Map::new();
    if input.get(0).and_then(Value::as_str) == Some("chat-completions") {
        validate_reasoning(host)?;
        let format = host.call("compat", json!("reasoningFormat"))?;
        output.insert("reasoningFormat".into(), chat_reasoning_format(format.get(0)));
        for field in [
            "maxTokensField",
            "systemRole",
            "structuredOutputs",
            "tools",
            "parallelToolCalls",
            "streamUsage",
            "stop",
            "seed",
            "reasoningReplay",
        ] {
            if let Some(value) = host.call("compat", json!(field))?.get(0) {
                output.insert(field.into(), value.clone());
            }
        }
    } else if let Some(value) = host.call("store", Value::Null)?.get(0) {
        output.insert("store".into(), value.clone());
    }
    if let Some(key) = input.get(1).filter(|key| !key.is_null()) {
        output.insert("promptCacheKey".into(), key.clone());
    }
    Ok(Value::Object(output))
}

fn validate_reasoning(host: &mut Host<'_>) -> Result<(), Fault> {
    for (field, valid, allowed) in [
        (
            "reasoningFormat",
            &["openai", "deepseek"][..],
            "'openai', 'deepseek', or false",
        ),
        (
            "reasoningReplay",
            &["auto", "reasoning_content", "reasoning"][..],
            "'auto', 'reasoning_content', 'reasoning', or false",
        ),
    ] {
        if let Some(value) = host.call("compat", json!(field))?.get(0)
            && value != false
            && !value.as_str().is_some_and(|value| valid.contains(&value))
        {
            return Err(Fault::type_error(format!(
                "Chat Completions {field} must be {allowed}, received {value}"
            )));
        }
    }
    Ok(())
}

fn default_api() -> Value {
    json!(dual::OpenAiApi::default().name())
}

fn routes(input: &Value, host: &mut Host<'_>) -> Result<Value, Fault> {
    let default = input
        .get(0)
        .filter(|value| !value.is_null())
        .cloned()
        .unwrap_or_else(default_api);
    let count = input.get(1).and_then(Value::as_u64).unwrap_or_default();
    for index in 0..count {
        let api = host.call("api", json!(index))?;
        if api.get(0).is_some_and(|api| api != &default) {
            return mixed_routes(default, count, host);
        }
    }
    Ok(json!({ "defaultApi": default }))
}

fn mixed_routes(default: Value, count: u64, host: &mut Host<'_>) -> Result<Value, Fault> {
    let mut apis = Vec::new();
    for index in 0..count {
        let id = host.call("id", json!(index))?;
        let api = host.call("api", json!(index))?;
        apis.push(json!([id, api.get(0).filter(|api| !api.is_null()).unwrap_or(&default)]));
    }
    let mut responses = Vec::new();
    let mut chat = Vec::new();
    for (name, target) in [("responses", &mut responses), ("chat-completions", &mut chat)] {
        for index in 0..count {
            let api = host.call("api", json!(index))?;
            if api.get(0).filter(|api| !api.is_null()).unwrap_or(&default) == name {
                target.push(index);
            }
        }
    }
    Ok(json!({ "defaultApi": default, "apis": apis, "responses": responses, "chat": chat }))
}

fn prompt_key(host: &mut Host<'_>) -> Result<Value, Fault> {
    for field in ["promptCacheKey", "compat", "promptCaching"] {
        let value = host.call(field, Value::Null)?;
        if field == "promptCaching" {
            if value == true {
                return host.call("randomId", Value::Null);
            }
        } else if !value.is_null() {
            return Ok(value);
        }
    }
    Ok(Value::Null)
}
