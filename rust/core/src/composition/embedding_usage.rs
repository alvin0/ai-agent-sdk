use super::embedding_observation::warning;
use crate::embedding::usage::{EmbeddingUsageRollup, report};
use crate::io::bridge::{PolicyEffect, PolicyResult};
use serde_json::{Value, json};

pub(super) fn aggregate(host: &mut PolicyEffect<'_>) -> PolicyResult {
    let input_count = host("inputCount", Value::Null)?.as_f64().unwrap_or_default();
    let mut rollup = EmbeddingUsageRollup::new(input_count);
    let batches = host("batches", Value::Null)?
        .as_u64()
        .and_then(|length| u32::try_from(length).ok())
        .unwrap_or_default();
    let count = f64::from(batches);
    for index in 0..batches {
        let slot = json!(index);
        let evidence = host("evidence", slot.clone())?;
        let usage = evidence.get("usage").filter(|usage| !usage.is_null());
        let row = [
            evidence.get("attempts").and_then(Value::as_f64).unwrap_or_default(),
            counter(usage.and_then(|usage| usage.get("input"))),
            counter(usage.and_then(|usage| usage.get("total"))),
            f64::from(u8::from(usage.is_some())),
        ];
        let decision = rollup.offer_row(row);
        let kind = if host("missing", slot)? == true {
            "unreported"
        } else if decision == 2 {
            "malformed"
        } else {
            continue;
        };
        host("warning", json!([index, warning(&json!({"kind": kind}))]))?;
    }
    for slot in 0..batches {
        let indexes = host("indexes", json!(slot))?;
        let indexes = indexes.as_array().into_iter().flatten().map(number).collect::<Vec<_>>();
        rollup.add_indexes(&indexes);
    }
    Ok(report(&rollup, count, input_count))
}

fn counter(value: Option<&Value>) -> f64 {
    match value {
        Some(value) if !value.is_null() => number(value),
        _ => f64::NEG_INFINITY,
    }
}

fn number(value: &Value) -> f64 {
    match value.as_str() {
        Some("Infinity") => f64::INFINITY,
        _ => value.as_f64().unwrap_or(f64::NAN),
    }
}
