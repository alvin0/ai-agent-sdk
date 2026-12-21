mod estimate;

use super::{Js, JsResult, Type, composition::to_host, ledger_support::policy, session::freeze};
use crate::accounting::{terminal::COUNTERS, usage::TOTAL_FIELDS};
use serde_json::{Map, Value, json};

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let op = js.get_static(args, "0")?;
    let hooks = js.get_static(args, "1")?;
    let input = js.get_static(args, "2")?;
    let other = || js.get_static(args, "3");
    match js.text(&op).as_deref() {
        Some("apply") => estimate::apply(js, input, hooks),
        Some("totals") => totals(js, &input),
        Some("aggregate") => aggregate(js, &input, &other()?, &hooks),
        Some("authoritative") => {
            let result = policy(js, "usageAuthoritative", json_value(js, input)?, |_| Ok(Value::Null))?;
            if result.is_null() {
                Ok(js.undefined())
            } else {
                freeze(js, to_host(js, &result)?)
            }
        }
        Some("budget") => {
            let result = policy(js, "usageBudgetTotal", Value::Object(budget(js, &input)?), |_| {
                Ok(Value::Null)
            })?;
            if result.is_null() {
                Ok(js.undefined())
            } else {
                to_host(js, &result)
            }
        }
        Some("counterSets") => counter_sets(js, input, &other()?, &hooks),
        _ => Err(js.error("TypeError", "Unknown ledger usage operation")),
    }
}

pub(super) fn totals<J: Js>(js: J, report: &J::Value) -> JsResult<J> {
    let result = js.object()?;
    for (target, source) in TOTAL_FIELDS {
        let reported = js.get_static(report, "reported")?;
        js.set(&result, target, &js.get_static(&reported, source)?)?;
    }
    freeze(js, result)
}

fn aggregate<J: Js>(js: J, reports: &J::Value, errors: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let mut invalid = false;
    for error in array_items(js, errors)? {
        let error = error?;
        let code = js.get_static(&error, "code")?;
        if js.equal(&code, &js.string("USAGE_COUNTER_OVERFLOW"))
            || js.equal(&js.get_static(&error, "code")?, &js.string("USAGE_INVALID"))
        {
            invalid = true;
            break;
        }
    }
    let result = policy(js, "usageAggregate", json!({"invalidEvidence": invalid}), |effect| {
        usage_fact(js, reports, effect)
    })?;
    if let Some(diagnostics) = result.get("diagnostics").and_then(Value::as_array) {
        for diagnostic in diagnostics {
            js.call_static(errors, "push", &[freeze(js, to_host(js, diagnostic)?)?])?;
        }
    }
    let usage = to_host(js, result.get("usage").unwrap_or(&Value::Null))?;
    hook(js, hooks, "deepFreeze", &[usage])
}

fn usage_fact<J: Js>(js: J, reports: &J::Value, effect: &str) -> JsResult<J, Value> {
    let mut values = Vec::new();
    for row in array_items(js, reports)? {
        let row = row?;
        match effect {
            "coverage" => values.extend(coverage(js, &row)?),
            "reported" => values.push(counters(js, &js.get_static(&row, "reported")?, false)?),
            "estimated" => {
                if !js.is_undefined(&js.get_static(&row, "estimated")?) {
                    values.push(counters(js, &js.get_static(&row, "estimated")?, false)?);
                }
            }
            "budget" => values.push(budget_row(js, &row)?),
            "authoritative" => {
                if !js.truthy(&js.get_static(&row, "authoritative")?) {
                    return Ok(Value::Bool(false));
                }
            }
            _ => return Err(js.error("Error", &format!("Unknown usage aggregation effect '{effect}'"))),
        }
    }
    if effect == "authoritative" {
        Ok(Value::Bool(true))
    } else {
        Ok(Value::Array(values))
    }
}

fn array_items<J: Js>(js: J, source: &J::Value) -> JsResult<J, impl Iterator<Item = JsResult<J>> + use<J>> {
    let length = js.numeric(&js.get_static(source, "length")?).unwrap_or_default();
    let source = source.clone();
    Ok((0..u32::MAX)
        .take_while(move |&index| f64::from(index) < length)
        .filter_map(move |index| js.indexed(&source, index).transpose()))
}

