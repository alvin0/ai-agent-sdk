use super::{Js, JsResult, Type, leaf_effect as effect};
use crate::accounting::{add_usage_counter_sets, validate_usage_counters};
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::observation::constants::COUNTER_KEYS as KEYS;

pub(super) const MISSING: f64 = f64::NEG_INFINITY;

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let action = js.text(&js.get(args, "0")?).unwrap_or_default();
    let value = js.get(args, "1")?;
    execute(js, &action, value, || js.get_static(args, "2"))
}

pub(super) fn execute<J: Js>(
    js: J,
    action: &str,
    value: J::Value,
    second: impl FnOnce() -> JsResult<J>,
) -> JsResult<J> {
    match action {
        "validate" => {
            let normalize = js.truthy(&second()?);
            validation(js, &validate_usage_counters(&row(js, &value)?, normalize))
        }
        "add" => {
            let mut rows = Vec::new();
            super::iterable::for_each(js, &value, |value| {
                let row = row(js, &value)?;
                let [_, _, _, _, _, _, invalid, relationships, _] = validate_usage_counters(&row, false);
                if invalid != 0.0 || relationships != 0.0 {
                    return Err(js.error("TypeError", "usage counters must be validated before aggregation"));
                }
                rows.extend(row);
                Ok(())
            })?;
            let totals = add_usage_counter_sets(&rows);
            let total = js.record(&[
                ("counters", counters(js, &totals, false)?),
                ("overflow", js.boolean(totals.last() == Some(&1.0))),
            ])?;
            effect::freeze(js, total)
        }
        "decode" => {
            let mut row = [MISSING; 9];
            for (index, slot) in row.iter_mut().enumerate() {
                *slot = js.numeric(&js.get(&value, &index.to_string())?).unwrap_or(MISSING);
            }
            validation(js, &row)
        }
        "has" => Ok(js.boolean(has(js, &value)?)),
        "usageCoverage" | "billedWithoutUsage" => coverage(js, action, &value, &second()?),
        _ => Err(js.error("TypeError", "Unknown usage operation")),
    }
}

pub(super) fn row<J: Js>(js: J, value: &J::Value) -> JsResult<J, [f64; 6]> {
    let source = if js.type_of(value) == Type::Object {
        value.clone()
    } else {
        js.object()?
    };
    let mut row = [MISSING; 6];
    for (key, slot) in KEYS.into_iter().zip(&mut row) {
        *slot = match js.get_static(&source, key) {
            Ok(value) if js.is_undefined(&value) => MISSING,
            Ok(value) => js
                .numeric(&value)
                .filter(|number| *number != MISSING)
                .unwrap_or(f64::NAN),
            Err(error) => {
                let _ = js.caught(error);
                f64::NAN
            }
        };
    }
    Ok(row)
}

pub(super) fn counters<J: Js>(js: J, values: &[f64], derived: bool) -> JsResult<J> {
    let counters = js.object()?;
    for (key, &value) in KEYS.into_iter().zip(values) {
        if value != MISSING && !(derived && key == "totalTokens") {
            js.set(&counters, key, &js.number(value))?;
        }
    }
    if derived && let Some(&value) = values.get(2) {
        js.set(&counters, "totalTokens", &js.number(value))?;
    }
    effect::freeze(js, counters)
}

pub(super) fn validation<J: Js>(js: J, values: &[f64; 9]) -> JsResult<J> {
    let [_, _, _, _, _, _, invalid, relationships, flags] = *values;
    let invalid_fields: Vec<_> = [invalid, relationships]
        .into_iter()
        .flat_map(mask_keys)
        .map(|key| js.string(key))
        .collect();
    let result = js.record(&[
        ("reported", counters(js, values, has_flag(flags, 4.0))?),
        ("invalidFields", effect::freeze(js, js.array(&invalid_fields)?)?),
        ("complete", js.boolean(has_flag(flags, 1.0))),
        ("overflow", js.boolean(has_flag(flags, 2.0))),
    ])?;
    effect::freeze(js, result)
}

pub(super) fn has_flag(mask: f64, bit: f64) -> bool {
    (mask / bit).floor() % 2.0 == 1.0
}

fn mask_keys(mask: f64) -> impl Iterator<Item = &'static str> {
    KEYS.into_iter()
        .zip([1.0, 2.0, 4.0, 8.0, 16.0, 32.0])
        .filter_map(move |(key, bit)| has_flag(mask, bit).then_some(key))
}

fn has<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if !js.is_undefined(value) {
        for key in KEYS {
            if !js.is_undefined(&js.get_static(value, key)?) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn coverage<J: Js>(js: J, operation: &str, attempts: &J::Value, estimate: &J::Value) -> JsResult<J> {
    let count = effect::encode(js, js.get_static(attempts, "length")?)?;
    let mut snapshot = HashMap::new();
    let mut current = js.undefined();
    let result = effect::observation(js, operation, &count, |kind, index| {
        let key = index.as_u64().unwrap_or_default();
        match kind {
            "estimate" => Ok(json!(has(js, estimate)?)),
            "usage" => {
                let attempt = snapshot.get(&key).unwrap_or(&current);
                Ok(json!(has(js, &js.get_static(attempt, "reported")?)?))
            }
            "coverage" => {
                let attempt = snapshot.get(&key).unwrap_or(&current);
                Ok(json!(js.text(&js.get_static(attempt, "coverage")?)))
            }
            _ => {
                let index = key.to_string();
                if !js.has(attempts, &index)? {
                    return Ok(Value::Null);
                }
                current = js.get(attempts, &index)?;
                if operation == "usageCoverage" {
                    snapshot.insert(key, current.clone());
                }
                let dispatch = js.get_static(&current, "dispatchState")?;
                Ok(if js.text(&dispatch).as_deref() == Some("not-sent") {
                    json!("not-sent")
                } else {
                    json!(true)
                })
            }
        }
    })?;
    effect::decode(js, &result)
}
