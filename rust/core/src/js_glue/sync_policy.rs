use super::{Js, JsResult, Type};
use crate::io::bridge::policy::{Effect, Fault};
use serde_json::Value;

pub(super) type Policy = fn(&str, &Value, &mut Effect<'_>) -> Result<Value, Fault>;

pub(super) fn run<J: Js>(
    js: J,
    (policy, operation, input): (Policy, &str, &Value),
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run_effects(js, |host| policy(operation, input, host), effect)
}

pub(super) fn run_with<J: Js>(
    request: (Policy, &str, &Value),
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    rehydrate: impl FnOnce(Fault) -> J::Error,
) -> JsResult<J, Value> {
    let (policy, operation, input) = request;
    run_effects_with::<J>(|host| policy(operation, input, host), effect, rehydrate)
}

pub(super) fn run_effects<J: Js>(
    js: J,
    policy: impl FnOnce(&mut Effect<'_>) -> Result<Value, Fault>,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run_effects_with::<J>(policy, effect, |fault| default_fault(js, fault))
}

fn run_effects_with<J: Js>(
    policy: impl FnOnce(&mut Effect<'_>) -> Result<Value, Fault>,
    mut effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
    rehydrate: impl FnOnce(Fault) -> J::Error,
) -> JsResult<J, Value> {
    let mut errors = Vec::new();
    let result = policy(&mut |kind, payload| {
        effect(kind, payload).map_err(|error| {
            let handle = u32::try_from(errors.len()).ok();
            errors.push(Some(error));
            Fault {
                handle,
                ..Fault::new("Error", "Host effect failed")
            }
        })
    });
    result.map_err(|fault| {
        if let Some(error) = fault
            .handle
            .and_then(|id| usize::try_from(id).ok())
            .and_then(|id| errors.get_mut(id))
            .and_then(Option::take)
        {
            return error;
        }
        rehydrate(fault)
    })
}

pub(super) fn default_fault<J: Js>(js: J, fault: Fault) -> J::Error {
    let class = match fault.name {
        "TypeError" => "TypeError",
        "RangeError" => "RangeError",
        _ => "Error",
    };
    match decode(js, Value::String(fault.message)).and_then(|message| js.new_instance(class, &[message])) {
        Ok(error) => js.throw(error),
        Err(error) => error,
    }
}

pub(super) fn encode<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    super::leaf_effect::encode(js, value)
}

pub(super) fn decode<J: Js>(js: J, value: Value) -> JsResult<J> {
    super::leaf_effect::decode(js, &value)
}

pub(super) fn text<J: Js>(js: J, value: J::Value) -> JsResult<J, Value> {
    if js.type_of(&value) == Type::String {
        encode(js, value)
    } else {
        Ok(Value::Null)
    }
}

pub(super) fn at<J: Js>(js: J, value: &J::Value, key: Value) -> JsResult<J> {
    let key = decode(js, key)?;
    js.call(&js.global_value("Reflect")?, "get", &[value.clone(), key])
}

pub(super) fn clone_iterable<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let mut items = Vec::new();
    super::iterable::for_each(js, value, |item| {
        items.push(item);
        Ok(())
    })?;
    js.array(&items)
}

pub(super) fn overlay<J: Js>(js: J, input: J::Value) -> JsResult<J> {
    let result = js.object()?;
    js.spread(&result, input)?;
    Ok(result)
}

pub(super) fn fields<J: Js>(js: J, rows: Value, lookup: impl Fn(&Value) -> J::Value) -> JsResult<J> {
    let mut entries = Vec::new();
    for row in rows.as_array().into_iter().flatten() {
        entries.push(js.array(&[decode(js, slot(row, 0).clone())?, lookup(slot(row, 1))])?);
    }
    js.call(&js.global_value("Object")?, "fromEntries", &[js.array(&entries)?])
}

pub(super) fn slot(row: &Value, index: usize) -> &Value {
    row.get(index).unwrap_or(&Value::Null)
}

pub(super) fn agent<J: Js>(
    js: J,
    operation: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    run(js, (crate::agent_policy::dispatch, operation, input), effect)
}
