//! Delivery batch sizing: the item sizes Rust needs to pick the longest prefix that fits.

use super::super::{Js, JsResult};

/// The entries from `start` that fit one batch, sized by the runtime's prefix rule.
pub(super) fn select<J: Js>(js: J, hooks: &J::Value, [entries, start, empty, limits]: [J::Value; 4]) -> JsResult<J> {
    let runtime = js.call(hooks, "requireRustRuntime", &[])?;
    let prefix = js.get(&runtime, "deliveryBatchPrefix")?;
    if !js.truthy(&prefix) {
        return Err(js.error(
            "Error",
            "The @alvin0/ai-agent-sdk-core package requires Rust batch sizing",
        ));
    }
    let sizes = sizes(js, &entries, (&start, &empty), &limits)?;
    let count = js.invoke(
        &prefix,
        &js.undefined(),
        &[sizes, empty, js.get(&limits, "maxBatchBytes")?],
    )?;
    let count = js.numeric(&count).unwrap_or(f64::NAN);
    if count < 0.0 {
        return Err(js.error("Error", "Queue admitted an undeliverable item"));
    }
    let first = js.numeric(&start).unwrap_or(f64::NAN);
    js.call(&entries, "slice", &[start, js.number(first + count)])
}

/// Signed sizes (run records negative) until the batch is full or already too large without separators.
fn sizes<J: Js>(js: J, entries: &J::Value, (start, empty): (&J::Value, &J::Value), limits: &J::Value) -> JsResult<J> {
    let mut sizes = Vec::new();
    let mut lower = js.numeric(empty).unwrap_or(f64::NAN);
    let mut cursor = js.numeric(start).unwrap_or(f64::NAN);
    loop {
        if !below(cursor, js.numeric(&js.get(entries, "length")?).unwrap_or_default()) {
            break;
        }
        if !below(
            sizes.len() as f64,
            js.numeric(&js.get(limits, "maxBatchEvents")?).unwrap_or(f64::NAN),
        ) {
            break;
        }
        let entry = js.get(entries, &cursor.to_string())?;
        let run_record = js.equal(&js.get(&entry, "kind")?, &js.string("run-record"));
        let bytes = js.numeric(&js.get(&entry, "bytes")?).unwrap_or(f64::NAN);
        sizes.push(js.number(if run_record { -bytes } else { bytes }));
        lower += js.numeric(&js.get(&entry, "bytes")?).unwrap_or(f64::NAN);
        if lower > js.numeric(&js.get(limits, "maxBatchBytes")?).unwrap_or(f64::NAN) {
            break;
        }
        cursor += 1.0;
    }
    js.call(&js.global_value("Float64Array")?, "from", &[js.array(&sizes)?])
}

/// `left < right`, false when either is NaN.
fn below(left: f64, right: f64) -> bool {
    left < right
}
