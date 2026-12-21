use ai_agent_sdk::core::{io::bridge::policy_fault, skill, skill_activation::skill_locator_revisions_equal};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashMap, error::Error};

#[derive(Deserialize)]
struct Recording {
    left: Value,
    right: Value,
    captured: bool,
    equal: bool,
}

#[test]
fn replays_typescript_locator_comparisons() -> Result<(), Box<dyn Error>> {
    let rows: Vec<Recording> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/parity/skill/catalog-equality-glue.json"
    ))?;
    for row in rows {
        let mut keys = HashMap::new();
        let mut words = Vec::new();
        encode(&row.left, &mut words, &mut keys);
        let split = words.len();
        encode(&row.right, &mut words, &mut keys);
        assert_eq!(skill_locator_revisions_equal(&words, split), row.captured);
        assert_eq!(revision(&row.left, &row.right)?, row.equal);
    }
    Ok(())
}

fn encode<'a>(value: &'a Value, words: &mut Vec<f64>, keys: &mut HashMap<&'a str, f64>) {
    match value {
        Value::Null => words.extend([0.0, 0.0]),
        Value::Bool(flag) => words.extend([1.0, f64::from(*flag)]),
        Value::Number(value) => words.extend([2.0, value.as_f64().unwrap_or_default()]),
        Value::String(value) => words.extend([3.0, token(keys, value)]),
        Value::Array(values) => {
            words.extend([4.0, values.len() as f64]);
            for child in values {
                encode(child, words, keys);
            }
        }
        Value::Object(values) => {
            words.extend([5.0, values.len() as f64]);
            let mut entries: Vec<_> = values.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            for (key, child) in entries {
                words.extend([6.0, token(keys, key)]);
                encode(child, words, keys);
            }
        }
    }
}

fn token<'a>(keys: &mut HashMap<&'a str, f64>, value: &'a str) -> f64 {
    let next = keys.len() as f64;
    *keys.entry(value).or_insert(next)
}

fn revision(left: &Value, right: &Value) -> Result<bool, Box<dyn Error>> {
    let mut pairs = vec![(left, right)];
    let result = skill::dispatch("revisionEqual", &Value::Null, &mut |effect, value| {
        let index = value.as_u64().and_then(|index| usize::try_from(index).ok());
        let Some((l, r)) = index.and_then(|index| pairs.get(index)).copied() else {
            return Err(policy_fault("Error", "missing revision pair"));
        };
        if effect == "compare" {
            return Ok(json!(if l == r {
                "equal"
            } else if both_collections(l, r) {
                "object"
            } else {
                "different"
            }));
        }
        let start = pairs.len();
        match (l, r) {
            (Value::Array(l), Value::Array(r)) if l.len() == r.len() => pairs.extend(l.iter().zip(r)),
            (Value::Object(l), Value::Object(r)) if l.len() == r.len() && l.keys().all(|key| r.contains_key(key)) => {
                pairs.extend(l.iter().filter_map(|(key, left)| r.get(key).map(|right| (left, right))));
            }
            _ => return Ok(Value::Null),
        }
        Ok(json!((start..pairs.len()).collect::<Vec<_>>()))
    })
    .map_err(|fault| fault.to_string())?;
    Ok(result == true)
}

fn both_collections(left: &Value, right: &Value) -> bool {
    (left.is_array() || left.is_object()) && (right.is_array() || right.is_object())
}
