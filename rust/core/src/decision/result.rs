use super::{
    Outcome, TextMode,
    input::{bounded, fields, identifier, object, validate_json},
    malformed, string,
};
use crate::accounting::{MAX_SAFE_INTEGER, UsageCounters};
use crate::decision::get;
use serde_json::{Map, Value};

pub(super) fn probability(value: &Value) -> Option<f64> {
    value.as_f64().filter(|value| (0.0..=1.0).contains(value))
}

fn check_probability(value: &Value) -> Result<f64, Value> {
    probability(value).ok_or_else(|| malformed("Invalid decision probability"))
}

pub(super) fn source(value: &Value) -> bool {
    matches!(string(value), "provider" | "token-logprobs" | "model-generated")
}

pub(super) fn keys(question: &Value) -> Vec<String> {
    if string(get(question, "type")) == "choice" {
        get(question, "options").as_object().map_or_else(Vec::new, |options| {
            fields(options).into_iter().map(|(key, _)| key.clone()).collect()
        })
    } else {
        (0..question["levels"].as_array().map_or(0, Vec::len))
            .map(|i| i.to_string())
            .collect()
    }
}

fn distribution(value: &Value, keys: &[String], rounded: bool) -> Result<Vec<f64>, Value> {
    let raw = object(value, "probabilities", true)?;
    if raw.len() != keys.len() || !keys.iter().all(|key| raw.contains_key(key)) {
        return Err(malformed("Probability options do not match question"));
    }
    let values: Vec<_> = keys
        .iter()
        .filter_map(|key| raw.get(key))
        .map(check_probability)
        .collect::<Result<_, _>>()?;
    if (values.iter().sum::<f64>() - 1.0).abs() > 0.001 && !(rounded && bounds(&values).is_some()) {
        return Err(malformed("Probabilities must sum to one"));
    }
    Ok(values)
}

pub(super) fn validate(value: &Value, questions: &Value, rounded: bool, text: TextMode) -> Outcome {
    let raw = object(value, "Decision result", true)?;
    identifier(get(value, "model"), "Response model", true, text)?;
    let answers = object(get(value, "answers"), "answers", true)?;
    let questions = object(questions, "questions", true)?;
    if answers.len() != questions.len() || !questions.keys().all(|key| answers.contains_key(key)) {
        return Err(malformed("Answer ids do not match question ids"));
    }
    for (id, question) in fields(questions) {
        validate_answer(question, get(get(value, "answers"), id), rounded)?;
    }
    if let Some(id) = raw.get("providerRequestId") {
        identifier(id, "Request id", true, text)?;
    }
    if let Some(usage) = raw.get("usage") {
        let counters = object(usage, "usage", true)?;
        if counters.values().any(|value| !bounded(value, 0.0, MAX_SAFE_INTEGER)) {
            return Err(malformed("Invalid decision usage counter"));
        }
        if !usage_valid(counters) {
            return Err(malformed("Inconsistent decision usage counters"));
        }
    }
    validate_json(value, 2_097_152, text).map_err(|_| malformed("Decision response is not bounded JSON"))?;
    Ok(value.clone())
}

pub(super) fn usage_valid(map: &Map<String, Value>) -> bool {
    let number = |key| map.get(key).map(|v| v.as_f64().unwrap_or(f64::NAN));
    let usage = UsageCounters {
        input_tokens: number("inputTokens"),
        output_tokens: number("outputTokens"),
        total_tokens: number("totalTokens"),
        cache_read_tokens: number("cacheReadTokens"),
        cache_write_tokens: number("cacheWriteTokens"),
        reasoning_tokens: number("reasoningTokens"),
    }
    .validate(false);
    usage.invalid_fields == 0 && usage.invalid_relationships == 0 && !usage.overflow
}

