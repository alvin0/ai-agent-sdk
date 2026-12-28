use super::{Js, JsResult, freeze, seed_field};
use crate::js_glue::{iterable, sync_policy};
use serde_json::{Value, json};

pub(super) fn limits<J: Js>(js: J, value: &J::Value) -> JsResult<J> {
    let value = if js.nullish(value) { js.object()? } else { value.clone() };
    let [items, chars, total] = crate::memory::config::read_limits(
        |key, fallback| {
            let observed = js.get_static(&value, key)?;
            Ok(if js.nullish(&observed) {
                fallback
            } else {
                js.numeric(&observed).unwrap_or(f64::NAN)
            })
        },
        |reason| js.error("RangeError", &reason),
    )?;
    freeze(
        js,
        js.record_static(&[
            ("maxItems", js.number(items)),
            ("maxItemChars", js.number(chars)),
            ("maxStoredChars", js.number(total)),
        ])?,
    )
}

#[cfg_attr(target_arch = "wasm32", inline(never))]
pub(super) fn resolve<J: Js>(js: J, input: &J::Value) -> JsResult<J> {
    let injected = js.opt_get_static(input, "maxInjectedChars")?;
    let injected = if js.nullish(&injected) {
        js.number(f64::from(crate::memory::config::DEFAULT_INJECTED))
    } else {
        injected
    };
    policy(js, "injectedLimit", &json!(js.numeric(&injected)), |_, _| {
        Ok(Value::Null)
    })?;
    let limits = limits(js, input)?;
    let raw = js.opt_get_static(input, "seed")?;
    let mut items = Vec::new();
    if !js.nullish(&raw) {
        iterable::walk(js, &raw, Some("((intermediate value) ?? [])"), |item| {
            items.push(item);
            Ok(true)
        })?;
    }
    let mut items = items.into_iter();
    let mut current = js.undefined();
    let mut seed = Vec::new();
    policy(
        js,
        "seed",
        &sync_policy::encode(js, limits.clone())?,
        |kind, _| match kind {
            "next" => {
                let Some(item) = items.next() else {
                    return Ok(Value::Null);
                };
                current = item;
                sync_policy::agent(js, "memorySeedValidate", &Value::Null, |kind, _| {
                    sync_policy::encode(js, seed_field(js, &current, kind)?)
                })?;
                let id = js.get_static(&current, "id")?;
                if js.nullish(&id) {
                    Ok(Value::Bool(false))
                } else {
                    sync_policy::encode(js, js.global_call("String", &[id])?)
                }
            }
            "chars" => {
                let content = js.get_static(&current, "content")?;
                let content = js.call_static(&content, "trim", &[])?;
                sync_policy::encode(js, js.get_static(&content, "length")?)
            }
            "capture" => {
                seed.push(capture(js, &current)?);
                Ok(Value::Null)
            }
            _ => Err(js.error("Error", "Unexpected memory seed effect")),
        },
    )?;
    let auto = js.opt_get_static(input, "autoCaptureObjective")?;
    let auto = if js.nullish(&auto) { js.boolean(true) } else { auto };
    let result = js.record_static(&[("autoCaptureObjective", auto), ("maxInjectedChars", injected)])?;
    js.spread(&result, limits)?;
    js.define(&result, "seed", &freeze(js, js.array(&seed)?)?)?;
    freeze(js, result)
}

fn capture<J: Js>(js: J, current: &J::Value) -> JsResult<J> {
    let item = js.object()?;
    if !js.is_undefined(&js.get_static(current, "id")?) {
        js.set_static(&item, "id", &js.get_static(current, "id")?)?;
    }
    for key in ["kind", "content"] {
        js.set(&item, key, &js.get_static(current, key)?)?;
    }
    freeze(js, item)
}

pub(super) fn seed_records<J: Js>(js: J, owner: &J::Value, seeds: &J::Value) -> JsResult<J> {
    iterable::for_each(js, seeds, |seed| {
        js.call_static(owner, "remember", &[seed])?;
        Ok(())
    })?;
    Ok(js.undefined())
}

fn policy<J: Js>(
    js: J,
    name: &str,
    input: &Value,
    effect: impl FnMut(&str, Value) -> JsResult<J, Value>,
) -> JsResult<J, Value> {
    sync_policy::run_effects(
        js,
        |host| {
            crate::memory::dispatch_config(name, input, &mut |kind, payload| {
                host(kind, payload)
                    .map_err(|fault| json!({"handle": fault.handle, "name": fault.name, "message": fault.message}))
            })
            .map_err(|fault| {
                let mut error = crate::io::bridge::policy::Fault::new(
                    if fault.get("name").and_then(Value::as_str) == Some("RangeError") {
                        "RangeError"
                    } else {
                        "TypeError"
                    },
                    fault.get("message").and_then(Value::as_str).unwrap_or_default(),
                );
                error.handle = fault
                    .get("handle")
                    .and_then(Value::as_u64)
                    .and_then(|handle| u32::try_from(handle).ok());
                error
            })
        },
        effect,
    )
}
