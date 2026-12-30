use crate::decision::get;
mod decode;

use super::{
    Outcome, TextMode,
    input::{bounded, fields},
    invalid, js_trim, malformed, string,
};
use serde_json::{Map, Value, json};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Provider {
    Typesafe,
    OpenAi,
}

impl Provider {
    pub(super) fn read(value: &Value) -> Option<Self> {
        match string(value) {
            "typesafe" => Some(Self::Typesafe),
            "openai" => Some(Self::OpenAi),
            _ => None,
        }
    }

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Typesafe => "TypeSafe",
            Self::OpenAi => "OpenAI Decisions",
        }
    }

    fn capabilities(self) -> Value {
        let mut caps = json!({ "questionTypes": ["choice", "score", "boolean"],
            "maxChoiceOptions": 255, "maxScoreLevels": 10 });
        if self == Self::OpenAi {
            super::put(&mut caps, "maxQuestions", json!(400));
        }
        caps
    }
}

pub(super) fn policy(op: &str, input: &Value, text: TextMode) -> Outcome {
    let provider = Provider::read(get(input, "kind")).ok_or_else(|| invalid("Unknown decision provider"))?;
    match op {
        "providerConfig" => config(provider, input, text),
        "providerHeaders" => headers(provider, input),
        "providerCatalog" => catalog(provider, input, text),
        "providerUsage" => decode::usage(provider, get(input, "value")),
        "providerDecode" => decode::decode(
            provider,
            get(input, "value"),
            get(input, "questions"),
            (input.get("requestId"), text),
        ),
        "providerTarget" => target(provider, input, text).map(|()| Value::Null),
        _ => plan(provider, input, text),
    }
}

pub(super) use decode::{decode, usage};

pub(super) fn config(provider: Provider, input: &Value, text: TextMode) -> Outcome {
    let label = provider.label();
    if get(input, "validUrl") != true {
        return Err(json!({ "type": "Error", "message":
            format!("{label} requires an HTTPS API root without credentials, query or fragment") }));
    }
    let url = string(get(input, "url"));
    let root = match provider {
        Provider::Typesafe => url.strip_suffix('/').unwrap_or(url),
        Provider::OpenAi => url.trim_end_matches('/'),
    };
    let mut options = json!({ "baseUrl": root, "capabilities": provider.capabilities() });
    for (key, fallback) in [
        ("requestTimeoutMs", 2_147_483_647_u32),
        ("maxRequestBytes", 2_097_152),
        ("maxResponseBytes", 4_194_304),
    ] {
        let result = input
            .get(key)
            .filter(|value| !value.is_null())
            .cloned()
            .unwrap_or_else(|| json!(fallback));
        if !bounded(&result, 1.0, 2_147_483_647.0) {
            return Err(json!({ "type": "Error", "message": format!("Invalid {label} {key}") }));
        }
        super::put(&mut options, key, result);
    }
    if let Some(safety) = input.get("safetyIdentifier")
        && !safety
            .as_str()
            .is_some_and(|v| !js_trim(v).is_empty() && text.lengths(v).0 <= 128)
    {
        return Err(json!({ "type": "Error", "message": "Invalid OpenAI Decisions safetyIdentifier" }));
    }
    Ok(options)
}

pub(super) fn headers(provider: Provider, input: &Value) -> Outcome {
    let label = provider.label();
    let typesafe = provider == Provider::Typesafe;
    let header_label = if typesafe { "custom headers" } else { "headers" };
    if get(input, "bodyOverride") == true {
        let field = if typesafe { "providerOptions.body" } else { "body" };
        return Err(invalid(format!("{label} does not support {field} overrides")));
    }
    if get(input, "invalidHeaders") == true {
        return Err(invalid(format!("Invalid {label} {header_label}")));
    }
    let mut headers = Map::new();
    for header in get(input, "headers").as_array().into_iter().flatten() {
        let name = string(get(header, 0));
        let value = get(header, 1);
        if !typesafe && (!valid_header_name(name) || !value.as_str().is_some_and(valid_header_value)) {
            return Err(invalid(format!("Invalid {label} headers")));
        }
        let key = name.to_ascii_lowercase();
        if matches!(
            key.as_str(),
            "authorization" | "content-type" | "accept" | "host" | "content-length" | "traceparent"
        ) {
            return Err(invalid(format!(
                "{label} {header_label} cannot override transport headers"
            )));
        }
        let value = if typesafe {
            string(value)
        } else {
            js_trim(string(value))
        };
        headers.insert(key, json!(value));
    }
    Ok(Value::Object(headers))
}

fn valid_header_name(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&b))
}

fn valid_header_value(value: &str) -> bool {
    value
        .chars()
        .all(|c| matches!(c, '\t' | ' '..='~' | '\u{80}'..='\u{ff}'))
}

