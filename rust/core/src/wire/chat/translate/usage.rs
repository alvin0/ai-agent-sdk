use super::super::put;
use serde_json::{Map, Value, json};

pub(super) struct Usage {
    pub counters: Value,
    pub nan_input_tokens: bool,
}

pub(super) fn map_usage(usage: &Value) -> Option<Usage> {
    let prompt = usage.get("prompt_tokens");
    let cache = usage
        .get("prompt_tokens_details")
        .and_then(|details| details.get("cached_tokens"));
    let reasoning = usage
        .get("completion_tokens_details")
        .and_then(|details| details.get("reasoning_tokens"));
    let output = usage.get("completion_tokens");
    let total = usage.get("total_tokens");
    if [output, total, cache, reasoning, prompt]
        .iter()
        .all(|value| value.is_none())
    {
        return None;
    }
    let mut counters = Map::new();
    put(&mut counters, "outputTokens", output);
    put(&mut counters, "totalTokens", total);
    let nonzero = |value: &&Value| value.as_f64() != Some(0.0);
    put(&mut counters, "cacheReadTokens", cache.filter(nonzero));
    put(&mut counters, "reasoningTokens", reasoning.filter(nonzero));
    let mut nan_input_tokens = false;
    if let Some(prompt) = prompt {
        let input = match (prompt.as_number(), cache) {
            (Some(prompt), None) => input_counter(super::super::number_value(prompt), 0.0, &mut nan_input_tokens),
            (Some(prompt), Some(Value::Number(cache))) => input_counter(
                super::super::number_value(prompt),
                super::super::number_value(cache),
                &mut nan_input_tokens,
            ),
            _ => prompt.clone(),
        };
        counters.insert("inputTokens".into(), input);
    }
    Some(Usage {
        counters: Value::Object(counters),
        nan_input_tokens,
    })
}

fn input_counter(prompt: f64, cache: f64, nan: &mut bool) -> Value {
    let input = prompt - cache;
    *nan = input.is_nan();
    match input {
        f64::INFINITY => serde_json::from_str("1e400").unwrap_or(Value::Null),
        f64::NEG_INFINITY => serde_json::from_str("-1e400").unwrap_or(Value::Null),
        _ => json!(input),
    }
}