fn validate_answer(question: &Value, answer: &Value, rounded: bool) -> Result<(), Value> {
    let raw = object(answer, "answer", true)?;
    let kind = get(question, "type");
    if get(answer, "type") != kind {
        return Err(malformed("Answer type does not match question"));
    }
    if let Some(confidence) = raw.get("confidence") {
        check_probability(confidence)?;
    }
    if raw.get("probabilitySource").is_some_and(|v| !source(v)) {
        return Err(malformed("Unknown probability provenance"));
    }
    match string(kind) {
        "choice" => choice(question, answer, rounded)?,
        "score" => score(question, answer, rounded)?,
        "boolean" => {
            if !get(answer, "value").is_boolean() {
                return Err(malformed("Boolean answer must contain a boolean value"));
            }
            if let Some(value) = raw.get("probabilityTrue") {
                check_probability(value)?;
            }
        }
        _ => {}
    }
    if !raw.contains_key("probabilitySource")
        && ["probabilities", "probabilityTrue", "confidence"]
            .iter()
            .any(|key| raw.contains_key(*key))
    {
        return Err(malformed("Decision evidence requires provenance"));
    }
    Ok(())
}

fn choice(question: &Value, answer: &Value, rounded: bool) -> Result<(), Value> {
    let keys = keys(question);
    let selected = get(answer, "choice")
        .as_str()
        .and_then(|name| keys.iter().position(|key| key == name))
        .ok_or_else(|| malformed("Answer selected an unknown option"))?;
    if let Some(raw) = answer.get("probabilities") {
        let probabilities = distribution(raw, &keys, rounded)?;
        if let Some(chosen) = probabilities.get(selected)
            && probabilities.iter().any(|value| chosen + 0.001 < *value)
        {
            return Err(malformed("Choice is not a maximum-probability option"));
        }
    }
    Ok(())
}

fn score(question: &Value, answer: &Value, rounded: bool) -> Result<(), Value> {
    let keys = keys(question);
    let count = keys.len();
    let score = get(answer, "score")
        .as_f64()
        .filter(|score| (0.0..=count as f64 - 1.0).contains(score))
        .ok_or_else(|| malformed("Score is outside its rubric"))?;
    if let Some(raw) = answer.get("probabilities") {
        let probabilities = distribution(raw, &keys, rounded)?;
        let normalized = (probabilities.iter().sum::<f64>() - 1.0).abs() <= 0.001;
        let expected = probabilities.iter().enumerate().map(|(i, p)| i as f64 * p).sum::<f64>();
        if !(normalized && (expected - score).abs() <= 0.001 * count as f64
            || rounded && rounded_score(score, &probabilities))
        {
            return Err(malformed("Score does not match its probability distribution"));
        }
    }
    Ok(())
}

const EPSILON: f64 = 1e-9;

fn hundredths(value: f64) -> bool {
    (value * 100.0 - (value * 100.0).round()).abs() <= EPSILON
}

fn bounds(probabilities: &[f64]) -> Option<Vec<(f64, f64)>> {
    if !probabilities.iter().copied().all(hundredths) {
        return None;
    }
    let bounds: Vec<_> = probabilities
        .iter()
        .map(|p| ((p - 0.005).max(0.0), (p + 0.005).min(1.0)))
        .collect();
    let minimum = bounds.iter().map(|(min, _)| min).sum::<f64>();
    let maximum = bounds.iter().map(|(_, max)| max).sum::<f64>();
    (minimum <= 1.0 + EPSILON && maximum >= 1.0 - EPSILON).then_some(bounds)
}

fn rounded_score(score: f64, probabilities: &[f64]) -> bool {
    if !hundredths(score) {
        return false;
    }
    let Some(bounds) = bounds(probabilities) else {
        return false;
    };
    // Allocate residual probability to low and high levels to find the feasible expected-score interval.
    let base = bounds
        .iter()
        .enumerate()
        .map(|(i, (min, _))| i as f64 * min)
        .sum::<f64>();
    let residual = 1.0 - bounds.iter().map(|(min, _)| min).sum::<f64>();
    let extremum = |descending: bool| {
        let mut remaining = residual;
        let mut score = base;
        let indices = 0..bounds.len();
        for index in indices
            .clone()
            .map(|i| if descending { indices.len() - 1 - i } else { i })
        {
            if let Some((min, max)) = bounds.get(index) {
                let added = remaining.min(max - min).max(0.0);
                score += index as f64 * added;
                remaining -= added;
            }
        }
        score
    };
    score + 0.005 >= extremum(false) - EPSILON && score - 0.005 <= extremum(true) + EPSILON
}
