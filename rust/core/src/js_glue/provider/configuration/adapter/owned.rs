//! Construct the configured adapter directly. The weak receiver table
//! anchors callback owners even when a store closes over its own adapter.
use super::{Js, JsResult, concat, states};
use crate::js_glue::provider::{catalog, transport_config, values};
use serde_json::{Value, json};
use std::slice::from_ref;

pub(super) fn state<J: Js>(js: J, hooks: &J::Value, receiver: &J::Value) -> JsResult<J> {
    js.call_static(&states(js, hooks)?, "get", from_ref(receiver))
}

pub(in crate::js_glue::provider) fn install<J: Js>(
    js: J,
    runtime: &J::Value,
    fields: Vec<(&'static str, J::Value)>,
) -> JsResult<J> {
    let methods = js.get_static(runtime, "configuredMethods")?;
    let hooks = js.get_static(&methods, "hooks")?;
    let receiver = js.call_static(&hooks, "allocate", &[])?;
    let input = js.record_static(&fields)?;
    // Fixed catalogs use the existing Rust Installed plan. An inherited
    // layer must go through the full snapshot in the original order.
    for key in ["models", "headers", "query", "body"] {
        if js.has(&input, key)? {
            let options = js.call_static(runtime, "installedSnapshot", from_ref(&input))?;
            publish(js, (&receiver, &hooks), (&input, options), true)?;
            return Ok(receiver);
        }
    }
    apply_bounds(js, &hooks, &input)?;
    let scheme = js.get_static(&input, "auth")?;
    js.set_static(&input, "auth", &values::freeze(js, js.array(&[scheme])?)?)?;
    let options = values::freeze(js, input)?;
    publish(js, (&receiver, &hooks), (&options, options.clone()), true)?;
    Ok(receiver)
}

fn apply_bounds<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J, ()> {
    use crate::provider_http::policy::catalog_defaults;
    // Use the policy's own constants for an unconfigured private record.
    // Supplied or inherited fields require the full validation path.
    for (name, _) in catalog_defaults() {
        if js.has(input, name)? {
            return validate_bounds(js, hooks, input);
        }
    }
    for (name, value) in catalog_defaults() {
        js.set_static(input, name, &js.number(value as f64))?;
    }
    Ok(())
}

fn validate_bounds<J: Js>(js: J, hooks: &J::Value, input: &J::Value) -> JsResult<J, ()> {
    let bounds = values::policy(
        (js, hooks),
        "configuration",
        &json!([null, true]),
        |kind, key| match kind {
            "option" => transport_config::option(js, input, &key),
            "models" | "spread" | "auth" | "records" => Ok(Value::Null),
            _ => Err(js.error("TypeError", "Unknown configuration effect")),
        },
    )?;
    // This record was allocated above from the Rust factory fields.
    // It has no user aliases. Finish it before publishing the receiver.
    for (key, value) in bounds.as_object().into_iter().flatten() {
        if !matches!(key.as_str(), "auth" | "records") {
            js.set(input, key, &values::js_value(js, value)?)?;
        }
    }
    Ok(())
}

fn capture<J: Js>(js: J, receiver: &J::Value, input: &J::Value, hooks: &J::Value) -> JsResult<J, (J::Value, J::Value)> {
    let name = js.get_static(input, "displayName")?;
    js.set_static(receiver, "displayName", &name)?;
    let dialect =
        super::super::resolve_dialect(js, &js.get_static(input, "protocol")?, js.get_static(input, "dialect")?)?;
    let policy = js.get_static(input, "retryPolicy")?;
    let resolve = || {
        let retry_label = concat(js, name, ".retryPolicy")?;
        js.call_static(hooks, "resolveRetryPolicy", &[policy.clone(), retry_label])
    };
    let retry = if js.is_undefined(&policy) {
        crate::js_glue::provider::cached_default(js, hooks, "defaultRetry", resolve)?
    } else {
        resolve()?
    };
    Ok((dialect, retry))
}

pub(super) fn publish<J: Js>(
    js: J,
    (receiver, hooks): (&J::Value, &J::Value),
    (input, options): (&J::Value, J::Value),
    builtin: bool,
) -> JsResult<J> {
    let (dialect, retry) = capture(js, receiver, input, hooks)?;
    let catalog = if js.is_undefined(&js.get_static(&options, "models")?) {
        catalog::initialize(js, options.clone())?
    } else {
        js.construct(&js.get_static(hooks, "HttpCatalog")?, std::slice::from_ref(&options))?
    };
    let state = js.record_static(&[
        ("options", options.clone()),
        ("builtin", js.boolean(builtin)),
        ("dialect", dialect),
        ("retry", retry),
        ("catalog", catalog),
    ])?;
    js.call(&states(js, hooks)?, "set", &[receiver.clone(), state])?;
    for (key, mark) in [
        ("requestLogger", "markRequestLogUnread"),
        ("responseLogger", "markResponseLogUnread"),
    ] {
        if js.is_undefined(&js.get(&options, key)?) {
            js.call(hooks, mark, std::slice::from_ref(receiver))?;
        }
    }
    Ok(js.undefined())
}

pub(in crate::js_glue::provider) fn openai<J: Js>(
    js: J,
    runtime: &J::Value,
    config: J::Value,
    composed: bool,
) -> JsResult<J> {
    let methods = js.get_static(runtime, "configuredMethods")?;
    let hooks = js.get_static(&methods, "hooks")?;
    let input = if composed {
        super::super::runtime::validate_provider(js, config, runtime)?
    } else {
        config
    };
    let receiver = js.call_static(&hooks, "allocate", &[])?;
    let options = if composed {
        js.call_static(runtime, "installedSnapshot", from_ref(&input))?
    } else {
        js.call_static(&hooks, "snapshotConfiguration", from_ref(&input))?
    };
    publish(js, (&receiver, &hooks), (&input, options), false)?;
    Ok(receiver)
}
