use super::Provider;
use crate::decision::get;
use crate::decision::{Outcome, TextMode, fault, input::fields, malformed, put, result, string};
use serde_json::{Map, Value, json};

fn bad(provider: Provider, detail: &str) -> Value {
    malformed(format!("{} {detail}", provider.label()))
}

pub(super) fn object(provider: Provider, value: &Value) -> Result<&Map<String, Value>, Value> {
    let detail = if provider == Provider::Typesafe {
        "returned an invalid response object"
    } else {
        "returned an invalid object"
    };
    value.as_object().ok_or_else(|| bad(provider, detail))
}

pub(in crate::decision) fn usage(provider: Provider, value: &Value) -> Outcome {
    let Some(usage) = object(provider, value)?.get("usage") else {
        return Ok(Value::Null);
    };
    let raw = object(provider, usage)?;
    let mut usage = Map::new();
    copy(&mut usage, "inputTokens", raw.get("input_tokens"));
    copy(&mut usage, "outputTokens", raw.get("output_tokens"));
    if provider == Provider::OpenAi {
        copy(&mut usage, "totalTokens", raw.get("total_tokens"));
        if let Some(input) = raw.get("input_tokens_details") {
            let input = object(provider, input)?;
            let read = input.get("cached_tokens");
            let write = input.get("cache_write_tokens");
            if let Some(total) = usage.get("inputTokens").and_then(Value::as_f64) {
                usage.insert(
                    "inputTokens".into(),
                    json!(total - cache_counter(read)? - cache_counter(write)?),
                );
            }
            copy(&mut usage, "cacheReadTokens", read);
            copy(&mut usage, "cacheWriteTokens", write);
        }
        if let Some(output) = raw.get("output_tokens_details") {
            copy(
                &mut usage,
                "reasoningTokens",
                object(provider, output)?.get("reasoning_tokens"),
            );
        }
    }
    if !result::usage_valid(&usage) {
        return Err(if provider == Provider::Typesafe {
            malformed("Invalid TypeSafe usage counters")
        } else {
            bad(provider, "returned invalid usage counters")
        });
    }
    Ok(Value::Object(usage))
}

fn cache_counter(value: Option<&Value>) -> Result<f64, Value> {
    value
        .map_or(Some(0.0), Value::as_f64)
        .ok_or_else(|| bad(Provider::OpenAi, "returned invalid cache counters"))
}

fn copy(target: &mut Map<String, Value>, field: &str, value: Option<&Value>) {
    if let Some(value) = value {
        target.insert(field.into(), value.clone());
    }
}

pub(in crate::decision) fn decode(
    provider: Provider,
    raw: &Value,
    questions: &Value,
    (request_id, text): (Option<&Value>, TextMode),
) -> Outcome {
    object(provider, raw)?;
    let questions_map = object(provider, questions)?;
    let answers = if provider == Provider::Typesafe {
        typesafe_answers(questions_map, get(raw, "answers"))?
    } else {
        openai_answers(questions_map, get(raw, "answers"))?
    };
    let mut value = json!({ "model": get(raw, "model"), "answers": answers });
    let usage = usage(provider, raw)?;
    if !usage.is_null() {
        put(&mut value, "usage", usage);
    }
    let rounded = provider == Provider::Typesafe;
    result::validate(&value, questions, rounded, text)?;
    if let Some(id) = request_id {
        put(&mut value, "providerRequestId", id.clone());
        result::validate(&value, questions, rounded, text)
    } else {
        Ok(value)
    }
}

fn typesafe_answers(questions: &Map<String, Value>, answers: &Value) -> Result<Map<String, Value>, Value> {
    let provider = Provider::Typesafe;
    let map = object(provider, answers)?;
    if map.len() != questions.len() {
        return Err(malformed("Unexpected TypeSafe answer ids"));
    }
    fields(questions)
        .into_iter()
        .map(|(id, question)| {
            let answer = map.get(id).ok_or_else(|| malformed("Missing TypeSafe answer"))?;
            object(provider, answer)?;
            let kind = string(get(question, "type"));
            if kind == "boolean" {
                if get(answer, "type") != "noul" {
                    return Err(malformed("Invalid TypeSafe boolean answer"));
                }
                return Ok((id.clone(), boolean(get(answer, "noul"))));
            }
            if get(answer, "type") != kind
                || answer.get("probabilities").is_none()
                || answer.get("confidence").is_none()
            {
                return Err(malformed(format!("Invalid TypeSafe {kind} answer")));
            }
            if kind == "score" {
                let legend = object(provider, get(answer, "legend"))?;
                let levels = get(question, "levels").as_array().map_or(&[][..], Vec::as_slice);
                if legend.len() != levels.len()
                    || levels
                        .iter()
                        .enumerate()
                        .any(|(i, level)| legend.get(&i.to_string()).is_none_or(|v| !same_description(level, v)))
                {
                    return Err(malformed("Invalid TypeSafe score legend"));
                }
            }
            Ok((id.clone(), evidence(kind, answer, get(answer, "probabilities").clone())))
        })
        .collect()
}

