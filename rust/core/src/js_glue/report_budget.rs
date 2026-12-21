//! A turn's token budget as read from its model-call reports.

use super::{Js, JsResult};

/// `Math.max`/`Math.min` semantics: a NaN operand wins.
fn js_max(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.max(right)
    }
}

fn js_min(left: f64, right: f64) -> f64 {
    if left.is_nan() || right.is_nan() {
        f64::NAN
    } else {
        left.min(right)
    }
}

pub(super) fn dispatch<J: Js>(js: J, args: &J::Value) -> JsResult<J> {
    let operation = js.text(&js.get_static(args, "0")?).unwrap_or_default();
    let hooks = js.get_static(args, "1")?;
    let reports = js.get_static(args, "2")?;
    match operation.as_str() {
        "tokens" => turn_tokens(js, &hooks, &reports),
        "costliest" => Ok(js.number(costliest(js, &hooks, &reports)?)),
        "reserve" => {
            let configured = js.numeric(&js.get_static(args, "3")?).unwrap_or(f64::NAN);
            let total = js.numeric(&js.get_static(args, "4")?).unwrap_or(f64::NAN);
            let likely = 2.0 * costliest(js, &hooks, &reports)?;
            Ok(js.number(js_max(configured, js_min(likely, (total / 2.0).floor()))))
        }
        _ => Err(js.error("TypeError", "Unknown report budget operation")),
    }
}

fn budget<J: Js>(js: J, hooks: &J::Value, reports: J::Value) -> JsResult<J> {
    let usage = js.call(hooks, "summarizeModelCallUsage", &[reports])?;
    js.call(hooks, "budgetTokenTotal", &[usage])
}

/// Budget tokens of the costliest single request so far: what the next one will likely cost.
fn costliest<J: Js>(js: J, hooks: &J::Value, reports: &J::Value) -> JsResult<J, f64> {
    let mut costliest = 0.0;
    for report in js.elements(reports)? {
        let tokens = budget(js, hooks, js.array(&[report])?)?;
        let tokens = if js.nullish(&tokens) {
            0.0
        } else {
            js.numeric(&tokens).unwrap_or(f64::NAN)
        };
        costliest = js_max(costliest, tokens);
    }
    Ok(costliest)
}

/// The turn owns an append-only report list, so its total is cached by length.
/// Custom accounting ports can still return live reports, which are never cached.
fn turn_tokens<J: Js>(js: J, hooks: &J::Value, reports: &J::Value) -> JsResult<J> {
    let cache = cache(js, hooks)?;
    let can_cache = !inherited_usage(js, hooks)?;
    let count = js.get_static(reports, "length")?;
    if can_cache {
        let previous = js.call(&cache, "get", std::slice::from_ref(reports))?;
        if !js.is_undefined(&previous) && js.equal(&js.get_static(&previous, "count")?, &count) {
            return js.get_static(&previous, "tokens");
        }
    }
    let tokens = budget(js, hooks, reports.clone())?;
    if can_cache && every_row(js, hooks, reports)? {
        let entry = js.record(&[("count", count), ("tokens", tokens.clone())])?;
        js.call(&cache, "set", &[reports.clone(), entry])?;
    }
    Ok(tokens)
}

fn cache<J: Js>(js: J, hooks: &J::Value) -> JsResult<J> {
    let existing = js.get_static(hooks, "cache")?;
    if !js.is_undefined(&existing) {
        return Ok(existing);
    }
    let created = js.new_instance("WeakMap", &[])?;
    js.set_static(hooks, "cache", &created)?;
    Ok(created)
}

/// Whether `Object.prototype` carries a usage counter that rows would inherit.
fn inherited_usage<J: Js>(js: J, hooks: &J::Value) -> JsResult<J, bool> {
    let object = js.global_value("Object")?;
    let prototype = js.get_static(&object, "prototype")?;
    let mut keys = js.elements(&js.get_static(hooks, "COUNTER_KEYS")?)?;
    keys.extend([js.string("estimated"), js.string("budgetTokens")]);
    for key in keys {
        if js.truthy(&js.call(&object, "hasOwn", &[prototype.clone(), key])?) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn every_row<J: Js>(js: J, hooks: &J::Value, reports: &J::Value) -> JsResult<J, bool> {
    for report in js.elements(reports)? {
        if !js.truthy(&js.call(hooks, "isUsageReportRow", &[report])?) {
            return Ok(false);
        }
    }
    Ok(true)
}