fn coverage<J: Js>(js: J, row: &J::Value) -> JsResult<J, [Value; 3]> {
    let count = js.get_static(&js.get_static(row, "attempts")?, "length")?;
    let coverage = js.get_static(row, "coverage")?;
    let code = match js.text(&coverage).as_deref() {
        Some("complete") => 2,
        Some("partial") => 1,
        Some("estimated") => 4,
        Some("missing") => 0,
        Some("not-applicable") => 3,
        _ => -1,
    };
    let billed = js.get_static(row, "possiblyBilledAttemptsWithoutUsage")?;
    Ok([json_value(js, count)?, json!(code), json_value(js, billed)?])
}

fn budget_row<J: Js>(js: J, report: &J::Value) -> JsResult<J, Value> {
    let mut row = budget(js, report)?;
    let mut attempts = Vec::new();
    for attempt in array_items(js, &js.get_static(report, "attempts")?)? {
        let attempt = attempt?;
        let mut next = budget(js, &attempt)?;
        capture(js, &attempt, &mut next, "dispatchState")?;
        capture(js, &attempt, &mut next, "coverage")?;
        attempts.push(Value::Object(next));
    }
    row.insert("attempts".into(), Value::Array(attempts));
    Ok(Value::Object(row))
}

fn budget<J: Js>(js: J, report: &J::Value) -> JsResult<J, Map<String, Value>> {
    let mut row = Map::new();
    row.insert(
        "reported".into(),
        counters(js, &js.get_static(report, "reported")?, false)?,
    );
    if !js.is_undefined(&js.get_static(report, "estimated")?) {
        row.insert(
            "estimated".into(),
            counters(js, &js.get_static(report, "estimated")?, false)?,
        );
    }
    capture(js, report, &mut row, "authoritative")?;
    capture(js, report, &mut row, "budgetTokens")?;
    Ok(row)
}

fn capture<J: Js>(js: J, source: &J::Value, target: &mut Map<String, Value>, key: &'static str) -> JsResult<J, ()> {
    let value = js.get_static(source, key)?;
    if !js.is_undefined(&value) {
        target.insert(key.into(), json_value(js, value)?);
    }
    Ok(())
}

pub(super) fn counters<J: Js>(js: J, source: &J::Value, tolerant: bool) -> JsResult<J, Value> {
    let mut fields = Map::new();
    if tolerant && js.type_of(source) != Type::Object {
        return Ok(Value::Object(fields));
    }
    for &key in COUNTERS {
        let value = match js.get_static(source, key) {
            Ok(value) => value,
            Err(error) if tolerant => {
                js.caught(error)?;
                fields.insert(key.into(), Value::Bool(false));
                continue;
            }
            Err(error) => return Err(error),
        };
        if !js.is_undefined(&value) {
            let number = js.numeric(&value).filter(|value| value.is_finite());
            fields.insert(key.into(), number.map_or(Value::Bool(false), |n| json!(n)));
        }
    }
    Ok(Value::Object(fields))
}

fn json_value<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    match js.type_of(&value) {
        Type::Number => Ok(json!(js.numeric(&value))),
        Type::Boolean => Ok(json!(js.truthy(&value))),
        Type::String => Ok(json!(js.text(&value))),
        Type::Null | Type::Undefined | Type::Function => Ok(Value::Null),
        _ => super::composition::from_host(js, value),
    }
}

fn counter_sets<J: Js>(js: J, input: J::Value, errors: &J::Value, hooks: &J::Value) -> JsResult<J> {
    let result = hook(js, hooks, "addUsageCounters", &[input])?;
    if js.truthy(&js.get_static(&result, "overflow")?) {
        let error = hook(
            js,
            hooks,
            "accountingError",
            &[
                js.string("usage aggregation saturated at Number.MAX_SAFE_INTEGER"),
                js.string("USAGE_COUNTER_OVERFLOW"),
            ],
        )?;
        js.call_static(errors, "push", &[error])?;
    }
    js.get_static(&result, "counters")
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &'static str, args: &[J::Value]) -> JsResult<J> {
    js.invoke(&js.get_static(hooks, name)?, &js.undefined(), args)
}
