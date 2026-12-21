//! Tool arguments materialized from the runtime's token plan in the host's own JavaScript values:
//! each token is `[kind, start, end]` over the raw UTF-16 text, after a three-slot header.

use super::{Js, JsResult};

/// One open container: an array, or an object with the key its next value goes under.
struct Frame<J: Js> {
    value: J::Value,
    key: Option<J::Value>,
}

/// The plan's words, read once through a byte view of the same memory.
fn words<J: Js>(js: J, plan: &J::Value) -> JsResult<J, Vec<u32>> {
    let view = js.new_instance(
        "Uint8Array",
        &[
            js.get(plan, "buffer")?,
            js.get(plan, "byteOffset")?,
            js.get(plan, "byteLength")?,
        ],
    )?;
    let bytes = js.copy_bytes(&view)?;
    Ok(bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|word| u32::from_ne_bytes(*word))
        .collect())
}

pub(super) fn argument_value<J: Js>(js: J, raw: &J::Value, plan: &J::Value) -> JsResult<J> {
    let plan = words(js, plan)?;
    let json = js.global_value("JSON")?;
    let object = js.global_value("Object")?;
    let mut stack: Vec<Frame<J>> = Vec::new();
    let mut root = js.undefined();
    for &[kind, start, end] in plan.as_chunks::<3>().0.iter().skip(1) {
        let text = || js.call(raw, "slice", &[js.number(f64::from(start)), js.number(f64::from(end))]);
        if kind == 2 {
            stack.pop();
            continue;
        }
        if kind == 3
            && let Some(Frame { key: Some(key), .. }) = stack.last_mut()
        {
            *key = js.call(&json, "parse", &[text()?])?;
            continue;
        }
        let value = match kind {
            0 => js.array(&[])?,
            1 => js.object()?,
            4 => js.call(&json, "parse", &[text()?])?,
            5 => js.global_call("Number", &[text()?])?,
            6 => js.null(),
            7 => js.boolean(true),
            8 => js.boolean(false),
            _ => return Err(js.error("Error", "Rust returned an invalid tool argument token")),
        };
        match stack.last() {
            None => root = value.clone(),
            Some(Frame {
                value: target,
                key: Some(key),
            }) => {
                let descriptor = js.record(&[
                    ("value", value.clone()),
                    ("writable", js.boolean(true)),
                    ("enumerable", js.boolean(true)),
                    ("configurable", js.boolean(true)),
                ])?;
                js.call(&object, "defineProperty", &[target.clone(), key.clone(), descriptor])?;
            }
            Some(Frame {
                value: target,
                key: None,
            }) => {
                js.call(target, "push", std::slice::from_ref(&value))?;
            }
        }
        match kind {
            0 => stack.push(Frame { value, key: None }),
            1 => stack.push(Frame {
                value,
                key: Some(js.string("")),
            }),
            _ => {}
        }
    }
    Ok(root)
}
