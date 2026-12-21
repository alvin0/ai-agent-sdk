//! Agent helper policies: the combined tool catalog and mode controls, turn setup and user-input
//! parsing, mode facts, skill diagnostics, compaction and token budgets, and the completed
//! history prefix. Host values and effects arrive through `hooks`.

mod budget;
mod catalog;
mod loop_host;
mod optimizer;
mod retry;
mod session;
mod setup;

use super::super::{Js, JsResult, Type};

pub(super) fn dispatch<J: Js>(js: J, args: J::Value, hooks: J::Value) -> JsResult<J> {
    let method = js.text(&js.get(&args, "0")?).unwrap_or_default();
    let (family, action) = method.split_once('.').unwrap_or((method.as_str(), ""));
    match family {
        "catalog" => catalog::dispatch(js, action, &args, &hooks),
        "mode" => setup::dispatch(js, action, &args, &hooks),
        "budget" => budget::dispatch(js, action, &args, &hooks),
        "loop" => loop_host::dispatch(js, action, &args, &hooks),
        "optimizer" => optimizer::optimizer(js, action, &args, &hooks),
        "turnHook" => optimizer::turn_hook(js, action, &args, &hooks),
        "session" => session::dispatch(js, action, &args, &hooks),
        _ => Err(js.error("TypeError", "Unknown agent helper command")),
    }
}

fn hook<J: Js>(js: J, hooks: &J::Value, name: &str, args: &[J::Value]) -> JsResult<J> {
    js.call(hooks, name, args)
}

/// `hooks.agentPolicy(operation, input, effect?)`.
fn policy<J: Js>(
    js: J,
    hooks: &J::Value,
    (operation, input): (&str, J::Value),
    effect: Option<J::Value>,
) -> JsResult<J> {
    let mut args = vec![js.string(operation), input];
    args.extend(effect);
    hook(js, hooks, "agentPolicy", &args)
}

fn undefined_or<J: Js>(js: J, value: J::Value, fallback: J::Value) -> J::Value {
    if js.nullish(&value) { fallback } else { value }
}

/// Indexes `[0, length)` of an array-like, read in order.
fn indexes<J: Js>(js: J, value: &J::Value) -> JsResult<J, Vec<String>> {
    let length = js.numeric(&js.get(value, "length")?).unwrap_or_default();
    let mut keys = Vec::new();
    while (keys.len() as f64) < length {
        keys.push(keys.len().to_string());
    }
    Ok(keys)
}

fn is_bigint<J: Js>(js: J, value: &J::Value) -> JsResult<J, bool> {
    if js.type_of(value) != Type::Other {
        return Ok(false);
    }
    let bigint = js.global_value("BigInt")?;
    let boxed = js.global_call("Object", std::slice::from_ref(value))?;
    Ok(js.type_of(&bigint) == Type::Function && js.is_instance(&boxed, &bigint)?)
}

/// `Number(value)`: the value a relational comparison sees.
fn number_of<J: Js>(js: J, value: &J::Value) -> JsResult<J, f64> {
    Ok(js
        .numeric(&js.global_call("Number", std::slice::from_ref(value))?)
        .unwrap_or(f64::NAN))
}

/// The number arithmetic sees, with the TypeError arithmetic on a BigInt raises.
fn arithmetic<J: Js>(js: J, value: &J::Value) -> JsResult<J, f64> {
    if is_bigint(js, value)? {
        return Err(js.error(
            "TypeError",
            "Cannot mix BigInt and other types, use explicit conversions",
        ));
    }
    number_of(js, value)
}