fn catalog(provider: Provider, input: &Value, text: TextMode) -> Outcome {
    let model_info = |name: &Value| {
        json!({
            "provider": get(input, "provider"), "id": name, "name": name, "capabilities": provider.capabilities(),
        })
    };
    if input.get("model").is_some() {
        return Ok(model_info(get(input, "model")));
    }
    if provider == Provider::OpenAi {
        return Ok(json!([model_info(&json!("gpt-6-luna"))]));
    }
    let raw = decode::object(provider, get(input, "value"))?;
    let list = raw
        .get("models")
        .and_then(Value::as_array)
        .filter(|list| list.len() <= 1024)
        .ok_or_else(|| malformed("Invalid TypeSafe model catalog"))?;
    let mut models = Vec::with_capacity(list.len());
    for entry in list {
        decode::object(provider, entry)?;
        super::input::identifier(get(entry, "name"), "Model id", true, text)
            .map_err(|_| malformed("Invalid TypeSafe model id"))?;
        models.push(model_info(get(entry, "name")));
    }
    Ok(json!(models))
}

pub(super) fn target(provider: Provider, input: &Value, text: TextMode) -> Result<(), Value> {
    let label = provider.label();
    for field in ["provider", "model"] {
        if !get(input, field)
            .as_str()
            .is_some_and(|v| !js_trim(v).is_empty() && (provider == Provider::Typesafe || text.lengths(v).0 <= 256))
        {
            return Err(invalid(format!("{label} requires provider and model identifiers")));
        }
    }
    Ok(())
}

pub(super) fn plan(provider: Provider, input: &Value, text: TextMode) -> Outcome {
    let label = provider.label();
    target(provider, input, text)?;
    let body = if provider == Provider::Typesafe {
        typesafe_wire(input, text)
    } else {
        openai_wire(input, text)
    };
    let max = get(input, "maxRequestBytes").as_u64().unwrap_or(2_097_152);
    if body.len() as u64 > max {
        return Err(invalid(format!("{label} request exceeds byte limit")));
    }
    let default = get(input, "requestTimeoutMs").as_u64().unwrap_or(2_147_483_647);
    let timeout = get(input, "timeoutMs").as_u64().unwrap_or(default).min(default);
    Ok(json!({ "body": text.pack(body), "timeout": timeout,
        "path": if provider == Provider::Typesafe { "systemone" } else { "decisions" } }))
}

fn typesafe_wire(input: &Value, mode: TextMode) -> String {
    let questions: Map<_, _> = get(input, "questions")
        .as_object()
        .into_iter()
        .flat_map(fields)
        .map(|(name, question)| {
            let (kind, criteria) = match string(get(question, "type")) {
                "choice" => ("choice", question.get("options")),
                "score" => ("score", question.get("levels")),
                _ => ("noul", question.get("criteria")),
            };
            let mut wire = json!({ "type": kind, "instructions": get(question, "instructions") });
            if let Some(criteria) = criteria {
                super::put(&mut wire, "criteria", criteria.clone());
            }
            (name.clone(), wire)
        })
        .collect();
    mode.stringify(&json!({ "questions": questions, "model": get(input, "model"), "state": get(input, "state") }))
}

fn text(value: &Value, mode: TextMode) -> String {
    value
        .as_str()
        .map_or_else(|| mode.pack(mode.stringify(value)), str::to_owned)
}

fn openai_wire(input: &Value, mode: TextMode) -> String {
    let questions: Vec<_> = get(input, "questions")
        .as_object()
        .into_iter()
        .flat_map(fields)
        .map(|(name, q)| openai_question(name, q, mode))
        .collect();
    let mut wire =
        json!({ "model": get(input, "model"), "input": text(get(input, "state"), mode), "questions": questions });
    if let Some(safety) = input.get("safetyIdentifier") {
        super::put(&mut wire, "safety_identifier", safety.clone());
    }
    mode.stringify(&wire)
}

fn openai_question(name: &str, question: &Value, mode: TextMode) -> Value {
    let mut instructions = text(get(question, "instructions"), mode);
    match string(get(question, "type")) {
        "choice" => {
            let choices: Vec<_> = get(question, "options")
                .as_object()
                .into_iter()
                .flat_map(fields)
                .map(|(key, detail)| {
                    let mut choice = json!({ "value": key });
                    if !detail.is_null() {
                        super::put(&mut choice, "description", json!(text(detail, mode)));
                    }
                    choice
                })
                .collect();
            json!({ "type": "choice", "name": name, "instructions": instructions, "choices": choices })
        }
        "score" => {
            let levels: Vec<_> = get(question, "levels")
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(i, value)| json!({ "label": i.to_string(), "description": text(value, mode) }))
                .collect();
            json!({ "type": "score", "name": name, "instructions": instructions, "levels": levels })
        }
        _ => {
            if let Some(criteria) = question.get("criteria") {
                instructions.push_str("\n\nBoolean criteria (true and false):\n");
                instructions.push_str(&mode.pack(mode.stringify(criteria)));
            }
            json!({ "type": "predicate", "name": name, "instructions": instructions })
        }
    }
}