fn same_description(expected: &Value, actual: &Value) -> bool {
    match (expected, actual) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same_description(x, y))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(k, v)| b.get(k).is_some_and(|other| same_description(v, other)))
        }
        _ => expected == actual,
    }
}

fn openai_answers(questions: &Map<String, Value>, answers: &Value) -> Result<Map<String, Value>, Value> {
    let provider = Provider::OpenAi;
    let answers = answers
        .as_array()
        .filter(|list| list.len() == questions.len())
        .ok_or_else(|| bad(provider, "returned an invalid answer count"))?;
    fields(questions)
        .into_iter()
        .zip(answers)
        .map(|((name, q), answer)| {
            object(provider, answer)?;
            if get(answer, "name").as_str() != Some(name) {
                return Err(bad(provider, "returned mismatched answer names or order"));
            }
            if get(answer, "type") == "refusal" {
                return Err(fault(
                    crate::provider_openai::constants::OPENAI_DECISION_REFUSED,
                    "OpenAI Decisions refused a question",
                ));
            }
            let kind = string(get(q, "type"));
            if kind == "boolean" {
                if get(answer, "type") != "predicate" || !get(answer, "probability").is_number() {
                    return Err(bad(provider, "returned an invalid predicate"));
                }
                return Ok((name.clone(), boolean(get(answer, "probability"))));
            }
            if get(answer, "type") != kind || answer.get("confidence").is_none() {
                return Err(bad(provider, "returned an invalid answer type"));
            }
            let distribution = openai_probabilities(get(answer, "probabilities"), q)?;
            Ok((name.clone(), evidence(kind, answer, distribution)))
        })
        .collect()
}

fn boolean(probability: &Value) -> Value {
    json!({ "type": "boolean", "value": probability.as_f64().is_some_and(|p| p >= 0.5),
        "probabilityTrue": probability, "probabilitySource": "provider" })
}

fn evidence(kind: &str, answer: &Value, probabilities: Value) -> Value {
    let mut value = json!({ "type": kind });
    put(&mut value, kind, get(answer, kind).clone());
    put(&mut value, "probabilities", probabilities);
    put(&mut value, "confidence", get(answer, "confidence").clone());
    put(&mut value, "probabilitySource", json!("provider"));
    value
}

fn openai_probabilities(raw: &Value, question: &Value) -> Outcome {
    let provider = Provider::OpenAi;
    let expected = result::keys(question);
    let entries = raw
        .as_array()
        .ok_or_else(|| bad(provider, "returned invalid probabilities"))?;
    if entries.len() != expected.len() {
        return Err(bad(provider, "returned an invalid probability count"));
    }
    let mut map = Map::new();
    for raw in entries {
        object(provider, raw)?;
        let key = if get(question, "type") == "choice" {
            get(raw, "value")
                .as_str()
                .ok_or_else(|| bad(provider, "returned a non-string choice value"))?
                .to_owned()
        } else {
            let value = get(raw, "value");
            if !super::bounded(
                value,
                -crate::accounting::MAX_SAFE_INTEGER,
                crate::accounting::MAX_SAFE_INTEGER,
            ) {
                return Err(bad(provider, "returned an invalid score level"));
            }
            let key = TextMode::Unicode.stringify(value);
            if get(raw, "label").as_str() != Some(&key) {
                return Err(bad(provider, "returned an invalid score level"));
            }
            key
        };
        if !expected.contains(&key) || map.contains_key(&key) {
            return Err(bad(provider, "returned unknown or duplicate probability values"));
        }
        map.insert(key, get(raw, "probability").clone());
    }
    Ok(Value::Object(map))
}
